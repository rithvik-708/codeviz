//! The generic query interpreter: runs a file's query files and turns matches
//! into facts. Query files never contain Rust; they say what they found with
//! `#set!` properties and a fixed set of capture names.
//!
//! Properties:
//! - `fact`: `route`, `mount`, `call`, `data`, `message`, `auth`, `navigate`,
//!   `component`, `action` (a UI event handler), or `prefix` (a router prefix
//!   used to complete routes in the same file).
//! - `event`: fixed event name for `action` matches.
//! - `method`, `protocol`, `target`, `client`, `store`, `op`, `system`,
//!   `direction` (`produce`/`consume`), `mechanism`: fixed values.
//! - `methods_from`: `chain` reads methods from an Axum/Actix handler chain (`@chain`).
//! - `methods_kw`: keyword argument in `@args` holding a list of methods (Flask).
//! - `path_from`: `nextjs-app`, `nextjs-page`, `nextjs-pages-api`.
//! - `requires`: the pattern only counts when the file contains one of these
//!   `|`-separated tokens.
//!
//! Captures: `@fact` (the node the evidence points at), `@method`, `@path`,
//! `@prefix`, `@router`, `@scope`, `@handler`, `@chain`, `@args`, `@target`,
//! `@client`, `@options`, `@op`, `@entity`, `@store`, `@sql`, `@topic`,
//! `@mechanism`, `@detail`, `@via`, `@name`, `@event`. Captures starting with
//! `_` are helpers for predicates.
//!
//! After the matches become facts, [`crate::structure`] links handlers to the
//! facts inside them (`ui_action`, `component` and `function` facts).

use std::collections::BTreeMap;
use std::ops::Range;

use codeviz_core::facts::{Fact, FactId, FactKind, MessageDirection, Span};
use codeviz_core::routes::{join_paths, normalize_path};
use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, QueryCursor, Tree};

use crate::nextjs;
use crate::queries::Compiled;
use crate::structure::{
    Effect, Imports, Marked, RouteBody, Structure, require_specifier, root_name,
};
use crate::text::{
    classify_op, literal, literal_deep, looks_like_url, normalize_method, parse_sql, text, value,
};

const METHOD_FNS: &[&str] = &[
    "get", "post", "put", "patch", "delete", "head", "options", "trace", "any",
];

struct Hit<'t> {
    framework: Option<&'t str>,
    props: BTreeMap<&'t str, &'t str>,
    caps: BTreeMap<&'t str, Vec<Node<'t>>>,
}

impl<'t> Hit<'t> {
    fn one(&self, name: &str) -> Option<Node<'t>> {
        self.caps.get(name).and_then(|v| v.first().copied())
    }

    fn prop(&self, key: &str) -> Option<&'t str> {
        self.props.get(key).copied()
    }
}

/// Run the given queries over one parsed file. Facts carry no scope yet.
pub fn run(path: &str, src: &[u8], tree: &Tree, queries: &[&Compiled]) -> Vec<Fact> {
    let mut hits: Vec<Hit<'_>> = Vec::new();
    let mut cursor = QueryCursor::new();
    for c in queries {
        let names = c.query.capture_names();
        let mut matches = cursor.matches(&c.query, tree.root_node(), src);
        while let Some(m) = matches.next() {
            let mut caps: BTreeMap<&str, Vec<Node<'_>>> = BTreeMap::new();
            for cap in m.captures {
                if let Some(name) = names.get(cap.index as usize) {
                    caps.entry(name).or_default().push(cap.node);
                }
            }
            let props = c
                .query
                .property_settings(m.pattern_index)
                .iter()
                .filter_map(|p| Some((&*p.key, p.value.as_deref()?)))
                .collect();
            hits.push(Hit {
                framework: c.header.framework.as_deref(),
                props,
                caps,
            });
        }
    }

    if hits.is_empty() {
        return vec![];
    }
    let imports = Imports::collect(tree.root_node(), src);
    let prefixes = Prefixes::collect(&hits, src);
    let mut out: Vec<Found> = Vec::new();
    let mut marked: Vec<Marked<'_>> = Vec::new();
    for hit in &hits {
        let Some(node) = hit.one("fact") else {
            continue;
        };
        if hit
            .prop("requires")
            .is_some_and(|r| !r.split('|').any(|t| contains(src, t.trim())))
        {
            continue;
        }
        let kinds = match hit.prop("fact") {
            Some("route") => route(hit, path, src, &prefixes, node),
            Some("mount") => mount(hit, src, &imports).into_iter().collect(),
            Some("call") => call(hit, src).into_iter().collect(),
            Some("data") => data(hit, src).into_iter().collect(),
            Some("message") => message(hit, src).into_iter().collect(),
            Some("auth") => auth(hit, src).into_iter().collect(),
            Some("navigate") => navigation(hit, src).into_iter().collect(),
            Some("component") => {
                if let Some(name) = hit.one("name") {
                    marked.push(Marked::Component { node, name });
                }
                vec![]
            }
            Some("action") => {
                if let Some(handler) = hit.one("handler") {
                    marked.push(Marked::Action {
                        node,
                        event: hit.prop("event"),
                        event_node: hit.one("event"),
                        handler,
                    });
                }
                vec![]
            }
            _ => vec![],
        };
        for kind in kinds {
            let priority = match kind {
                FactKind::Mount { .. } => 3,
                FactKind::Route { .. } => 2,
                FactKind::OutboundCall { .. } => 1,
                _ => 0,
            };
            out.push(Found {
                range: node.byte_range(),
                body: route_body(node),
                priority,
                fact: make_fact(path, node, kind),
            });
        }
    }

    // One node is one thing: a mount is not also a route, a route not also a call.
    let mut best: BTreeMap<(usize, usize), u8> = BTreeMap::new();
    for f in &out {
        if f.priority > 0 {
            let e = best
                .entry((f.range.start, f.range.end))
                .or_insert(f.priority);
            *e = (*e).max(f.priority);
        }
    }
    // A route found with its handler wins over the same route found without
    // one (`{ path, element: <Orders /> }` matches two patterns).
    let with_handler: std::collections::BTreeSet<(usize, usize, String, String)> = out
        .iter()
        .filter_map(|f| match &f.fact.kind {
            FactKind::Route {
                method,
                path,
                handler: Some(_),
                ..
            } => Some((f.range.start, f.range.end, method.clone(), path.clone())),
            _ => None,
        })
        .collect();
    // The same fact twice on one line (`tx.execute(sql`...`)` matches two
    // patterns) is one fact: keep the first.
    let mut seen: std::collections::BTreeSet<(u32, String)> = std::collections::BTreeSet::new();
    let kept: Vec<Found> = out
        .into_iter()
        .filter(|f| f.priority == 0 || best.get(&(f.range.start, f.range.end)) == Some(&f.priority))
        .filter(|f| match &f.fact.kind {
            FactKind::Route {
                method,
                path,
                handler: None,
                ..
            } => {
                !with_handler.contains(&(f.range.start, f.range.end, method.clone(), path.clone()))
            }
            _ => true,
        })
        .filter(|f| {
            let body = serde_json::to_string(&f.fact.kind).unwrap_or_default();
            seen.insert((f.fact.span.line_start, body))
        })
        .collect();

    // What runs together: handlers and the facts inside them.
    let effects: Vec<Effect> = kept
        .iter()
        .filter(|f| {
            matches!(
                f.fact.kind,
                FactKind::OutboundCall { .. }
                    | FactKind::DataAccess { .. }
                    | FactKind::Message { .. }
                    | FactKind::Navigation { .. }
            )
        })
        .map(|f| Effect {
            at: f.range.start,
            id: f.fact.id.clone(),
            // A client a handler can call through: SDKs, stores, brokers.
            // Not `const res = fetch(...)`, which is one request.
            client: match &f.fact.kind {
                FactKind::OutboundCall { protocol, .. } => protocol != "http",
                FactKind::DataAccess { .. } | FactKind::Message { .. } => true,
                _ => false,
            },
        })
        .collect();
    let routes: Vec<RouteBody> = kept
        .iter()
        .filter_map(|f| match &f.fact.kind {
            FactKind::Route {
                method, handler, ..
            } => Some(RouteBody {
                id: f.fact.id.clone(),
                body: f.body.clone(),
                line: f.fact.span.line_start,
                col: column(src, f.range.start),
                handler: handler.clone(),
                page: method == "PAGE",
            }),
            _ => None,
        })
        .collect();
    let mut facts: Vec<Fact> = kept.into_iter().map(|f| f.fact).collect();
    if !effects.is_empty() || !marked.is_empty() || !routes.is_empty() {
        let s = Structure::new(tree, path, src, &imports, effects);
        facts.extend(s.functions(path, &routes));
        facts.extend(s.marked(path, &marked));
    }
    facts
}

/// A fact with the node it came from.
struct Found {
    range: Range<usize>,
    /// For routes: the code that handles the route.
    body: Range<usize>,
    priority: u8,
    fact: Fact,
}

/// The code a route node covers: the call with its inline handler, or the
/// function a decorator or attribute sits on.
fn route_body(node: Node<'_>) -> Range<usize> {
    match node.kind() {
        // Python decorators sit in a decorated_definition; JS method decorators
        // inside the method_definition.
        "decorator" => node
            .parent()
            .filter(|p| matches!(p.kind(), "decorated_definition" | "method_definition"))
            .map(|p| p.byte_range())
            .unwrap_or_else(|| node.byte_range()),
        // Java and Kotlin annotations sit in the method's modifiers.
        "annotation" | "marker_annotation" => annotated_decl(node)
            .map(|d| d.byte_range())
            .unwrap_or_else(|| node.byte_range()),
        // Rust `#[get("/x")]` precedes the function item.
        "attribute_item" => {
            let mut s = node.next_named_sibling();
            for _ in 0..8 {
                match s {
                    Some(n) if n.kind() == "function_item" => {
                        return node.start_byte()..n.end_byte();
                    }
                    Some(n) if n.kind() == "attribute_item" || n.kind().contains("comment") => {
                        s = n.next_named_sibling();
                    }
                    _ => break,
                }
            }
            node.byte_range()
        }
        _ => node.byte_range(),
    }
}

fn column(src: &[u8], at: usize) -> usize {
    src[..at.min(src.len())]
        .iter()
        .rev()
        .take_while(|b| **b != b'\n')
        .count()
}

fn contains(src: &[u8], needle: &str) -> bool {
    let n = needle.as_bytes();
    !n.is_empty() && src.windows(n.len()).any(|w| w == n)
}

pub(crate) fn make_fact(path: &str, node: Node<'_>, kind: FactKind) -> Fact {
    let line = node.start_position().row as u32 + 1;
    fact_at(path, line, node.start_position().column, kind)
}

pub(crate) fn fact_at(path: &str, line: u32, col: usize, kind: FactKind) -> Fact {
    let body = serde_json::to_string(&kind).unwrap_or_default();
    Fact {
        id: FactId::derive(&["code", path, &line.to_string(), &col.to_string(), &body]),
        span: Span::line(path, line),
        scope: None,
        kind,
    }
}

/// Router prefixes declared in this file.
struct Prefixes {
    by_var: BTreeMap<String, String>,
    by_scope: Vec<(Range<usize>, String)>,
}

impl Prefixes {
    fn collect(hits: &[Hit<'_>], src: &[u8]) -> Prefixes {
        let mut p = Prefixes {
            by_var: BTreeMap::new(),
            by_scope: Vec::new(),
        };
        // Go route groups made from other groups: `v1 := api.Group("/v1")`.
        let mut parents: BTreeMap<String, String> = BTreeMap::new();
        for hit in hits.iter().filter(|h| h.prop("fact") == Some("prefix")) {
            let Some(prefix) = hit.one("prefix").and_then(|n| literal_deep(n, src)) else {
                continue;
            };
            if let Some(r) = hit.one("router") {
                p.by_var
                    .entry(text(r, src).to_string())
                    .or_insert(prefix.clone());
                if let Some(parent) = hit.one("parent") {
                    parents
                        .entry(text(r, src).to_string())
                        .or_insert_with(|| text(parent, src).to_string());
                }
            }
            if let Some(s) = hit.one("scope") {
                p.by_scope.push((s.byte_range(), prefix));
            }
        }
        let own = p.by_var.clone();
        for var in own.keys() {
            let mut full = own[var].clone();
            let mut at = var.clone();
            for _ in 0..8 {
                let Some(parent) = parents.get(&at) else {
                    break;
                };
                if let Some(pp) = own.get(parent) {
                    full = join_paths(pp, &full);
                }
                at = parent.clone();
            }
            p.by_var.insert(var.clone(), full);
        }
        // A router mounted in the same file (`app.use("/api", router)`,
        // `app.include_router(router, prefix="/api")`) adds its mount prefix.
        let mut mounted: BTreeMap<String, String> = BTreeMap::new();
        for hit in hits.iter().filter(|h| h.prop("fact") == Some("mount")) {
            let (Some(prefix), Some(target)) = (
                hit.one("prefix").and_then(|n| literal(n, src)),
                hit.one("target").filter(|n| n.kind() == "identifier"),
            ) else {
                continue;
            };
            mounted
                .entry(text(target, src).to_string())
                .or_insert(prefix);
        }
        for (var, mount) in mounted {
            let own = p.by_var.get(&var).cloned().unwrap_or_default();
            p.by_var.insert(var, join_paths(&mount, &own));
        }
        p
    }

    fn for_route(&self, hit: &Hit<'_>, node: Node<'_>, src: &[u8]) -> String {
        let r = node.byte_range();
        let scope = self
            .by_scope
            .iter()
            .filter(|(s, _)| s.start <= r.start && r.end <= s.end)
            .min_by_key(|(s, _)| s.end - s.start)
            .map(|(_, p)| p.as_str())
            .unwrap_or("");
        let var = hit
            .one("router")
            .and_then(|n| self.by_var.get(text(n, src)))
            .map(String::as_str)
            .unwrap_or("");
        if scope.is_empty() && var.is_empty() {
            String::new()
        } else {
            join_paths(scope, var)
        }
    }
}

fn route(
    hit: &Hit<'_>,
    path: &str,
    src: &[u8],
    prefixes: &Prefixes,
    node: Node<'_>,
) -> Vec<FactKind> {
    let framework = hit.framework.unwrap_or("unknown").to_string();
    let mut methods: Vec<(String, Option<String>)> = Vec::new();
    let mut handler = hit.one("handler").map(|n| text(n, src).to_string());

    let route_path = match hit.prop("path_from") {
        Some(from) => {
            let p = match from {
                "nextjs-app" => nextjs::app_route(path),
                "nextjs-page" => {
                    nextjs::app_page(path).or_else(|| nextjs::pages_route(path, false))
                }
                "nextjs-pages-api" => nextjs::pages_route(path, true),
                // Go `RegisterOrdersServer(s, srv)`: the service, `/Orders`.
                "grpc-register" => hit.one("name").and_then(|n| {
                    let t = text(n, src);
                    let svc = t.strip_prefix("Register")?.strip_suffix("Server")?;
                    (!svc.is_empty()).then(|| format!("/{svc}"))
                }),
                _ => None,
            };
            let Some(p) = p else {
                return vec![];
            };
            p
        }
        None => match hit.one("path") {
            Some(n) => match literal_deep(n, src) {
                Some(p) => p,
                None => return vec![],
            },
            None => String::new(),
        },
    };

    // Go 1.22 mux patterns carry the method: `"GET /orders/{id}"`.
    let mut route_path = route_path;
    let mut path_method = None;
    if hit.prop("method_in_path").is_some()
        && let Some((m, p)) = route_path.split_once(' ')
        && m.chars().all(|c| c.is_ascii_uppercase())
        && p.trim_start().starts_with('/')
    {
        path_method = Some(m.to_string());
        route_path = p.trim_start().to_string();
    }

    if hit.prop("methods_from") == Some("chain") {
        if let Some(c) = hit.one("chain") {
            let mut to = None;
            chain(c, src, &mut methods, &mut to, 0);
            for m in &mut methods {
                if m.1.is_none() {
                    m.1 = to.clone();
                }
            }
        }
    } else {
        let mut listed = Vec::new();
        if let (Some(kw), Some(args)) = (hit.prop("methods_kw"), hit.one("args")) {
            listed = kw_strings(args, kw, src);
        }
        if listed.is_empty() {
            if let Some(m) = hit.one("method") {
                listed = strings_in(m, src);
                if listed.is_empty() {
                    listed.push(text(m, src).to_string());
                }
            } else if let Some(m) = hit.prop("method") {
                listed.push(m.to_string());
            } else if let Some(m) = path_method {
                listed.push(m);
            } else {
                listed.push("ANY".to_string());
            }
        }
        methods = listed.into_iter().map(|m| (m, None)).collect();
    }

    if hit.prop("path_from").is_some() {
        // File-based routes: the handler is what the file exports.
        handler = handler.or_else(|| exported_name(node, src));
    } else if handler.is_none() {
        handler = last_arg_name(hit, src).or_else(|| next_fn_name(node, src));
    }

    let prefix = prefixes.for_route(hit, node, src);
    let full = if prefix.is_empty() {
        if route_path.is_empty() {
            "/".to_string()
        } else {
            route_path
        }
    } else {
        join_paths(&prefix, &route_path)
    };
    let pattern = normalize_path(&full);
    methods.sort();
    methods.dedup();
    methods
        .into_iter()
        .map(|(m, h)| FactKind::Route {
            method: normalize_method(&m),
            path: full.clone(),
            pattern: pattern.clone(),
            handler: h.or_else(|| handler.clone()),
            framework: framework.clone(),
        })
        .collect()
}

/// Methods in an Axum (`get(a).post(b)`) or Actix (`web::get().to(h)`) chain.
fn chain(
    node: Node<'_>,
    src: &[u8],
    out: &mut Vec<(String, Option<String>)>,
    to: &mut Option<String>,
    depth: u32,
) {
    if depth > 8 || node.kind() != "call_expression" {
        return;
    }
    let Some(f) = node.child_by_field_name("function") else {
        return;
    };
    // Only a named handler counts; closures have no useful name.
    let first_arg = node
        .child_by_field_name("arguments")
        .and_then(|a| a.named_child(0))
        .filter(|n| {
            matches!(
                n.kind(),
                "identifier" | "scoped_identifier" | "field_expression"
            )
        })
        .map(|n| text(n, src).to_string());
    let method_name = |name: &str| -> Option<String> {
        let base = name.strip_suffix("_service").unwrap_or(name);
        METHOD_FNS.contains(&base).then(|| base.to_string())
    };
    match f.kind() {
        "identifier" => {
            if let Some(m) = method_name(text(f, src)) {
                out.push((m, first_arg));
            }
        }
        "scoped_identifier" => {
            if let Some(m) = f
                .child_by_field_name("name")
                .and_then(|n| method_name(text(n, src)))
            {
                out.push((m, first_arg));
            }
        }
        "field_expression" => {
            let field = f
                .child_by_field_name("field")
                .map(|n| text(n, src))
                .unwrap_or("");
            if let Some(m) = method_name(field) {
                out.push((m, first_arg));
            } else if field == "to" {
                *to = first_arg;
            }
            if let Some(v) = f.child_by_field_name("value") {
                chain(v, src, out, to, depth + 1);
            }
        }
        _ => {}
    }
}

/// String literals directly inside a list/array node, or the node itself.
fn strings_in(node: Node<'_>, src: &[u8]) -> Vec<String> {
    if let Some(l) = literal(node, src) {
        return vec![l];
    }
    if !matches!(node.kind(), "list" | "array" | "tuple" | "set") {
        return vec![];
    }
    let mut cursor = node.walk();
    node.named_children(&mut cursor)
        .filter_map(|c| literal(c, src))
        .collect()
}

/// String values of keyword argument `kw` in a Python argument list.
fn kw_strings(args: Node<'_>, kw: &str, src: &[u8]) -> Vec<String> {
    let mut cursor = args.walk();
    let found = args.named_children(&mut cursor).find(|c| {
        c.kind() == "keyword_argument"
            && c.child_by_field_name("name").map(|n| text(n, src)) == Some(kw)
    });
    found
        .and_then(|k| k.child_by_field_name("value"))
        .map(|v| strings_in(v, src))
        .unwrap_or_default()
}

/// The last argument after the path, when it is a plain name (`app.get("/x", auth, getX)`).
fn last_arg_name(hit: &Hit<'_>, src: &[u8]) -> Option<String> {
    let p = hit.one("path")?;
    let parent = p.parent()?;
    if !matches!(parent.kind(), "arguments" | "argument_list") {
        return None;
    }
    let last = parent.named_child(parent.named_child_count().checked_sub(1)? as u32)?;
    if last.id() == p.id() {
        return None;
    }
    matches!(
        last.kind(),
        "identifier"
            | "member_expression"
            | "attribute"
            | "scoped_identifier"
            | "field_expression"
            | "selector_expression"
    )
    .then(|| text(last, src).to_string())
}

/// Name of what an `export` statement exports: `export default function Orders`.
fn exported_name(node: Node<'_>, src: &[u8]) -> Option<String> {
    if node.kind() != "export_statement" {
        return None;
    }
    let decl = node.child_by_field_name("declaration")?;
    if !matches!(decl.kind(), "function_declaration" | "class_declaration") {
        return None;
    }
    decl.child_by_field_name("name")
        .map(|n| text(n, src).to_string())
}

/// The method or function a Java or Kotlin annotation is on.
fn annotated_decl(node: Node<'_>) -> Option<Node<'_>> {
    let m = node.parent().filter(|p| p.kind() == "modifiers")?;
    m.parent().filter(|d| {
        matches!(
            d.kind(),
            "method_declaration" | "function_declaration" | "class_declaration"
        )
    })
}

/// Name of the function a decorator or attribute belongs to.
fn next_fn_name(node: Node<'_>, src: &[u8]) -> Option<String> {
    if let Some(d) = annotated_decl(node) {
        if let Some(n) = d.child_by_field_name("name") {
            return Some(text(n, src).to_string());
        }
        let mut c = d.walk();
        return d
            .named_children(&mut c)
            .find(|x| x.kind() == "simple_identifier")
            .map(|x| text(x, src).to_string());
    }
    // JS puts method decorators inside the method definition.
    if let Some(p) = node.parent().filter(|p| p.kind() == "method_definition") {
        return p
            .child_by_field_name("name")
            .map(|x| text(x, src).to_string());
    }
    let mut s = node.next_named_sibling();
    for _ in 0..8 {
        let n = s?;
        match n.kind() {
            "method_definition"
            | "function_definition"
            | "function_item"
            | "function_declaration" => {
                return n
                    .child_by_field_name("name")
                    .map(|x| text(x, src).to_string());
            }
            "decorator" | "attribute_item" | "line_comment" | "block_comment" | "comment" => {
                s = n.next_named_sibling();
            }
            _ => return None,
        }
    }
    None
}

fn mount(hit: &Hit<'_>, src: &[u8], imports: &Imports) -> Option<FactKind> {
    let prefix = literal(hit.one("prefix")?, src)?;
    let node = hit.one("target");
    let target = node.map(|n| value(n, src)).unwrap_or_else(|| "?".into());
    Some(FactKind::Mount {
        prefix,
        target,
        framework: hit.framework.unwrap_or("unknown").to_string(),
        module: node.and_then(|n| mounted_module(n, src, imports)),
    })
}

/// Where a mounted router comes from: `require("./x")` / `include("a.urls")`
/// in place, or the import that binds the target's name. A router defined in
/// the same file has none (its prefix is already applied).
fn mounted_module(node: Node<'_>, src: &[u8], imports: &Imports) -> Option<String> {
    // Django: the target of `include("billing.urls")` is the module itself.
    if let Some(m) = literal(node, src) {
        return Some(m);
    }
    if let Some(m) = require_specifier(node, src) {
        return Some(m);
    }
    if matches!(node.kind(), "call" | "call_expression")
        && let Some(f) = node.child_by_field_name("function")
        && text(f, src) == "include"
    {
        return node
            .child_by_field_name("arguments")
            .and_then(|a| a.named_child(0))
            .and_then(|a| literal(a, src));
    }
    let root = root_name(node, src)?;
    imports.get(root).map(|i| i.module.clone())
}

fn navigation(hit: &Hit<'_>, src: &[u8]) -> Option<FactKind> {
    let target = literal_deep(hit.one("target")?, src)?;
    let target = target.trim().to_string();
    // A path in this app; not a URL, an anchor or a protocol-relative link.
    if !target.starts_with('/') || target.starts_with("//") {
        return None;
    }
    let via = hit
        .prop("via")
        .map(str::to_string)
        .or_else(|| hit.one("via").map(|n| text(n, src).to_string()))
        .unwrap_or_else(|| "link".into());
    Some(FactKind::Navigation { target, via })
}

fn call(hit: &Hit<'_>, src: &[u8]) -> Option<FactKind> {
    let protocol = hit.prop("protocol").unwrap_or("http");
    let target = match hit.prop("target") {
        Some(t) => t.to_string(),
        None => {
            let n = hit.one("target")?;
            if protocol == "sdk" {
                value(n, src)
            } else if protocol == "grpc" {
                // `grpc.Dial("inventory:50051")`: a host and port.
                literal_deep(n, src).filter(|t| !t.is_empty())?
            } else {
                let t = literal_deep(n, src)?;
                if !looks_like_url(&t) {
                    return None;
                }
                t
            }
        }
    };
    let method = hit
        .prop("method")
        .map(str::to_string)
        .or_else(|| hit.one("method").map(|n| value(n, src)))
        .or_else(|| {
            let options = hit.one("options").or_else(|| {
                hit.one("target")
                    .and_then(|t| t.next_named_sibling())
                    .filter(|n| n.kind() == "object")
            });
            options.and_then(|o| pair_value(o, "method", src))
        })
        .or_else(|| (protocol == "http").then(|| "GET".to_string()))
        .map(|m| normalize_method(&m));
    let client = hit
        .prop("client")
        .map(str::to_string)
        .or_else(|| hit.one("client").map(|n| text(n, src).to_string()))
        .unwrap_or_else(|| protocol.to_string());
    Some(FactKind::OutboundCall {
        protocol: protocol.to_string(),
        target,
        method,
        client,
    })
}

/// A string value of `key` in a JS object literal.
fn pair_value(obj: Node<'_>, key: &str, src: &[u8]) -> Option<String> {
    let mut cursor = obj.walk();
    let pair = obj.named_children(&mut cursor).find(|c| {
        c.kind() == "pair"
            && c.child_by_field_name("key")
                .map(|k| literal(k, src).unwrap_or_else(|| text(k, src).to_string()))
                .as_deref()
                == Some(key)
    })?;
    literal(pair.child_by_field_name("value")?, src)
}

fn data(hit: &Hit<'_>, src: &[u8]) -> Option<FactKind> {
    let store = hit
        .prop("store")
        .map(str::to_string)
        .or_else(|| hit.one("store").map(|n| value(n, src)))
        .unwrap_or_else(|| "SQL".into());
    let entity = hit.one("entity").map(|n| value(n, src));
    let (op, entity) = if let Some(n) = hit.one("sql") {
        let sql = literal_deep(n, src)?;
        let (op, table) = parse_sql(&sql)?;
        (op.to_string(), entity.or(table))
    } else {
        let op = match (hit.prop("op"), hit.one("op")) {
            (Some(o), _) => o.to_string(),
            (None, Some(n)) => classify_op(text(n, src)).to_string(),
            (None, None) => "use".to_string(),
        };
        (op, entity)
    };
    Some(FactKind::DataAccess {
        store,
        op,
        entity: entity.filter(|e| !e.is_empty()),
    })
}

fn message(hit: &Hit<'_>, src: &[u8]) -> Option<FactKind> {
    let system = hit.prop("system")?.to_string();
    let t = hit.one("topic")?;
    // `topics = {"a", "b"}` / `["a", "b"]`: the first.
    let topic = match t.kind() {
        "element_value_array_initializer" | "collection_literal" | "array_initializer" => {
            literal_deep(t, src)?
        }
        _ => value(t, src),
    };
    if topic.is_empty() {
        return None;
    }
    let direction = match hit.prop("direction")? {
        "produce" => MessageDirection::Produce,
        "consume" => MessageDirection::Consume,
        _ => return None,
    };
    Some(FactKind::Message {
        system,
        topic,
        direction,
    })
}

fn auth(hit: &Hit<'_>, src: &[u8]) -> Option<FactKind> {
    let mechanism = hit
        .prop("mechanism")
        .map(str::to_string)
        .or_else(|| hit.one("mechanism").map(|n| value(n, src)))?;
    let detail = hit
        .prop("detail")
        .map(str::to_string)
        .or_else(|| hit.one("detail").map(|n| value(n, src)));
    Some(FactKind::Auth { mechanism, detail })
}
