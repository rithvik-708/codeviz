//! Cross-file resolution for workflows: import specifiers to files, router
//! mounts to full route paths, frontend calls to backend routes, and named
//! functions to what they do. Shallow on purpose: a link that is not unique
//! is dropped rather than guessed.

use std::collections::{BTreeMap, BTreeSet};

use crate::enrich::{fact_unit, url_host};
use crate::facts::{Callee, Fact, FactId, FactKind, Facts};
use crate::routes::{join_paths, normalize_path};
use crate::stack::StackProfile;

/// How deep calls are followed from a handler (`handler → client fn → ...`).
const MAX_CALL_DEPTH: u32 = 3;
/// How many mounts a route can sit under (`/api` → `/v1` → router).
const MAX_MOUNT_DEPTH: u32 = 4;

/// A backend route with its full path after cross-file mounts.
#[derive(Debug, Clone)]
pub struct ApiRoute<'a> {
    pub fact: &'a Fact,
    pub method: String,
    /// Path as written, with mount prefixes joined in front.
    pub path: String,
    pub pattern: String,
    pub unit: Option<String>,
}

/// How a call was matched to a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchKind {
    Exact,
    /// The call path is the route's tail (`/orders` for `/api/orders`): an
    /// HTTP client with a base path.
    Suffix,
}

/// Lookup tables over the code facts of one run.
pub struct Index<'a> {
    pub facts: &'a Facts,
    pub profile: &'a StackProfile,
    by_id: BTreeMap<&'a FactId, &'a Fact>,
    /// Files with code facts, and the unit each belongs to.
    files: BTreeMap<&'a str, Option<&'a str>>,
    functions: BTreeMap<(&'a str, &'a str), Vec<&'a Fact>>,
    route_fns: BTreeMap<&'a FactId, Vec<&'a Fact>>,
    components: BTreeMap<&'a str, Vec<&'a Fact>>,
    pub routes: Vec<ApiRoute<'a>>,
}

impl<'a> Index<'a> {
    pub fn new(profile: &'a StackProfile, facts: &'a Facts) -> Index<'a> {
        let mut ix = Index {
            facts,
            profile,
            by_id: BTreeMap::new(),
            files: BTreeMap::new(),
            functions: BTreeMap::new(),
            route_fns: BTreeMap::new(),
            components: BTreeMap::new(),
            routes: Vec::new(),
        };
        for f in facts.facts.iter().filter(|f| f.kind.is_code()) {
            ix.by_id.insert(&f.id, f);
            ix.files.entry(f.span.file.as_str()).or_insert(fact_unit(f));
            match &f.kind {
                FactKind::Function {
                    name: Some(n),
                    route: None,
                    ..
                } => ix
                    .functions
                    .entry((f.span.file.as_str(), n.as_str()))
                    .or_default()
                    .push(f),
                FactKind::Function { route: Some(r), .. } => {
                    ix.route_fns.entry(r).or_default().push(f)
                }
                FactKind::Component { .. } => ix
                    .components
                    .entry(f.span.file.as_str())
                    .or_default()
                    .push(f),
                _ => {}
            }
        }
        ix.routes = ix.api_routes();
        ix
    }

    pub fn get(&self, id: &FactId) -> Option<&'a Fact> {
        self.by_id.get(id).copied()
    }

    /// The file an import specifier in `from` points at, among files with
    /// code facts. None unless exactly one file fits.
    pub fn resolve_module(&self, from: &str, spec: &str) -> Option<&'a str> {
        let python = from.ends_with(".py");
        let candidates: Vec<String> = if python {
            python_candidates(from, spec)
        } else if spec.starts_with('.') {
            let base = join_rel(parent(from), spec)?;
            js_candidates(&base)
        } else {
            // A path alias (`@/lib/api`): match by tail, preferring the
            // caller's unit. A bare package is not in the repo.
            let rest = ["@/", "~/", "#"]
                .iter()
                .find_map(|p| spec.strip_prefix(p))?;
            return self.by_tail(from, &js_candidates(rest));
        };
        if python && !spec.starts_with('.') {
            return self.by_tail(from, &candidates);
        }
        candidates
            .iter()
            .find_map(|c| self.files.get_key_value(c.as_str()).map(|(k, _)| *k))
    }

    /// The single known file that ends with one of `tails` (tried in order),
    /// preferring files in the same unit as `from`.
    fn by_tail(&self, from: &str, tails: &[String]) -> Option<&'a str> {
        let unit = self.files.get(from).copied().flatten();
        for tail in tails {
            let hits: Vec<&'a str> = self
                .files
                .keys()
                .copied()
                .filter(|f| *f == tail || f.ends_with(&format!("/{tail}")))
                .collect();
            let same: Vec<&'a str> = hits
                .iter()
                .copied()
                .filter(|f| self.files.get(f).copied().flatten() == unit)
                .collect();
            match (same.len(), hits.len()) {
                (1, _) => return Some(same[0]),
                (0, 1) => return Some(hits[0]),
                (0, 0) => continue,
                _ => return None,
            }
        }
        None
    }

    /// Named `Function` facts a callee resolves to.
    pub fn functions_for(&self, from: &str, c: &Callee) -> Vec<&'a Fact> {
        // Go: a function of the package, in any file of the caller's directory.
        // Only a name defined once: methods of two types may share a name, and
        // without types there is no telling which one is meant.
        if from.ends_with(".go") && c.module.as_deref() == Some(".") {
            let dir = parent(from);
            let found: Vec<&'a Fact> = self
                .functions
                .iter()
                .filter(|((f, n), _)| *n == c.name && f.ends_with(".go") && parent(f) == dir)
                .flat_map(|(_, v)| v.iter().copied())
                .collect();
            return if found.len() == 1 { found } else { vec![] };
        }
        let file = match &c.module {
            None => Some(from),
            Some(m) => self.resolve_module(from, m),
        };
        file.and_then(|f| self.functions.get(&(f, c.name.as_str())))
            .cloned()
            .unwrap_or_default()
    }

    /// `Component` facts a rendered element resolves to. A default import may
    /// use another local name: then a file with one component is enough.
    pub fn components_for(&self, from: &str, c: &Callee) -> Vec<&'a Fact> {
        let file = match &c.module {
            None => Some(from),
            Some(m) => self.resolve_module(from, m),
        };
        let Some(list) = file.and_then(|f| self.components.get(f)) else {
            return vec![];
        };
        let named: Vec<&'a Fact> = list
            .iter()
            .copied()
            .filter(|f| matches!(&f.kind, FactKind::Component { name, .. } if *name == c.name))
            .collect();
        if named.is_empty() && c.module.is_some() && list.len() == 1 {
            return list.clone();
        }
        named
    }

    pub fn components_in(&self, file: &str) -> Vec<&'a Fact> {
        self.components.get(file).cloned().unwrap_or_default()
    }

    /// Facts reached from `effects` and `calls` found in `file`: the effects
    /// themselves, then what called functions do, a few levels deep.
    pub fn expand(&self, file: &str, effects: &[FactId], calls: &[Callee]) -> Vec<FactId> {
        let mut out: Vec<FactId> = Vec::new();
        let mut seen_fns: BTreeSet<&FactId> = BTreeSet::new();
        self.expand_into(file, effects, calls, 0, &mut out, &mut seen_fns);
        out
    }

    fn expand_into(
        &self,
        file: &str,
        effects: &[FactId],
        calls: &[Callee],
        depth: u32,
        out: &mut Vec<FactId>,
        seen_fns: &mut BTreeSet<&'a FactId>,
    ) {
        for e in effects {
            if !out.contains(e) && self.by_id.contains_key(e) {
                out.push(e.clone());
            }
        }
        if depth >= MAX_CALL_DEPTH {
            return;
        }
        for c in calls {
            for f in self.functions_for(file, c) {
                if !seen_fns.insert(&f.id) {
                    continue;
                }
                if let FactKind::Function { effects, calls, .. } = &f.kind {
                    self.expand_into(&f.span.file, effects, calls, depth + 1, out, seen_fns);
                }
            }
        }
    }

    /// What a route's handler does.
    pub fn route_effects(&self, route: &FactId) -> Vec<FactId> {
        let mut out = Vec::new();
        for f in self.route_fns.get(route).into_iter().flatten() {
            if let FactKind::Function { effects, calls, .. } = &f.kind {
                for e in self.expand(&f.span.file, effects, calls) {
                    if !out.contains(&e) {
                        out.push(e);
                    }
                }
            }
        }
        out
    }

    /// The component a page route renders, as (file, Component fact).
    pub fn page_component(&self, page: &Fact) -> Option<&'a Fact> {
        let file = page.span.file.as_str();
        for f in self.route_fns.get(&page.id).into_iter().flatten() {
            if let FactKind::Function { calls, .. } = &f.kind {
                for c in calls {
                    if let Some(comp) = self.components_for(file, c).into_iter().next() {
                        return Some(comp);
                    }
                }
            }
        }
        // `export default function () {}` has no name: the file's only component.
        let in_file = self.components_in(file);
        (in_file.len() == 1).then(|| in_file[0])
    }

    /// Routes with full paths: a router mounted from another file
    /// (`app.use("/api", require("./routes"))`) gets the mount's prefix.
    fn api_routes(&self) -> Vec<ApiRoute<'a>> {
        // file → prefixes it is mounted under (from mounts in other files).
        let mut mounted: BTreeMap<&'a str, Vec<(&'a str, String)>> = BTreeMap::new();
        for f in self.facts.facts.iter() {
            if let FactKind::Mount {
                prefix,
                module: Some(m),
                ..
            } = &f.kind
                && let Some(target) = self.resolve_module(&f.span.file, m)
                && target != f.span.file
            {
                mounted
                    .entry(target)
                    .or_default()
                    .push((f.span.file.as_str(), prefix.clone()));
            }
        }
        let mut out = Vec::new();
        for f in self.facts.facts.iter() {
            let FactKind::Route {
                method,
                path,
                pattern,
                ..
            } = &f.kind
            else {
                continue;
            };
            if method == "PAGE" {
                continue;
            }
            let prefixes = prefixes_of(&mounted, &f.span.file, 0, &mut BTreeSet::new());
            if prefixes.is_empty() {
                out.push(ApiRoute {
                    fact: f,
                    method: method.clone(),
                    path: path.clone(),
                    pattern: pattern.clone(),
                    unit: fact_unit(f).map(str::to_string),
                });
                continue;
            }
            for p in prefixes {
                let full = join_paths(&p, path);
                out.push(ApiRoute {
                    fact: f,
                    method: method.clone(),
                    pattern: normalize_path(&full),
                    path: full,
                    unit: fact_unit(f).map(str::to_string),
                });
            }
        }
        out
    }

    /// The backend route an HTTP call reaches. Same method (or `ANY`), the
    /// same normalized path, or a unique suffix of one. A route in the
    /// caller's unit wins, then one in a unit the caller is linked to.
    pub fn match_call(&self, call: &Fact) -> Option<(&ApiRoute<'a>, MatchKind)> {
        let FactKind::OutboundCall {
            protocol,
            target,
            method,
            ..
        } = &call.kind
        else {
            return None;
        };
        if protocol != "http" {
            return None;
        }
        let path = call_path(target, self.profile)?;
        let pattern = normalize_path(&path);
        let method = method.as_deref().unwrap_or("GET");
        let same_method = |r: &&ApiRoute<'_>| r.method == method || r.method == "ANY";
        let exact: Vec<&ApiRoute<'a>> = self
            .routes
            .iter()
            .filter(same_method)
            .filter(|r| r.pattern == pattern)
            .collect();
        if let Some(r) = self.pick(call, exact) {
            return Some((r, MatchKind::Exact));
        }
        let segs: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
        if !segs.iter().any(|s| *s != "{}") {
            return None;
        }
        let suffix: Vec<&ApiRoute<'a>> = self
            .routes
            .iter()
            .filter(same_method)
            .filter(|r| {
                let rs: Vec<&str> = r.pattern.split('/').filter(|s| !s.is_empty()).collect();
                rs.len() > segs.len() && rs[rs.len() - segs.len()..] == segs[..]
            })
            .collect();
        self.pick(call, suffix).map(|r| (r, MatchKind::Suffix))
    }

    fn pick<'r>(&self, call: &Fact, cands: Vec<&'r ApiRoute<'a>>) -> Option<&'r ApiRoute<'a>> {
        if cands.len() <= 1 {
            return cands.into_iter().next();
        }
        let unit = fact_unit(call);
        let same: Vec<&'r ApiRoute<'a>> = cands
            .iter()
            .copied()
            .filter(|r| r.unit.as_deref() == unit)
            .collect();
        if same.len() == 1 {
            return Some(same[0]);
        }
        let linked: Vec<&'r ApiRoute<'a>> = cands
            .iter()
            .copied()
            .filter(|r| {
                self.profile.links.iter().any(|l| {
                    Some(l.from.as_str()) == unit && Some(l.to.as_str()) == r.unit.as_deref()
                })
            })
            .collect();
        if linked.len() == 1 {
            return Some(linked[0]);
        }
        // The same route reached through two mounts is one route.
        let first = cands[0];
        cands
            .iter()
            .all(|r| r.fact.id == first.fact.id && r.pattern == first.pattern)
            .then_some(first)
    }
}

fn prefixes_of<'a>(
    mounted: &BTreeMap<&'a str, Vec<(&'a str, String)>>,
    file: &'a str,
    depth: u32,
    seen: &mut BTreeSet<&'a str>,
) -> Vec<String> {
    let Some(list) = mounted.get(file) else {
        return vec![];
    };
    if depth >= MAX_MOUNT_DEPTH || !seen.insert(file) {
        return vec![];
    }
    let mut out = Vec::new();
    for (parent_file, prefix) in list {
        let above = prefixes_of(mounted, parent_file, depth + 1, seen);
        if above.is_empty() {
            out.push(prefix.clone());
        } else {
            out.extend(above.iter().map(|a| join_paths(a, prefix)));
        }
    }
    seen.remove(file);
    out.sort();
    out.dedup();
    out
}

/// The path part of an HTTP call target, when it can reach a route in this
/// repo: a relative path, a base-URL placeholder (`${API}/orders`), or a URL
/// on a local host or another unit. URLs on third-party hosts are external.
pub fn call_path(target: &str, profile: &StackProfile) -> Option<String> {
    let t = target.trim();
    if let Some(rest) = t.strip_prefix("{}") {
        return rest.starts_with('/').then(|| rest.to_string());
    }
    if t.starts_with('/') {
        return Some(t.to_string());
    }
    let host = url_host(t)?;
    let internal = matches!(host.as_str(), "localhost" | "127.0.0.1" | "0.0.0.0")
        || profile
            .units
            .iter()
            .any(|u| u.id == host || u.name.eq_ignore_ascii_case(&host));
    if !internal {
        return None;
    }
    let after = t.split_once("://")?.1;
    let path = after.find('/').map(|i| &after[i..]).unwrap_or("/");
    Some(path.to_string())
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// Join a relative specifier onto a directory, resolving `.` and `..`.
fn join_rel(dir: &str, spec: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in spec.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

const JS_EXTS: &[&str] = &["ts", "tsx", "js", "jsx", "mjs", "cjs"];

fn js_candidates(base: &str) -> Vec<String> {
    let mut out = vec![base.to_string()];
    for ext in JS_EXTS {
        out.push(format!("{base}.{ext}"));
    }
    for ext in JS_EXTS {
        out.push(format!("{base}/index.{ext}"));
    }
    out
}

/// `app.routers.notes` → `app/routers/notes.py`, `.../notes/__init__.py`, then
/// without the last name (it may be a symbol: `app.routers` + `notes`).
/// Relative modules (`.billing.router`) are resolved from the file's package.
fn python_candidates(from: &str, spec: &str) -> Vec<String> {
    let dots = spec.chars().take_while(|c| *c == '.').count();
    let rest = &spec[dots..];
    let mut segs: Vec<&str> = rest.split('.').filter(|s| !s.is_empty()).collect();
    let base = if dots > 0 {
        let mut dir: Vec<&str> = parent(from).split('/').filter(|s| !s.is_empty()).collect();
        for _ in 1..dots {
            dir.pop();
        }
        dir.join("/")
    } else {
        String::new()
    };
    let mut out = Vec::new();
    for _ in 0..3 {
        if segs.is_empty() {
            break;
        }
        let p = segs.join("/");
        let p = if base.is_empty() {
            p
        } else {
            format!("{base}/{p}")
        };
        out.push(format!("{p}.py"));
        out.push(format!("{p}/__init__.py"));
        segs.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::Span;
    use crate::stack::{Unit, UnitKind};

    fn fact(file: &str, line: u32, unit: &str, kind: FactKind) -> Fact {
        Fact {
            id: FactId::derive(&[file, &line.to_string(), &format!("{kind:?}")]),
            span: Span::line(file, line),
            scope: Some(format!("unit:{unit}")),
            kind,
        }
    }

    fn route(file: &str, line: u32, unit: &str, method: &str, path: &str) -> Fact {
        fact(
            file,
            line,
            unit,
            FactKind::Route {
                method: method.into(),
                path: path.into(),
                pattern: normalize_path(path),
                handler: None,
                framework: "Express".into(),
            },
        )
    }

    fn call(file: &str, line: u32, unit: &str, method: &str, target: &str) -> Fact {
        fact(
            file,
            line,
            unit,
            FactKind::OutboundCall {
                protocol: "http".into(),
                target: target.into(),
                method: Some(method.into()),
                client: "fetch".into(),
            },
        )
    }

    fn profile() -> StackProfile {
        let unit = |id: &str| Unit {
            id: id.into(),
            name: id.into(),
            kind: UnitKind::Service,
            path: Some(id.into()),
            languages: vec![],
            frameworks: vec![],
            image: None,
            ports: vec![],
            compose_file: None,
            evidence: vec![],
        };
        StackProfile {
            units: vec![unit("api"), unit("web")],
            ..StackProfile::default()
        }
    }

    #[test]
    fn modules_resolve_to_files() {
        let facts = Facts::new(vec![
            route("api/src/routes/orders.ts", 3, "api", "GET", "/"),
            route("api/src/routes/index.js", 3, "api", "GET", "/"),
            route("api/app/routers/notes.py", 3, "api", "GET", "/"),
            route("api/app/billing.py", 3, "api", "GET", "/"),
            route("web/lib/api.ts", 3, "web", "GET", "/"),
        ]);
        let p = profile();
        let ix = Index::new(&p, &facts);
        let r = |from: &str, spec: &str| ix.resolve_module(from, spec);
        assert_eq!(
            r("api/src/index.ts", "./routes/orders"),
            Some("api/src/routes/orders.ts")
        );
        assert_eq!(
            r("api/src/index.ts", "./routes"),
            Some("api/src/routes/index.js")
        );
        assert_eq!(
            r("api/src/x/y.ts", "../routes/orders"),
            Some("api/src/routes/orders.ts")
        );
        assert_eq!(r("web/app/page.tsx", "@/lib/api"), Some("web/lib/api.ts"));
        assert_eq!(
            r("api/app/main.py", "app.routers.notes"),
            Some("api/app/routers/notes.py")
        );
        assert_eq!(
            r("api/app/main.py", ".billing.router"),
            Some("api/app/billing.py")
        );
        assert_eq!(r("api/app/main.py", "express"), None);
        assert_eq!(r("api/src/index.ts", "./nope"), None);
    }

    #[test]
    fn go_package_functions_resolve_once_in_the_directory() {
        let func = |file: &str, line: u32, name: &str| {
            fact(
                file,
                line,
                "api",
                FactKind::Function {
                    name: Some(name.into()),
                    route: None,
                    effects: vec![],
                    calls: vec![],
                },
            )
        };
        let facts = Facts::new(vec![
            func("api/handlers.go", 3, "getOrder"),
            func("api/orders.go", 3, "Create"),
            func("api/payments.go", 3, "Create"),
            func("api/sub/other.go", 3, "listAll"),
        ]);
        let p = profile();
        let ix = Index::new(&p, &facts);
        let pkg = |name: &str| Callee {
            name: name.into(),
            module: Some(".".into()),
        };
        let found = |name: &str| ix.functions_for("api/main.go", &pkg(name)).len();
        assert_eq!(found("getOrder"), 1);
        // Two receivers' `Create`: neither is linked.
        assert_eq!(found("Create"), 0);
        // Another directory is another package.
        assert_eq!(found("listAll"), 0);
    }

    #[test]
    fn calls_match_routes_through_mounts() {
        let mount = fact(
            "api/src/index.ts",
            5,
            "api",
            FactKind::Mount {
                prefix: "/api/orders".into(),
                target: "orders".into(),
                framework: "Express".into(),
                module: Some("./routes/orders".into()),
            },
        );
        let facts = Facts::new(vec![
            mount,
            route("api/src/routes/orders.ts", 3, "api", "GET", "/"),
            route("api/src/routes/orders.ts", 4, "api", "POST", "/:id/cancel"),
            route("api/src/index.ts", 9, "api", "GET", "/health"),
            call("web/lib/api.ts", 2, "web", "GET", "{}/api/orders"),
            call("web/lib/api.ts", 3, "web", "POST", "/orders/${id}/cancel"),
            call("web/lib/api.ts", 4, "web", "GET", "/api/orders/${id}"),
            call(
                "web/lib/api.ts",
                5,
                "web",
                "GET",
                "https://api.stripe.com/v1/x",
            ),
            call("web/lib/api.ts", 6, "web", "GET", "http://api:8080/health"),
        ]);
        let p = profile();
        let ix = Index::new(&p, &facts);
        let paths: Vec<String> = ix
            .routes
            .iter()
            .map(|r| format!("{} {}", r.method, r.path))
            .collect();
        assert_eq!(
            paths,
            vec![
                "GET /health",
                "GET /api/orders",
                "POST /api/orders/:id/cancel"
            ]
        );
        let m = |line: u32| {
            let c = facts
                .facts
                .iter()
                .find(|f| f.span.file == "web/lib/api.ts" && f.span.line_start == line)
                .unwrap();
            ix.match_call(c).map(|(r, k)| format!("{} {:?}", r.path, k))
        };
        assert_eq!(m(2).as_deref(), Some("/api/orders Exact"));
        assert_eq!(m(3).as_deref(), Some("/api/orders/:id/cancel Suffix"));
        // `/api/orders/{}` is not `/api/orders`.
        assert_eq!(m(4), None);
        assert_eq!(m(5), None);
        assert_eq!(m(6).as_deref(), Some("/health Exact"));
    }
}
