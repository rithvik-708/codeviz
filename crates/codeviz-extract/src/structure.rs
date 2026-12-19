//! Structure inside one file: imports, functions, and what runs together.
//!
//! Links UI actions, components and route handlers to the calls, data access,
//! messages and navigation found inside them. Lookups stay inside the file;
//! other files are named by import specifier and resolved later, in core.

use std::collections::BTreeMap;
use std::ops::Range;

use codeviz_core::facts::{Callee, Fact, FactId, FactKind};
use tree_sitter::{Node, Tree};

use crate::text::{literal, one_line, text};

/// Where a local name comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// Import specifier: `./api`, `@/lib/api`, or a Python module path
    /// that ends with the imported name (`app.routers.notes`).
    pub module: String,
    /// Exported name (`a` in `import { a as b }`); None for default and
    /// namespace imports.
    pub name: Option<String>,
}

/// Local names bound by imports and `require` at the top of a file.
#[derive(Debug, Clone, Default)]
pub struct Imports(BTreeMap<String, Import>);

impl Imports {
    pub fn collect(root: Node<'_>, src: &[u8]) -> Imports {
        let mut map = BTreeMap::new();
        let mut cursor = root.walk();
        for stmt in root.named_children(&mut cursor) {
            match stmt.kind() {
                "import_statement" if stmt.child_by_field_name("source").is_some() => {
                    js_import(stmt, src, &mut map)
                }
                "lexical_declaration" | "variable_declaration" => js_require(stmt, src, &mut map),
                "import_from_statement" => py_from_import(stmt, src, &mut map),
                "import_statement" => py_import(stmt, src, &mut map),
                _ => {}
            }
        }
        Imports(map)
    }

    pub fn get(&self, local: &str) -> Option<&Import> {
        self.0.get(local)
    }

    #[cfg(test)]
    pub fn names(&self) -> usize {
        self.0.len()
    }
}

fn js_import(stmt: Node<'_>, src: &[u8], map: &mut BTreeMap<String, Import>) {
    let Some(module) = stmt
        .child_by_field_name("source")
        .and_then(|n| literal(n, src))
    else {
        return;
    };
    let mut cursor = stmt.walk();
    for clause in stmt
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "import_clause")
    {
        let mut c2 = clause.walk();
        for part in clause.named_children(&mut c2) {
            match part.kind() {
                "identifier" => {
                    map.insert(
                        text(part, src).to_string(),
                        Import {
                            module: module.clone(),
                            name: None,
                        },
                    );
                }
                "namespace_import" => {
                    let mut c3 = part.walk();
                    if let Some(id) = part
                        .named_children(&mut c3)
                        .find(|n| n.kind() == "identifier")
                    {
                        map.insert(
                            text(id, src).to_string(),
                            Import {
                                module: module.clone(),
                                name: None,
                            },
                        );
                    }
                }
                "named_imports" => {
                    let mut c3 = part.walk();
                    for spec in part
                        .named_children(&mut c3)
                        .filter(|n| n.kind() == "import_specifier")
                    {
                        let Some(name) = spec.child_by_field_name("name") else {
                            continue;
                        };
                        let local = spec.child_by_field_name("alias").unwrap_or(name);
                        map.insert(
                            text(local, src).to_string(),
                            Import {
                                module: module.clone(),
                                name: Some(text(name, src).to_string()),
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

/// `const x = require("m")`, `const { a, b: c } = require("m")`.
fn js_require(stmt: Node<'_>, src: &[u8], map: &mut BTreeMap<String, Import>) {
    let mut cursor = stmt.walk();
    for decl in stmt
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "variable_declarator")
    {
        let (Some(name), Some(value)) = (
            decl.child_by_field_name("name"),
            decl.child_by_field_name("value"),
        ) else {
            continue;
        };
        let Some(module) = require_specifier(value, src) else {
            continue;
        };
        match name.kind() {
            "identifier" => {
                map.insert(text(name, src).to_string(), Import { module, name: None });
            }
            "object_pattern" => {
                let mut c2 = name.walk();
                for p in name.named_children(&mut c2) {
                    let (local, exported) = match p.kind() {
                        "shorthand_property_identifier_pattern" => (p, p),
                        "pair_pattern" => {
                            match (p.child_by_field_name("value"), p.child_by_field_name("key")) {
                                (Some(v), Some(k)) if v.kind() == "identifier" => (v, k),
                                _ => continue,
                            }
                        }
                        _ => continue,
                    };
                    map.insert(
                        text(local, src).to_string(),
                        Import {
                            module: module.clone(),
                            name: Some(text(exported, src).to_string()),
                        },
                    );
                }
            }
            _ => {}
        }
    }
}

/// The specifier of `require("m")` or `await import("m")`.
pub fn require_specifier(node: Node<'_>, src: &[u8]) -> Option<String> {
    let call = if node.kind() == "await_expression" {
        node.named_child(0)?
    } else {
        node
    };
    if call.kind() != "call_expression" {
        return None;
    }
    let f = call.child_by_field_name("function")?;
    if !matches!(text(f, src), "require" | "import") {
        return None;
    }
    literal(call.child_by_field_name("arguments")?.named_child(0)?, src)
}

/// `from a.b import c as d` binds `d` to module `a.b.c`.
fn py_from_import(stmt: Node<'_>, src: &[u8], map: &mut BTreeMap<String, Import>) {
    let Some(module) = stmt.child_by_field_name("module_name") else {
        return;
    };
    let base = text(module, src).to_string();
    let mut cursor = stmt.walk();
    for n in stmt.children_by_field_name("name", &mut cursor) {
        let (name, local) = match n.kind() {
            "aliased_import" => match (
                n.child_by_field_name("name"),
                n.child_by_field_name("alias"),
            ) {
                (Some(a), Some(b)) => (text(a, src), text(b, src)),
                _ => continue,
            },
            _ => (text(n, src), text(n, src)),
        };
        let sep = if base.ends_with('.') { "" } else { "." };
        map.insert(
            local.to_string(),
            Import {
                module: format!("{base}{sep}{name}"),
                name: Some(name.to_string()),
            },
        );
    }
}

/// `import a.b` binds `a`; `import a.b as c` binds `c` to `a.b`.
fn py_import(stmt: Node<'_>, src: &[u8], map: &mut BTreeMap<String, Import>) {
    let mut cursor = stmt.walk();
    for n in stmt.children_by_field_name("name", &mut cursor) {
        let (module, local) = match n.kind() {
            "aliased_import" => match (
                n.child_by_field_name("name"),
                n.child_by_field_name("alias"),
            ) {
                (Some(a), Some(b)) => (text(a, src).to_string(), text(b, src).to_string()),
                _ => continue,
            },
            _ => {
                let t = text(n, src);
                let first = t.split('.').next().unwrap_or(t);
                (first.to_string(), first.to_string())
            }
        };
        map.insert(local, Import { module, name: None });
    }
}

/// Leftmost identifier of `a.b.c` (JS member expression or Python attribute).
/// None through a call: `getCart().then` is not something `getCart` exports.
pub fn root_name<'s>(node: Node<'_>, src: &'s [u8]) -> Option<&'s str> {
    let mut n = node;
    for _ in 0..16 {
        match n.kind() {
            "identifier" => return Some(text(n, src)),
            "member_expression" | "attribute" | "field_access" => {
                n = n.child_by_field_name("object")?
            }
            // Go `a.b`, Kotlin `a.b` (no field names: the first child).
            "selector_expression" => n = n.child_by_field_name("operand")?,
            "navigation_expression" => n = n.named_child(0)?,
            "simple_identifier" => return Some(text(n, src)),
            _ => return None,
        }
    }
    None
}

/// Last name of `a.b.c`.
fn last_name<'s>(node: Node<'_>, src: &'s [u8]) -> Option<&'s str> {
    match node.kind() {
        "identifier" => Some(text(node, src)),
        "member_expression" => node.child_by_field_name("property").map(|p| text(p, src)),
        "attribute" => node.child_by_field_name("attribute").map(|p| text(p, src)),
        "selector_expression" => node.child_by_field_name("field").map(|p| text(p, src)),
        "field_access" => node.child_by_field_name("field").map(|p| text(p, src)),
        "simple_identifier" => Some(text(node, src)),
        "navigation_expression" => {
            let suffix = node.named_child(node.named_child_count().checked_sub(1)? as u32)?;
            let mut c = suffix.walk();
            let name = suffix
                .named_children(&mut c)
                .find(|n| n.kind() == "simple_identifier");
            name.map(|n| text(n, src))
        }
        _ => None,
    }
}

/// Clients made at module level and bound to a name, by that name:
/// `const stripe = new Stripe(...)`, `r = redis.Redis(...)`. The value is
/// the effect fact found at the constructor.
fn clients(
    root: Node<'_>,
    src: &[u8],
    effects: &[Effect],
    funcs: &[Func],
) -> BTreeMap<String, FactId> {
    let mut out = BTreeMap::new();
    for e in effects.iter().filter(|e| e.client) {
        if funcs.iter().any(|f| f.range.contains(&e.at)) {
            continue;
        }
        let Some(mut n) = root.descendant_for_byte_range(e.at, e.at) else {
            continue;
        };
        for _ in 0..8 {
            let Some(p) = n.parent() else {
                break;
            };
            let (name, value) = match p.kind() {
                "variable_declarator" => (
                    p.child_by_field_name("name"),
                    p.child_by_field_name("value"),
                ),
                "assignment" => (
                    p.child_by_field_name("left"),
                    p.child_by_field_name("right"),
                ),
                k if k.ends_with("statement") || k == "program" || k == "module" => break,
                _ => {
                    n = p;
                    continue;
                }
            };
            if let (Some(name), Some(value)) = (name, value)
                && name.kind() == "identifier"
                && value.byte_range().contains(&e.at)
            {
                out.entry(text(name, src).to_string())
                    .or_insert_with(|| e.id.clone());
            }
            break;
        }
    }
    out
}

const FUNCTION_KINDS: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "generator_function",
    "function",
    "arrow_function",
    "method_definition",
    "function_definition",
    "lambda",
    "function_item",
    "closure_expression",
    // Go
    "method_declaration",
    "func_literal",
    // Java (method_declaration above)
    "constructor_declaration",
    "lambda_expression",
    // Kotlin (function_declaration above)
    "anonymous_function",
    "lambda_literal",
];

const CALL_KINDS: &[&str] = &["call_expression", "call"];

/// The callee of a call node: `function:` in most grammars, a Java
/// `method_invocation`'s name when it has no receiver (`helper()`), and a
/// Kotlin call's first child.
fn callee(n: Node<'_>) -> Option<Node<'_>> {
    if n.kind() == "method_invocation" {
        return match n.child_by_field_name("object") {
            None => n.child_by_field_name("name"),
            Some(_) => None,
        };
    }
    if !CALL_KINDS.contains(&n.kind()) {
        return None;
    }
    n.child_by_field_name("function").or_else(|| {
        n.named_child(0)
            .filter(|c| matches!(c.kind(), "simple_identifier" | "navigation_expression"))
    })
}

#[derive(Debug, Clone)]
struct Func {
    range: Range<usize>,
    name: Option<String>,
    /// The value of a JSX attribute (`onClick={() => ...}`): an event handler.
    jsx_handler: bool,
}

#[derive(Debug, Clone)]
enum Target {
    Imported(Callee),
    Local(String),
}

#[derive(Debug, Clone)]
struct Call {
    at: usize,
    target: Target,
}

/// A fact found in this file that work can lead to.
#[derive(Debug, Clone)]
pub struct Effect {
    pub at: usize,
    pub id: FactId,
    /// Made once and called through by name (`const stripe = new Stripe()`).
    pub client: bool,
}

/// A route fact and the code that handles it.
#[derive(Debug, Clone)]
pub struct RouteBody {
    pub id: FactId,
    pub body: Range<usize>,
    pub line: u32,
    pub col: usize,
    pub handler: Option<String>,
    /// A frontend page: link it to the component it renders, nothing more.
    pub page: bool,
}

/// A `component` or `action` query match, as the engine hands it over.
#[derive(Debug, Clone, Copy)]
pub enum Marked<'t> {
    Component {
        node: Node<'t>,
        name: Node<'t>,
    },
    Action {
        node: Node<'t>,
        event: Option<&'t str>,
        event_node: Option<Node<'t>>,
        handler: Node<'t>,
    },
}

/// One file's structure.
pub struct Structure<'a> {
    src: &'a [u8],
    imports: &'a Imports,
    funcs: Vec<Func>,
    calls: Vec<Call>,
    effects: Vec<Effect>,
    /// A Go file: functions of the package may live in sibling files.
    go: bool,
    /// Go: local names of imported packages (`handlers`, an alias).
    go_pkgs: Vec<String>,
}

impl<'a> Structure<'a> {
    pub fn new(
        tree: &Tree,
        path: &str,
        src: &'a [u8],
        imports: &'a Imports,
        mut effects: Vec<Effect>,
    ) -> Self {
        effects.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
        let python = path.ends_with(".py");
        let go = path.ends_with(".go");
        let mut funcs = Vec::new();
        let mut raw_calls: Vec<(usize, Node<'_>)> = Vec::new();
        let mut cursor = tree.walk();
        // Iterative pre-order walk over every node.
        'walk: loop {
            let n = cursor.node();
            if FUNCTION_KINDS.contains(&n.kind()) {
                funcs.push(Func {
                    range: n.byte_range(),
                    name: function_name(n, src),
                    jsx_handler: n.parent().is_some_and(|p| p.kind() == "jsx_expression")
                        && n.parent()
                            .and_then(|p| p.parent())
                            .is_some_and(|p| p.kind() == "jsx_attribute"),
                });
            }
            if let Some(f) = callee(n) {
                raw_calls.push((n.start_byte(), f));
            }
            if cursor.goto_first_child() {
                continue;
            }
            loop {
                if cursor.goto_next_sibling() {
                    continue 'walk;
                }
                if !cursor.goto_parent() {
                    break 'walk;
                }
            }
        }
        // `stripe.paymentIntents.create(...)` inside a handler uses the client
        // made at module level (`const stripe = new Stripe(...)`): the work is
        // the client's fact, found where it is used.
        let clients = clients(tree.root_node(), src, &effects, &funcs);
        if !clients.is_empty() {
            let mut uses = Vec::new();
            for (at, f) in &raw_calls {
                if let Some(id) = root_name(*f, src).and_then(|r| clients.get(r))
                    && funcs.iter().any(|g| g.range.contains(at))
                    && !effects.iter().any(|e| e.at == *at)
                {
                    uses.push(Effect {
                        at: *at,
                        id: id.clone(),
                        client: false,
                    });
                }
            }
            effects.extend(uses);
            effects.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
        }
        let named: Vec<String> = funcs.iter().filter_map(|f| f.name.clone()).collect();
        let calls = raw_calls
            .into_iter()
            // A call that is itself a fact (`api.get("/orders")`) is not followed.
            .filter(|(at, _)| !effects.iter().any(|e| e.at == *at))
            .filter_map(|(at, f)| {
                let target = resolve_callee(f, src, imports, &named, go)?;
                if let Target::Imported(c) = &target
                    && !c
                        .module
                        .as_deref()
                        .is_some_and(|m| is_repo_module(m, path, python))
                {
                    return None;
                }
                Some(Call { at, target })
            })
            .collect();
        let go_pkgs = if go {
            go_package_names(tree.root_node(), src)
        } else {
            vec![]
        };
        Structure {
            src,
            imports,
            funcs,
            calls,
            effects,
            go,
            go_pkgs,
        }
    }

    /// The smallest named function containing `at`.
    fn innermost_named(&self, at: usize) -> Option<usize> {
        self.funcs
            .iter()
            .enumerate()
            .filter(|(_, f)| f.name.is_some() && f.range.contains(&at))
            .min_by_key(|(_, f)| f.range.len())
            .map(|(i, _)| i)
    }

    fn named(&self, name: &str) -> Vec<&Func> {
        self.funcs
            .iter()
            .filter(|f| f.name.as_deref() == Some(name))
            .collect()
    }

    /// Effects and imported calls inside `range`, plus (with `helpers`) those
    /// of same-file functions called from it.
    fn gather(&self, range: &Range<usize>, helpers: bool) -> (Vec<FactId>, Vec<Callee>) {
        self.gather_where(range, helpers, |_| true)
    }

    fn gather_where(
        &self,
        range: &Range<usize>,
        helpers: bool,
        keep: impl Fn(usize) -> bool,
    ) -> (Vec<FactId>, Vec<Callee>) {
        let mut effects: Vec<FactId> = self
            .effects
            .iter()
            .filter(|e| range.contains(&e.at) && keep(e.at))
            .map(|e| e.id.clone())
            .collect();
        let mut calls: Vec<Callee> = Vec::new();
        for c in self
            .calls
            .iter()
            .filter(|c| range.contains(&c.at) && keep(c.at))
        {
            match &c.target {
                Target::Imported(callee) => calls.push(callee.clone()),
                Target::Local(name) if helpers => {
                    for f in self.named(name) {
                        // A helper inside the range is already counted.
                        if range.start <= f.range.start && f.range.end <= range.end {
                            continue;
                        }
                        let (e, c) = self.gather(&f.range, false);
                        effects.extend(e);
                        calls.extend(c);
                    }
                }
                Target::Local(_) => {}
            }
        }
        dedup_keep_order(&mut effects);
        calls.sort();
        calls.dedup();
        (effects, calls)
    }

    /// `Function` facts: named functions with effects, and route handlers.
    pub fn functions(&self, path: &str, routes: &[RouteBody]) -> Vec<Fact> {
        let mut out = Vec::new();
        for (i, f) in self.funcs.iter().enumerate() {
            let Some(name) = &f.name else { continue };
            let own = |at: usize| self.innermost_named(at) == Some(i);
            let (effects, calls) = self.gather_where(&f.range, false, own);
            if effects.is_empty() {
                continue;
            }
            let (line, col) = position(self.src, f.range.start);
            out.push(fact_at(
                path,
                line,
                col,
                FactKind::Function {
                    name: Some(name.clone()),
                    route: None,
                    effects,
                    calls,
                },
            ));
        }
        for r in routes {
            if r.page {
                if let Some(c) = r.handler.as_deref().and_then(|h| self.page_component(h)) {
                    out.push(fact_at(
                        path,
                        r.line,
                        r.col,
                        FactKind::Function {
                            name: None,
                            route: Some(r.id.clone()),
                            effects: vec![],
                            calls: vec![c],
                        },
                    ));
                }
                continue;
            }
            let (mut effects, mut calls) = self.gather(&r.body, true);
            if let Some(h) = &r.handler {
                self.add_handler(h, &r.body, &mut effects, &mut calls);
            }
            dedup_keep_order(&mut effects);
            calls.sort();
            calls.dedup();
            if effects.is_empty() && calls.is_empty() {
                continue;
            }
            out.push(fact_at(
                path,
                r.line,
                r.col,
                FactKind::Function {
                    name: None,
                    route: Some(r.id.clone()),
                    effects,
                    calls,
                },
            ));
        }
        out
    }

    /// The component a page renders: imported, or defined in this file.
    fn page_component(&self, handler: &str) -> Option<Callee> {
        if let Some(imp) = self.imports.get(handler) {
            return Some(Callee {
                name: imp.name.clone().unwrap_or_else(|| handler.to_string()),
                module: Some(imp.module.clone()),
            });
        }
        (!self.named(handler).is_empty()).then(|| Callee {
            name: handler.to_string(),
            module: None,
        })
    }

    /// A route handler named outside the route: a function in this file, or an import.
    fn add_handler(
        &self,
        handler: &str,
        body: &Range<usize>,
        effects: &mut Vec<FactId>,
        calls: &mut Vec<Callee>,
    ) {
        let plain = handler
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '$');
        if plain {
            let local: Vec<&Func> = self
                .named(handler)
                .into_iter()
                .filter(|f| !(body.start <= f.range.start && f.range.end <= body.end))
                .collect();
            if !local.is_empty() {
                for f in local {
                    let (e, c) = self.gather(&f.range, true);
                    effects.extend(e);
                    calls.extend(c);
                }
                return;
            }
        }
        let root = handler.split(['.', ':']).next().unwrap_or(handler);
        let last = handler.rsplit(['.', ':']).next().unwrap_or(handler);
        if self.imports.get(root).is_none() && !last.is_empty() && last != handler {
            // A method value (Go `h.getOrder`): a method defined in this file.
            let local: Vec<&Func> = self
                .named(last)
                .into_iter()
                .filter(|f| !(body.start <= f.range.start && f.range.end <= body.end))
                .collect();
            for f in &local {
                let (e, c) = self.gather(&f.range, true);
                effects.extend(e);
                calls.extend(c);
            }
            if !local.is_empty() {
                return;
            }
        }
        // Not `handlers.GetOrder` from another package: that is not followed.
        if self.go && !last.is_empty() && !self.go_pkgs.iter().any(|p| p == root) {
            // A handler defined in a sibling file of the package.
            calls.push(Callee {
                name: last.to_string(),
                module: Some(GO_PACKAGE.into()),
            });
            return;
        }
        if let Some(imp) = self.imports.get(root) {
            let name = if root == handler {
                imp.name.clone().unwrap_or_else(|| last.to_string())
            } else {
                last.to_string()
            };
            calls.push(Callee {
                name,
                module: Some(imp.module.clone()),
            });
        }
    }

    /// `Component` and `UiAction` facts from the query matches.
    pub fn marked(&self, path: &str, marked: &[Marked<'_>]) -> Vec<Fact> {
        let components: Vec<(Range<usize>, String)> = marked
            .iter()
            .filter_map(|m| match m {
                Marked::Component { node, name } => {
                    Some((node.byte_range(), text(*name, self.src).to_string()))
                }
                Marked::Action { .. } => None,
            })
            .collect();
        let mut out = Vec::new();
        for m in marked {
            match *m {
                Marked::Component { node, name } => {
                    if let Some(f) = self.component(path, node, text(name, self.src)) {
                        out.push(f);
                    }
                }
                Marked::Action {
                    node,
                    event,
                    event_node,
                    handler,
                } => {
                    let component = components
                        .iter()
                        .filter(|(r, _)| r.contains(&node.start_byte()))
                        .min_by_key(|(r, _)| r.len())
                        .map(|(_, n)| n.clone());
                    let event = event
                        .map(str::to_string)
                        .or_else(|| event_node.map(|n| text(n, self.src).to_string()))
                        .unwrap_or_default();
                    if let Some(f) = self.action(path, node, &event, handler, component) {
                        out.push(f);
                    }
                }
            }
        }
        out
    }

    fn component(&self, path: &str, node: Node<'_>, name: &str) -> Option<Fact> {
        let mut renders: Vec<Callee> = Vec::new();
        let mut has_jsx = false;
        let mut cursor = node.walk();
        'walk: loop {
            let n = cursor.node();
            if n.kind().starts_with("jsx_") {
                has_jsx = true;
            }
            if matches!(n.kind(), "jsx_opening_element" | "jsx_self_closing_element")
                && let Some(tag) = n.child_by_field_name("name")
                && tag.kind() == "identifier"
            {
                let t = text(tag, self.src);
                if t.starts_with(|c: char| c.is_ascii_uppercase()) {
                    if let Some(imp) = self.imports.get(t) {
                        if is_local_module(&imp.module) {
                            renders.push(Callee {
                                name: imp.name.clone().unwrap_or_else(|| t.to_string()),
                                module: Some(imp.module.clone()),
                            });
                        }
                    } else if t != name && !self.named(t).is_empty() {
                        renders.push(Callee {
                            name: t.to_string(),
                            module: None,
                        });
                    }
                }
            }
            if cursor.goto_first_child() {
                continue;
            }
            loop {
                if cursor.node().id() == node.id() {
                    break 'walk;
                }
                if cursor.goto_next_sibling() {
                    continue 'walk;
                }
                if !cursor.goto_parent() {
                    break 'walk;
                }
            }
        }
        if !has_jsx {
            return None;
        }
        renders.sort();
        renders.dedup();
        let range = node.byte_range();
        // What runs on render: not inside a named function or an event handler,
        // only inside anonymous callbacks (`useEffect(() => ...)`, `.map(...)`).
        let on_render = |at: usize| {
            self.funcs.iter().all(|f| {
                let inner = f.range.contains(&at)
                    && range.start <= f.range.start
                    && f.range.end <= range.end
                    && f.range != range;
                !inner || (f.name.is_none() && !f.jsx_handler)
            })
        };
        let (effects, calls) = self.gather_where(&range, false, on_render);
        // Kept even when empty: a screen's actions are found through its
        // component, and a form page may render nothing and load nothing.
        Some(crate::engine::make_fact(
            path,
            node,
            FactKind::Component {
                name: name.to_string(),
                renders,
                effects,
                calls,
            },
        ))
    }

    fn action(
        &self,
        path: &str,
        node: Node<'_>,
        event: &str,
        handler: Node<'_>,
        component: Option<String>,
    ) -> Option<Fact> {
        // `handleSubmit(onSubmit)` (react-hook-form) wraps the real handler.
        let handler = if CALL_KINDS.contains(&handler.kind()) {
            handler
                .child_by_field_name("arguments")
                .and_then(|a| a.named_child(0))
                .unwrap_or(handler)
        } else {
            handler
        };
        let mut name = None;
        let (effects, calls) = if FUNCTION_KINDS.contains(&handler.kind()) {
            self.gather(&handler.byte_range(), true)
        } else if handler.kind() == "identifier" {
            let h = text(handler, self.src);
            name = Some(h.to_string());
            let local = self.named(h);
            // The closest definition: one inside the same component first.
            let best = local
                .iter()
                .filter(|f| f.range.start <= node.start_byte() && node.end_byte() <= f.range.end)
                .min_by_key(|f| f.range.len())
                .or_else(|| local.first());
            match (best, self.imports.get(h)) {
                (Some(f), _) => self.gather(&f.range, true),
                (None, Some(imp)) => (
                    vec![],
                    vec![Callee {
                        name: imp.name.clone().unwrap_or_else(|| h.to_string()),
                        module: Some(imp.module.clone()),
                    }],
                ),
                (None, None) => (vec![], vec![]),
            }
        } else {
            name = Some(one_line(text(handler, self.src), 40));
            (vec![], vec![])
        };
        if effects.is_empty() && calls.is_empty() {
            return None;
        }
        let event = event.strip_prefix("on").unwrap_or(event).to_lowercase();
        Some(crate::engine::make_fact(
            path,
            node,
            FactKind::UiAction {
                event: if event == "action" {
                    "submit".into()
                } else {
                    event
                },
                label: element_label(node, self.src),
                component,
                handler: name,
                effects,
                calls,
            },
        ))
    }
}

/// Specifiers that point into the repo (`./x`, `../x`, `@/x`, `~/x`, `#x`).
pub fn is_local_module(m: &str) -> bool {
    m.starts_with('.') || m.starts_with("@/") || m.starts_with("~/") || m.starts_with('#')
}

/// A module of this repo rather than a package: a local specifier, or in
/// Python a package that is on the importing file's own path (`app.services`
/// from `app/main.py`). Calls into packages are not followed.
fn is_repo_module(m: &str, path: &str, python: bool) -> bool {
    if is_local_module(m) {
        return true;
    }
    if !python {
        return false;
    }
    let first = m.split('.').next().unwrap_or("");
    !first.is_empty() && path.split('/').rev().skip(1).any(|d| d == first)
}

/// Local names of a Go file's imports: the alias, else the last path segment
/// that is not a major version (`echo` for `.../echo/v4`, `yaml` for `yaml.v3`).
fn go_package_names(root: Node<'_>, src: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        match n.kind() {
            "source_file" | "import_declaration" | "import_spec_list" => {
                let mut c = n.walk();
                stack.extend(n.named_children(&mut c));
            }
            "import_spec" => {
                if let Some(alias) = n.child_by_field_name("name") {
                    out.push(text(alias, src).to_string());
                    continue;
                }
                let Some(path) = n.child_by_field_name("path") else {
                    continue;
                };
                let path = text(path, src).trim_matches(['"', '`']);
                let is_version = |s: &&str| {
                    s.strip_prefix('v')
                        .is_some_and(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
                };
                if let Some(last) = path.split('/').rev().find(|s| !is_version(s)) {
                    out.push(last.split('.').next().unwrap_or(last).to_string());
                }
            }
            _ => {}
        }
    }
    out
}

/// Go builtins: never a function of the package.
const GO_BUILTINS: &[&str] = &[
    "append", "cap", "clear", "close", "complex", "copy", "delete", "imag", "len", "make", "max",
    "min", "new", "panic", "print", "println", "real", "recover",
];

/// Same-package callee in Go (`.`): a function in this directory.
pub const GO_PACKAGE: &str = ".";

fn resolve_callee(
    f: Node<'_>,
    src: &[u8],
    imports: &Imports,
    named: &[String],
    go: bool,
) -> Option<Target> {
    // Go: `notify(o)` with no definition in this file is a function of the
    // package, defined in a sibling file.
    if go && f.kind() == "identifier" {
        let name = text(f, src);
        if named.iter().any(|n| n == name) {
            return Some(Target::Local(name.to_string()));
        }
        if GO_BUILTINS.contains(&name) {
            return None;
        }
        return Some(Target::Imported(Callee {
            name: name.to_string(),
            module: Some(GO_PACKAGE.into()),
        }));
    }
    let root = root_name(f, src)?;
    let last = last_name(f, src)?;
    // Classes (`Order.objects.filter`, `new Client()`) are not functions to follow.
    if root.starts_with(|c: char| c.is_ascii_uppercase()) {
        return None;
    }
    if let Some(imp) = imports.get(root) {
        let name = if f.kind() == "identifier" {
            imp.name.clone().unwrap_or_else(|| last.to_string())
        } else {
            // `ns.createOrder()` on a module, or `api.cancel()` on an exported
            // object of functions; not `prisma.order.findMany()`.
            let depth = text(f, src).matches('.').count();
            if depth > 1 || (imp.name.is_some() && depth != 1) {
                return None;
            }
            last.to_string()
        };
        return Some(Target::Imported(Callee {
            name,
            module: Some(imp.module.clone()),
        }));
    }
    (matches!(f.kind(), "identifier" | "simple_identifier") && named.iter().any(|n| n == last))
        .then(|| Target::Local(last.to_string()))
}

fn function_name(n: Node<'_>, src: &[u8]) -> Option<String> {
    if let Some(name) = n.child_by_field_name("name") {
        return Some(text(name, src).to_string());
    }
    // Kotlin: `fun name(...)` has no field names.
    if n.kind() == "function_declaration" {
        let mut c = n.walk();
        return n
            .named_children(&mut c)
            .find(|x| x.kind() == "simple_identifier")
            .map(|x| text(x, src).to_string());
    }
    let parent = n.parent()?;
    let named = match parent.kind() {
        "variable_declarator" => parent
            .child_by_field_name("name")
            .filter(|x| x.kind() == "identifier")
            .map(|x| text(x, src).to_string()),
        "pair" => parent
            .child_by_field_name("key")
            .map(|k| literal(k, src).unwrap_or_else(|| text(k, src).to_string())),
        "assignment_expression" => parent
            .child_by_field_name("left")
            .and_then(|l| last_name(l, src).map(str::to_string)),
        "public_field_definition" | "field_definition" => parent
            .child_by_field_name("name")
            .or_else(|| parent.child_by_field_name("property"))
            .map(|x| text(x, src).to_string()),
        _ => None,
    };
    named.filter(|s| !s.is_empty())
}

/// Visible text of the element an event attribute is on: a button's caption,
/// or for a form, its submit button's caption.
fn element_label(attr: Node<'_>, src: &[u8]) -> Option<String> {
    let opening = attr.parent()?;
    if opening.kind() == "jsx_self_closing_element" {
        let mut cursor = opening.walk();
        let found = opening.named_children(&mut cursor).find_map(|a| {
            if a.kind() != "jsx_attribute" {
                return None;
            }
            let key = text(a.named_child(0)?, src);
            if !matches!(key, "label" | "title" | "aria-label" | "value") {
                return None;
            }
            literal(a.named_child(1)?, src)
        });
        return found.map(|s| one_line(&s, 40)).filter(|s| !s.is_empty());
    }
    let element = opening.parent()?;
    let tag = opening
        .child_by_field_name("name")
        .map(|n| text(n, src))
        .unwrap_or("");
    let own = direct_text(element, src);
    if !own.is_empty() && tag != "form" {
        return Some(one_line(&own, 40));
    }
    if tag == "form" {
        return button_text(element, src, 0).map(|s| one_line(&s, 40));
    }
    None
}

fn direct_text(element: Node<'_>, src: &[u8]) -> String {
    let mut cursor = element.walk();
    let parts: Vec<&str> = element
        .named_children(&mut cursor)
        .filter(|c| c.kind() == "jsx_text")
        .map(|c| text(c, src).trim())
        .filter(|t| !t.is_empty())
        .collect();
    parts.join(" ")
}

fn button_text(node: Node<'_>, src: &[u8], depth: u32) -> Option<String> {
    if depth > 12 {
        return None;
    }
    let mut cursor = node.walk();
    let children: Vec<Node<'_>> = node.named_children(&mut cursor).collect();
    for c in children {
        if c.kind() == "jsx_element"
            && let Some(open) = c.child_by_field_name("open_tag")
            && let Some(tag) = open.child_by_field_name("name")
            && matches!(text(tag, src), "button" | "Button")
        {
            let t = direct_text(c, src);
            if !t.is_empty() {
                return Some(t);
            }
        }
        if let Some(t) = button_text(c, src, depth + 1) {
            return Some(t);
        }
    }
    None
}

fn dedup_keep_order(v: &mut Vec<FactId>) {
    let mut seen = std::collections::BTreeSet::new();
    v.retain(|x| seen.insert(x.clone()));
}

/// 1-based line and 0-based column of a byte offset.
fn position(src: &[u8], at: usize) -> (u32, usize) {
    let before = &src[..at.min(src.len())];
    let line = before.iter().filter(|b| **b == b'\n').count() as u32 + 1;
    let col = before.iter().rev().take_while(|b| **b != b'\n').count();
    (line, col)
}

fn fact_at(path: &str, line: u32, col: usize, kind: FactKind) -> Fact {
    crate::engine::fact_at(path, line, col, kind)
}
