//! The facts-only workflow diagram of one flow: drawn with `--no-llm`, given
//! to the model as its draft, and used when the model's output is rejected.
//!
//! Start → entry screen → actions → API routes → stores, queues and external
//! services; navigation leads to the flow's next screens, and the steps that
//! lead nowhere else lead to End.

use std::collections::{BTreeMap, BTreeSet};

use crate::facts::{Fact, FactId, FactKind, MessageDirection};
use crate::fallback::unit_node_id;
use crate::ir::{Diagram, DiagramKind, Edge, EdgeKind, Node, NodeKind, cap_label};
use crate::util::{IdAllocator, slug};
use crate::validate::MAX_NODES_DEPTH1;

use super::resolve::{ApiRoute, MatchKind, call_path};
use super::{App, Flow, FlowKind, FlowScreen, Screen, assign_lanes, flow_name};

/// Actions drawn per screen (in source order).
pub const MAX_ACTIONS_PER_SCREEN: usize = 5;
/// Effects drawn per step.
const MAX_EFFECTS_PER_STEP: usize = 6;
/// Backend hops followed from a frontend call (route → route).
const MAX_BACKEND_DEPTH: u32 = 2;

/// A drawn flow, and the same steps as text for the model.
#[derive(Debug, Clone)]
pub struct Drawn {
    pub diagram: Diagram,
    /// One line per step, with fact ids: the model's view of the flow.
    pub steps: String,
}

/// Draw `flow`. `system` is the facts-only system diagram: stores, queues
/// and external services keep its ids and names (and stay out when the user
/// chose to ignore them).
pub fn diagram(app: &App<'_>, flow: &Flow, system: &Diagram, repo_name: &str) -> Drawn {
    let mut b = Builder {
        app,
        system,
        nodes: Vec::new(),
        edges: Vec::new(),
        ids: IdAllocator::default(),
        keys: BTreeMap::new(),
        notes: Vec::new(),
        lines: Vec::new(),
        expanded: BTreeSet::new(),
        dropped: 0,
    };
    b.ids.reserve("end");
    let start = b.add("start", || Node {
        id: "start".into(),
        label: "Start".into(),
        kind: NodeKind::Start,
        tech: None,
        group: None,
        description: None,
        evidence: vec![],
    });
    let mut terminals: Vec<(String, FactId)> = Vec::new();
    match &flow.kind {
        FlowKind::Screens(order) => b.screens(start.as_deref(), order, &mut terminals),
        FlowKind::Api(routes) => {
            for ri in routes {
                let route = &app.index.routes[*ri];
                let Some(r) = b.route_node(route) else {
                    continue;
                };
                if let Some(s) = &start {
                    b.edge(
                        s,
                        &r,
                        EdgeKind::Sync,
                        None,
                        std::slice::from_ref(&route.fact.id),
                    );
                }
                b.line(
                    0,
                    format!("[{}] route {} {}", route.fact.id, route.method, route.path),
                );
                b.route_effects(&r, route, 1);
                terminals.push((r, route.fact.id.clone()));
            }
        }
    }
    // End is always drawn: the cap keeps a slot for it.
    b.nodes.push(Node {
        id: "end".into(),
        label: "End".into(),
        kind: NodeKind::End,
        tech: None,
        group: None,
        description: None,
        evidence: vec![],
    });
    for (from, ev) in &terminals {
        b.edge(
            from,
            "end",
            EdgeKind::Navigation,
            None,
            std::slice::from_ref(ev),
        );
    }
    if terminals.is_empty()
        && let Some(last) = b.nodes.iter().rev().find(|n| n.kind != NodeKind::End)
    {
        let (id, ev) = (last.id.clone(), last.evidence.first().cloned());
        b.edge(
            &id,
            "end",
            EdgeKind::Navigation,
            None,
            &ev.into_iter().collect::<Vec<_>>(),
        );
    }
    if b.dropped > 0 {
        b.notes.push(format!(
            "{} more steps were left out to stay under {MAX_NODES_DEPTH1} boxes; use --focus to narrow the flow.",
            b.dropped
        ));
    }
    let edges = b
        .edges
        .into_iter()
        .map(|e| Edge {
            id: e.id,
            from: e.from,
            to: e.to,
            label: (!e.labels.is_empty())
                .then(|| cap_label(&e.labels.iter().cloned().collect::<Vec<_>>().join(", "))),
            kind: e.kind,
            evidence: e.evidence,
        })
        .collect();
    let mut d = Diagram {
        kind: DiagramKind::Workflow,
        title: cap_label(&format!("{repo_name} — {} flow", flow.name())),
        groups: vec![],
        nodes: b.nodes,
        edges,
        notes: b.notes,
        questions: vec![],
    };
    assign_lanes(&mut d);
    Drawn {
        diagram: d,
        steps: b.lines.join("\n"),
    }
}

struct EdgeAcc {
    id: String,
    from: String,
    to: String,
    kind: EdgeKind,
    labels: BTreeSet<String>,
    evidence: Vec<FactId>,
}

struct Builder<'x, 'a> {
    app: &'x App<'a>,
    system: &'x Diagram,
    nodes: Vec<Node>,
    edges: Vec<EdgeAcc>,
    ids: IdAllocator,
    keys: BTreeMap<String, String>,
    notes: Vec<String>,
    lines: Vec<String>,
    /// Route nodes whose effects are drawn already.
    expanded: BTreeSet<String>,
    /// Steps left out at the node cap.
    dropped: usize,
}

impl Builder<'_, '_> {
    /// The node for `key`, created by `make` the first time. None once the
    /// diagram is full (one slot stays free for End).
    fn add(&mut self, key: &str, make: impl FnOnce() -> Node) -> Option<String> {
        if let Some(id) = self.keys.get(key) {
            return Some(id.clone());
        }
        if self.nodes.len() + 1 >= MAX_NODES_DEPTH1 {
            self.dropped += 1;
            return None;
        }
        let mut n = make();
        n.id = self.ids.alloc(&n.id);
        self.keys.insert(key.to_string(), n.id.clone());
        self.nodes.push(n);
        self.keys.get(key).cloned()
    }

    fn edge(&mut self, from: &str, to: &str, kind: EdgeKind, label: Option<String>, ev: &[FactId]) {
        if from == to {
            return;
        }
        let same = |e: &EdgeAcc| {
            e.from == from
                && e.to == to
                && std::mem::discriminant(&e.kind) == std::mem::discriminant(&kind)
        };
        let i = match self.edges.iter().position(same) {
            Some(i) => i,
            None => {
                let id = self.ids.alloc(&format!("e-{from}-{to}"));
                self.edges.push(EdgeAcc {
                    id,
                    from: from.to_string(),
                    to: to.to_string(),
                    kind,
                    labels: BTreeSet::new(),
                    evidence: vec![],
                });
                self.edges.len() - 1
            }
        };
        let e = &mut self.edges[i];
        if let Some(l) = label {
            e.labels.insert(l);
        }
        for f in ev {
            if !e.evidence.contains(f) {
                e.evidence.push(f.clone());
            }
        }
    }

    fn line(&mut self, depth: usize, text: String) {
        self.lines.push(format!("{}- {text}", "  ".repeat(depth)));
    }

    fn screens(
        &mut self,
        start: Option<&str>,
        order: &[FlowScreen],
        terminals: &mut Vec<(String, FactId)>,
    ) {
        let app = self.app;
        let mut node_of: BTreeMap<usize, String> = BTreeMap::new();
        for step in order {
            if let Some(id) = self.screen_node(step.screen) {
                node_of.insert(step.screen, id);
            }
        }
        if let (Some(s), Some(entry)) = (start, order.first())
            && let Some(first) = node_of.get(&entry.screen).cloned()
        {
            let page = app.screens[entry.screen].page.id.clone();
            self.edge(s, &first, EdgeKind::Navigation, None, &[page]);
        }
        for step in order {
            let i = &step.screen;
            let Some(scr) = node_of.get(i).cloned() else {
                continue;
            };
            let s = &app.screens[*i];
            if !step.expand {
                self.line(
                    0,
                    format!(
                        "[{}] screen {} (where the flow ends; {})",
                        s.page.id, s.path, s.page.span
                    ),
                );
                terminals.push((scr, s.page.id.clone()));
                continue;
            }
            self.line(
                0,
                format!(
                    "[{}] screen {}{} ({})",
                    s.page.id,
                    s.path,
                    component_name(s)
                        .map(|c| format!(" renders {c}"))
                        .unwrap_or_default(),
                    s.page.span
                ),
            );
            let mut leads_on = false;
            for e in s.load.iter().take(MAX_EFFECTS_PER_STEP) {
                if let Some(t) = app.navigation_target(e) {
                    if let Some(to) = node_of.get(&t).cloned() {
                        self.line(1, format!("[{e}] links to {}", app.screens[t].path));
                        self.edge(
                            &scr,
                            &to,
                            EdgeKind::Navigation,
                            None,
                            std::slice::from_ref(e),
                        );
                        leads_on = true;
                    }
                    continue;
                }
                self.effect(&scr, e, 1, "on load");
            }
            for a in s.actions.iter().take(MAX_ACTIONS_PER_SCREEN) {
                let Some(act) = self.action_node(a) else {
                    continue;
                };
                self.line(
                    1,
                    format!("[{}] action {} ({})", a.id, action_label(a), a.span),
                );
                self.edge(
                    &scr,
                    &act,
                    EdgeKind::Navigation,
                    None,
                    std::slice::from_ref(&a.id),
                );
                let mut navigates = false;
                for e in app.action_effects(a).iter().take(MAX_EFFECTS_PER_STEP) {
                    if let Some(t) = app.navigation_target(e) {
                        if let Some(to) = node_of.get(&t).cloned() {
                            self.line(2, format!("[{e}] goes to {}", app.screens[t].path));
                            self.edge(
                                &act,
                                &to,
                                EdgeKind::Navigation,
                                None,
                                std::slice::from_ref(e),
                            );
                            navigates = true;
                        }
                        continue;
                    }
                    self.effect(&act, e, 2, "");
                }
                if !navigates {
                    terminals.push((act, a.id.clone()));
                }
                leads_on = true;
            }
            if !leads_on {
                terminals.push((scr, s.page.id.clone()));
            }
        }
    }

    /// Draw what one fact does, from node `from`.
    fn effect(&mut self, from: &str, id: &FactId, depth: usize, why: &str) {
        let app = self.app;
        let Some(f) = app.index.get(id) else {
            return;
        };
        match &f.kind {
            FactKind::OutboundCall {
                protocol,
                target,
                method,
                ..
            } => {
                let m = method.as_deref().unwrap_or("");
                let suffix = if why.is_empty() {
                    String::new()
                } else {
                    format!(" ({why})")
                };
                if let Some((route, how)) = app.index.match_call(f) {
                    self.line(
                        depth,
                        format!(
                            "[{}] calls {m} {target}{suffix} → [{}] route {} {} ({})",
                            f.id, route.fact.id, route.method, route.path, route.fact.span
                        ),
                    );
                    let Some(r) = self.route_node(route) else {
                        return;
                    };
                    self.edge(
                        from,
                        &r,
                        EdgeKind::Sync,
                        None,
                        &[f.id.clone(), route.fact.id.clone()],
                    );
                    if how == MatchKind::Suffix {
                        self.notes.push(format!(
                            "{m} {target} ({}) was matched to {} {} by the end of its path (the client adds a base path).",
                            f.span, route.method, route.path
                        ));
                    }
                    self.route_effects(&r, route, 1);
                    return;
                }
                let what = [protocol.as_str(), m, target.as_str()]
                    .iter()
                    .filter(|p| !p.is_empty())
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" ");
                self.line(depth, format!("[{}] calls {what}{suffix}", f.id));
                if let Some(n) = self.system_target(f) {
                    self.edge(from, &n, EdgeKind::Sync, None, std::slice::from_ref(&f.id));
                    return;
                }
                if protocol == "http" && call_path(target, app.index.profile).is_some() {
                    let label = cap_label(&format!("{m} {target}").replace("{}", ":param"));
                    let key = format!("call:{m}:{target}");
                    let made = self.add(&key, || Node {
                        id: format!("api-{}", slug(&label)),
                        label: label.clone(),
                        kind: NodeKind::Service,
                        tech: None,
                        group: None,
                        description: Some("No route in this repo matches this call.".into()),
                        evidence: vec![f.id.clone()],
                    });
                    if let Some(n) = made {
                        self.edge(from, &n, EdgeKind::Sync, None, std::slice::from_ref(&f.id));
                        let note = format!(
                            "{m} {target} ({}) matches no backend route in this repo.",
                            f.span
                        );
                        if !self.notes.contains(&note) {
                            self.notes.push(note);
                        }
                    }
                    return;
                }
                let name =
                    crate::enrich::call_host(protocol, target).unwrap_or_else(|| target.clone());
                if let Some(n) = self.add(&format!("ext:{name}"), || Node {
                    id: format!("ext-{}", slug(&name)),
                    label: cap_label(&name),
                    kind: NodeKind::ExternalApi,
                    tech: None,
                    group: None,
                    description: None,
                    evidence: vec![f.id.clone()],
                }) {
                    self.edge(from, &n, EdgeKind::Sync, None, std::slice::from_ref(&f.id));
                }
            }
            FactKind::DataAccess { store, op, entity } => {
                self.line(
                    depth,
                    format!(
                        "[{}] {op} {store}{}",
                        f.id,
                        entity
                            .as_deref()
                            .map(|e| format!(" {e}"))
                            .unwrap_or_default()
                    ),
                );
                let label = entity.as_deref().map(|e| format!("{op} {e}"));
                let n = self.system_target(f).or_else(|| {
                    if app.targets.contains_key(&f.id) {
                        return None; // ignored on purpose
                    }
                    self.add(&format!("store:{store}"), || Node {
                        id: format!("db-{}", slug(store)),
                        label: cap_label(store),
                        kind: if store == "Redis" {
                            NodeKind::Cache
                        } else {
                            NodeKind::Database
                        },
                        tech: None,
                        group: None,
                        description: None,
                        evidence: vec![f.id.clone()],
                    })
                });
                if let Some(n) = n {
                    self.edge(from, &n, EdgeKind::Data, label, std::slice::from_ref(&f.id));
                }
            }
            FactKind::Message {
                system,
                topic,
                direction: MessageDirection::Produce,
            } => {
                self.line(depth, format!("[{}] publishes {topic} ({system})", f.id));
                let n = self.system_target(f).or_else(|| {
                    if app.targets.contains_key(&f.id) {
                        return None;
                    }
                    self.add(&format!("queue:{system}"), || Node {
                        id: format!("queue-{}", slug(system)),
                        label: cap_label(system),
                        kind: NodeKind::Queue,
                        tech: None,
                        group: None,
                        description: None,
                        evidence: vec![f.id.clone()],
                    })
                });
                if let Some(n) = n {
                    self.edge(
                        from,
                        &n,
                        EdgeKind::Async,
                        Some(format!("publishes {topic}")),
                        std::slice::from_ref(&f.id),
                    );
                }
            }
            _ => {}
        }
    }

    /// The system diagram's node for what a fact was linked to (a store,
    /// queue, external API or another unit).
    fn system_target(&mut self, f: &Fact) -> Option<String> {
        let target = self.app.targets.get(&f.id)?;
        let profile = self.app.index.profile;
        let wanted: Vec<String> = match profile.unit(target) {
            Some(u) => vec![unit_node_id(u)],
            None => ["db", "cache", "queue", "ext", "svc"]
                .iter()
                .map(|p| format!("{p}-{target}"))
                .collect(),
        };
        let sys = self
            .system
            .nodes
            .iter()
            .find(|n| wanted.contains(&n.id))?
            .clone();
        self.add(&format!("sys:{}", sys.id), || Node {
            description: None,
            group: None,
            ..sys
        })
    }

    fn route_node(&mut self, route: &ApiRoute<'_>) -> Option<String> {
        let label = if route.method == "ANY" {
            route.path.clone()
        } else {
            format!("{} {}", route.method, route.path)
        };
        let label = cap_label(&label);
        let profile = self.app.index.profile;
        let tech = route
            .unit
            .as_deref()
            .and_then(|u| profile.unit(u))
            .and_then(|u| {
                let id = unit_node_id(u);
                self.system
                    .nodes
                    .iter()
                    .find(|n| n.id == id)
                    .map(|n| n.label.clone())
            });
        let handler = match &route.fact.kind {
            FactKind::Route {
                handler: Some(h), ..
            } => format!("{h} at "),
            _ => String::new(),
        };
        let key = format!("route:{}:{}", route.fact.id, route.pattern);
        self.add(&key, || Node {
            id: format!("api-{}", slug(&label)),
            label: label.clone(),
            kind: NodeKind::Service,
            tech,
            group: None,
            description: Some(format!("{handler}{}", route.fact.span)),
            evidence: vec![route.fact.id.clone()],
        })
    }

    fn route_effects(&mut self, node: &str, route: &ApiRoute<'_>, depth: u32) {
        if depth > MAX_BACKEND_DEPTH || !self.expanded.insert(node.to_string()) {
            return;
        }
        let effects = self.app.index.route_effects(&route.fact.id);
        for e in effects.iter().take(MAX_EFFECTS_PER_STEP) {
            self.effect(node, e, depth as usize + 2, "");
        }
    }

    fn screen_node(&mut self, i: usize) -> Option<String> {
        let s = &self.app.screens[i];
        let label = screen_label(s);
        let tech = (label != s.path).then(|| s.path.clone());
        let description = component_name(s)
            .map(|c| format!("{c} ({})", s.page.span))
            .unwrap_or_else(|| s.page.span.to_string());
        let id = format!("scr-{}", flow_name(&s.path));
        let page = s.page.id.clone();
        self.add(&format!("screen:{i}"), || Node {
            id,
            label,
            kind: NodeKind::Screen,
            tech,
            group: None,
            description: Some(description),
            evidence: vec![page],
        })
    }

    fn action_node(&mut self, a: &Fact) -> Option<String> {
        let label = action_label(a);
        let description = match &a.kind {
            FactKind::UiAction {
                event, component, ..
            } => format!(
                "on {event}{} ({})",
                component
                    .as_deref()
                    .map(|c| format!(" in {c}"))
                    .unwrap_or_default(),
                a.span
            ),
            _ => a.span.to_string(),
        };
        self.add(&format!("action:{}", a.id), || Node {
            id: format!("act-{}", slug(&label)),
            label,
            kind: NodeKind::Action,
            tech: None,
            group: None,
            description: Some(description),
            evidence: vec![a.id.clone()],
        })
    }
}

fn component_name<'s>(s: &'s Screen<'_>) -> Option<&'s str> {
    match s.component.map(|c| &c.kind) {
        Some(FactKind::Component { name, .. }) => Some(name.as_str()),
        _ => match &s.page.kind {
            FactKind::Route { handler, .. } => handler.as_deref(),
            _ => None,
        },
    }
}

const GENERIC: &[&str] = &[
    "",
    "Page",
    "Index",
    "Default",
    "Component",
    "App",
    "Root",
    "Layout",
    "Screen",
];

/// `CheckoutPage` → "Checkout"; a generic name falls back to the path.
pub fn screen_label(s: &Screen<'_>) -> String {
    if let Some(name) = component_name(s) {
        let base = ["Page", "Screen", "View", "Route", "Container"]
            .iter()
            .find_map(|suf| name.strip_suffix(suf).filter(|b| !b.is_empty()))
            .unwrap_or(name);
        if !GENERIC.contains(&base) {
            return cap_label(&humanize(base));
        }
    }
    if s.path == "/" {
        "Home".into()
    } else {
        cap_label(&s.path)
    }
}

/// A button's caption, else the handler's name (`handleSubmitOrder` → "Submit
/// order"), else the event.
pub fn action_label(a: &Fact) -> String {
    let FactKind::UiAction {
        event,
        label,
        handler,
        ..
    } = &a.kind
    else {
        return "Action".into();
    };
    if let Some(l) = label.as_deref().filter(|l| !l.trim().is_empty()) {
        return cap_label(l.trim());
    }
    if let Some(h) = handler
        .as_deref()
        .filter(|h| h.chars().all(|c| c.is_alphanumeric() || c == '_'))
    {
        let base = h
            .strip_prefix("handle")
            .or_else(|| {
                h.strip_prefix("on")
                    .filter(|r| r.starts_with(|c: char| c.is_ascii_uppercase()))
            })
            .filter(|r| !r.is_empty())
            .unwrap_or(h);
        let words = humanize(base);
        if !words.is_empty() {
            return cap_label(&words);
        }
    }
    cap_label(&humanize(event))
}

/// `submitOrder` / `SubmitOrder` / `submit_order` → "Submit order".
pub fn humanize(s: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        if *c == '_' || *c == '-' || c.is_whitespace() {
            if !cur.is_empty() {
                words.push(std::mem::take(&mut cur));
            }
            continue;
        }
        let boundary = c.is_ascii_uppercase()
            && !cur.is_empty()
            && (chars[i - 1].is_ascii_lowercase()
                || chars.get(i + 1).is_some_and(|n| n.is_ascii_lowercase()));
        if boundary {
            words.push(std::mem::take(&mut cur));
        }
        cur.push(*c);
    }
    if !cur.is_empty() {
        words.push(cur);
    }
    let mut out: Vec<String> = words
        .iter()
        .map(|w| {
            if w.len() > 1 && w.chars().all(|c| c.is_ascii_uppercase()) {
                w.clone()
            } else {
                w.to_lowercase()
            }
        })
        .collect();
    if let Some(first) = out.first_mut() {
        let mut cs = first.chars();
        if let Some(f) = cs.next() {
            *first = f.to_uppercase().chain(cs).collect();
        }
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn humanized_names() {
        assert_eq!(humanize("SubmitOrder"), "Submit order");
        assert_eq!(humanize("submit_order"), "Submit order");
        assert_eq!(humanize("OrderAPIView"), "Order API view");
        assert_eq!(humanize("click"), "Click");
    }
}
