//! Workflow diagrams: user journeys through screens, actions, API calls and
//! the stores and services behind them.
//!
//! [`App`] collects the screens (page routes) with what each renders, loads
//! and lets the user do; [`App::candidates`] lists the flows worth drawing;
//! [`draw::diagram`] draws one of them without a model.

pub mod draw;
pub mod resolve;

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::enrich::{Targets, fact_unit};
use crate::facts::{Fact, FactId, FactKind, Facts};
use crate::ir::{Diagram, Group, GroupKind, NodeKind};
use crate::routes::normalize_path;
use crate::stack::StackProfile;
use crate::util::slug;

pub use resolve::{ApiRoute, Index, MatchKind};

/// Screens a flow follows from its entry (by navigation).
pub const MAX_FLOW_SCREENS: usize = 6;
/// Navigation hops from the entry screen.
const MAX_FLOW_DEPTH: usize = 2;
/// Candidates offered when asking which flow to draw.
pub const MAX_FLOW_OPTIONS: usize = 8;

/// Swimlanes, in drawing order: (group id, label).
pub const LANES: [(&str, &str); 4] = [
    ("lane-user", "User"),
    ("lane-frontend", "Frontend"),
    ("lane-backend", "Backend"),
    ("lane-external", "External"),
];

/// The lane a node kind belongs to. Users start, act and finish; screens and
/// the decisions the UI makes on a result are the frontend; services, jobs and
/// stores the backend; third-party APIs are external.
pub fn lane_of(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Start | NodeKind::End | NodeKind::Actor | NodeKind::Action => LANES[0].0,
        NodeKind::Screen | NodeKind::Frontend | NodeKind::Decision => LANES[1].0,
        NodeKind::Service
        | NodeKind::Job
        | NodeKind::Queue
        | NodeKind::Database
        | NodeKind::Cache => LANES[2].0,
        NodeKind::ExternalApi => LANES[3].0,
    }
}

/// Put every node in its kind's lane, and keep exactly the lanes in use, in
/// order. Applied to model output too, so lanes never depend on the model.
pub fn assign_lanes(d: &mut Diagram) {
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for n in &mut d.nodes {
        let lane = lane_of(n.kind);
        used.insert(lane);
        n.group = Some(lane.to_string());
    }
    d.groups = LANES
        .iter()
        .filter(|(id, _)| used.contains(id))
        .map(|(id, label)| Group {
            id: (*id).to_string(),
            label: (*label).to_string(),
            kind: GroupKind::Lane,
        })
        .collect();
}

/// A page and what happens on it.
#[derive(Debug, Clone)]
pub struct Screen<'a> {
    pub page: &'a Fact,
    pub path: String,
    pub pattern: String,
    pub unit: Option<String>,
    /// The component the page renders (its root).
    pub component: Option<&'a Fact>,
    /// Components reachable from the root by rendering.
    pub components: Vec<&'a Fact>,
    /// User actions in those components, in source order.
    pub actions: Vec<&'a Fact>,
    /// What runs when the screen renders: calls, data access, navigation links.
    pub load: Vec<FactId>,
}

impl Screen<'_> {
    pub fn has_content(&self) -> bool {
        !self.actions.is_empty() || !self.load.is_empty()
    }
}

/// A candidate flow, as listed to the user and in `--json` output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FlowSummary {
    pub name: String,
    /// Entry screen path, or the API resource.
    pub entry: String,
    pub screens: usize,
    pub actions: usize,
    /// API calls (and other backend effects) on the way.
    pub calls: usize,
}

impl FlowSummary {
    /// One line for a question option: `checkout (2 screens, 3 actions, 4 calls)`.
    pub fn option(&self) -> String {
        let mut parts = Vec::new();
        if self.screens > 0 {
            parts.push(plural(self.screens, "screen"));
        }
        if self.actions > 0 {
            parts.push(plural(self.actions, "action"));
        }
        if self.calls > 0 {
            parts.push(plural(self.calls, "call"));
        }
        if parts.is_empty() {
            self.name.clone()
        } else {
            format!("{} ({})", self.name, parts.join(", "))
        }
    }
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 {
        format!("1 {word}")
    } else {
        format!("{n} {word}s")
    }
}

/// One screen of a flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowScreen {
    /// Index into [`App::screens`].
    pub screen: usize,
    /// Its actions and loads are drawn. A screen that is only where the flow
    /// arrives (the home page after "Cancel") is drawn as the last step.
    pub expand: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlowKind {
    /// Screens, entry first, in the order navigation reaches them.
    Screens(Vec<FlowScreen>),
    /// Indexes into [`Index::routes`]: one API resource of a backend.
    Api(Vec<usize>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    pub summary: FlowSummary,
    pub kind: FlowKind,
    /// Units the flow touches, for `--focus`.
    units: BTreeSet<String>,
    files: BTreeSet<String>,
}

impl Flow {
    pub fn name(&self) -> &str {
        &self.summary.name
    }

    /// `--focus`: a unit, a path prefix, or part of the flow's name or entry.
    pub fn matches_focus(&self, focus: &str) -> bool {
        let f = focus.trim().trim_end_matches('/');
        let s = slug(f);
        self.units.iter().any(|u| u == f || slug(u) == s)
            || self.files.iter().any(|p| p.starts_with(&format!("{f}/")))
            || self.summary.name.contains(&s)
            || self.summary.entry.contains(f)
    }
}

/// Everything the workflow stage knows about one repo.
pub struct App<'a> {
    pub index: Index<'a>,
    pub screens: Vec<Screen<'a>>,
    pub targets: &'a Targets,
    /// Components rendered by more than one screen (navbars, layouts): their
    /// links do not extend flows.
    shared: BTreeSet<&'a FactId>,
}

impl<'a> App<'a> {
    pub fn new(profile: &'a StackProfile, facts: &'a Facts, targets: &'a Targets) -> App<'a> {
        let index = Index::new(profile, facts);
        let mut actions: BTreeMap<(&str, &str), Vec<&'a Fact>> = BTreeMap::new();
        for f in &facts.facts {
            if let FactKind::UiAction {
                component: Some(c), ..
            } = &f.kind
            {
                actions
                    .entry((f.span.file.as_str(), c.as_str()))
                    .or_default()
                    .push(f);
            }
        }
        let mut screens: Vec<Screen<'a>> = Vec::new();
        for f in &facts.facts {
            let FactKind::Route {
                method,
                path,
                pattern,
                ..
            } = &f.kind
            else {
                continue;
            };
            if method != "PAGE" {
                continue;
            }
            let component = index.page_component(f);
            let components = reachable(&index, component);
            let mut screen_actions: Vec<&'a Fact> = Vec::new();
            let mut load: Vec<FactId> = Vec::new();
            for c in &components {
                if let FactKind::Component {
                    name,
                    effects,
                    calls,
                    ..
                } = &c.kind
                {
                    screen_actions.extend(
                        actions
                            .get(&(c.span.file.as_str(), name.as_str()))
                            .into_iter()
                            .flatten(),
                    );
                    for e in index.expand(&c.span.file, effects, calls) {
                        if !load.contains(&e) {
                            load.push(e);
                        }
                    }
                }
            }
            screen_actions.sort_by(|a, b| (&a.span, &a.id).cmp(&(&b.span, &b.id)));
            screen_actions.dedup_by(|a, b| a.id == b.id);
            screens.push(Screen {
                page: f,
                path: path.clone(),
                pattern: pattern.clone(),
                unit: fact_unit(f).map(str::to_string),
                component,
                components,
                actions: screen_actions,
                load,
            });
        }
        let mut reach: BTreeMap<&'a FactId, usize> = BTreeMap::new();
        for s in &screens {
            for c in &s.components {
                *reach.entry(&c.id).or_default() += 1;
            }
        }
        let shared = reach
            .into_iter()
            .filter(|(_, n)| *n > 1)
            .map(|(id, _)| id)
            .collect();
        App {
            index,
            screens,
            targets,
            shared,
        }
    }

    /// The screen a navigation target leads to.
    pub fn screen_at(&self, target: &str) -> Option<usize> {
        let p = normalize_path(target);
        self.screens.iter().position(|s| s.pattern == p)
    }

    /// Effects of an action, with called functions followed.
    pub fn action_effects(&self, action: &Fact) -> Vec<FactId> {
        match &action.kind {
            FactKind::UiAction { effects, calls, .. } => {
                self.index.expand(&action.span.file, effects, calls)
            }
            _ => vec![],
        }
    }

    /// Screens a screen leads to: from its actions first, then links in
    /// components only it renders.
    pub fn next_screens(&self, i: usize) -> Vec<usize> {
        let s = &self.screens[i];
        let mut out: Vec<usize> = Vec::new();
        let mut push = |t: Option<usize>| {
            if let Some(t) = t
                && t != i
                && !out.contains(&t)
            {
                out.push(t);
            }
        };
        for a in &s.actions {
            for e in self.action_effects(a) {
                push(self.navigation_target(&e));
            }
        }
        let own: BTreeSet<&str> = s
            .components
            .iter()
            .filter(|c| !self.shared.contains(&c.id))
            .map(|c| c.span.file.as_str())
            .collect();
        for e in &s.load {
            let from_own = self
                .index
                .get(e)
                .is_some_and(|f| own.contains(f.span.file.as_str()));
            if from_own {
                push(self.navigation_target(e));
            }
        }
        out
    }

    pub fn navigation_target(&self, id: &FactId) -> Option<usize> {
        match &self.index.get(id)?.kind {
            FactKind::Navigation { target, .. } => self.screen_at(target),
            _ => None,
        }
    }

    /// Flows worth drawing, best first: one per screen that does something
    /// (following navigation), or for a backend without screens, one per API
    /// resource. `focus` keeps the flows it matches.
    pub fn candidates(&self, focus: Option<&str>) -> Vec<Flow> {
        let mut flows = self.screen_flows();
        if flows.is_empty() {
            flows = self.api_flows();
        }
        if let Some(f) = focus {
            flows.retain(|x| x.matches_focus(f));
        }
        flows.sort_by(|a, b| {
            score(&b.summary)
                .cmp(&score(&a.summary))
                .then_with(|| a.summary.name.cmp(&b.summary.name))
        });
        flows
    }

    fn screen_flows(&self) -> Vec<Flow> {
        let mut names: BTreeSet<String> = BTreeSet::new();
        let mut flows = Vec::new();
        let mut entries: Vec<usize> = (0..self.screens.len())
            .filter(|i| self.screens[*i].has_content())
            .collect();
        entries.sort_by(|a, b| self.screens[*a].path.cmp(&self.screens[*b].path));
        for entry in entries {
            let order = self.walk(entry);
            let mut actions = 0;
            let mut calls: BTreeSet<FactId> = BTreeSet::new();
            let mut units = BTreeSet::new();
            let mut files = BTreeSet::new();
            for step in order.iter().filter(|s| s.expand) {
                let s = &self.screens[step.screen];
                actions += s.actions.len().min(draw::MAX_ACTIONS_PER_SCREEN);
                units.extend(s.unit.clone());
                files.insert(s.page.span.file.clone());
                let effects = s
                    .load
                    .iter()
                    .cloned()
                    .chain(s.actions.iter().flat_map(|a| self.action_effects(a)));
                for e in effects {
                    if self
                        .index
                        .get(&e)
                        .is_some_and(|f| !matches!(f.kind, FactKind::Navigation { .. }))
                    {
                        calls.insert(e);
                    }
                }
            }
            let name = unique(&mut names, flow_name(&self.screens[entry].path));
            flows.push(Flow {
                summary: FlowSummary {
                    name,
                    entry: self.screens[entry].path.clone(),
                    screens: order.iter().filter(|s| s.expand).count(),
                    actions,
                    calls: calls.len(),
                },
                kind: FlowKind::Screens(order),
                units,
                files,
            });
        }
        flows
    }

    /// Breadth-first from `entry` along navigation, within the limits. The
    /// home page is a hub: reached from elsewhere, it ends the flow instead of
    /// leading to every other screen.
    fn walk(&self, entry: usize) -> Vec<FlowScreen> {
        let mut order = vec![FlowScreen {
            screen: entry,
            expand: true,
        }];
        let mut frontier = vec![entry];
        for _ in 0..MAX_FLOW_DEPTH {
            let mut next = Vec::new();
            for s in frontier {
                for t in self.next_screens(s) {
                    if order.len() < MAX_FLOW_SCREENS && !order.iter().any(|o| o.screen == t) {
                        let expand = self.screens[t].pattern != "/";
                        order.push(FlowScreen { screen: t, expand });
                        if expand {
                            next.push(t);
                        }
                    }
                }
            }
            frontier = next;
        }
        order
    }

    fn api_flows(&self) -> Vec<Flow> {
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, r) in self.index.routes.iter().enumerate() {
            groups.entry(resource(&r.path)).or_default().push(i);
        }
        let probes = [
            "health", "healthz", "ready", "readyz", "live", "livez", "metrics", "status", "ping",
        ];
        if groups.keys().any(|k| !probes.contains(&k.as_str())) {
            groups.retain(|k, _| !probes.contains(&k.as_str()));
        }
        let mut names = BTreeSet::new();
        groups
            .into_iter()
            .map(|(res, mut routes)| {
                let rs = &self.index.routes;
                routes.sort_by(|a, b| {
                    (&rs[*a].path, &rs[*a].method).cmp(&(&rs[*b].path, &rs[*b].method))
                });
                routes.dedup_by(|a, b| {
                    rs[*a].fact.id == rs[*b].fact.id && rs[*a].path == rs[*b].path
                });
                let effects: BTreeSet<FactId> = routes
                    .iter()
                    .flat_map(|i| self.index.route_effects(&rs[*i].fact.id))
                    .collect();
                let entry = rs[routes[0]].path.clone();
                Flow {
                    summary: FlowSummary {
                        name: unique(&mut names, slug(&res)),
                        entry,
                        screens: 0,
                        actions: 0,
                        calls: routes.len() + effects.len(),
                    },
                    units: routes.iter().filter_map(|i| rs[*i].unit.clone()).collect(),
                    files: routes
                        .iter()
                        .map(|i| rs[*i].fact.span.file.clone())
                        .collect(),
                    kind: FlowKind::Api(routes),
                }
            })
            .collect()
    }
}

/// Components a root renders, breadth-first, a few levels deep.
fn reachable<'a>(index: &Index<'a>, root: Option<&'a Fact>) -> Vec<&'a Fact> {
    let Some(root) = root else {
        return vec![];
    };
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() && out.len() < 24 {
        let c = out[i];
        i += 1;
        if let FactKind::Component { renders, .. } = &c.kind {
            for r in renders {
                for child in index.components_for(&c.span.file, r) {
                    if !out.iter().any(|x| x.id == child.id) {
                        out.push(child);
                    }
                }
            }
        }
    }
    out
}

fn score(s: &FlowSummary) -> usize {
    s.screens * 3 + s.actions * 2 + s.calls
}

fn unique(names: &mut BTreeSet<String>, base: String) -> String {
    let mut name = base.clone();
    let mut n = 2;
    while !names.insert(name.clone()) {
        name = format!("{base}-{n}");
        n += 1;
    }
    name
}

/// `/checkout` → `checkout`, `/orders/[id]` → `orders-id`, `/` → `home`.
pub fn flow_name(path: &str) -> String {
    let parts: Vec<String> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| {
            s.trim_start_matches(':')
                .trim_start_matches("${")
                .trim_matches(|c| matches!(c, '[' | ']' | '{' | '}' | '<' | '>' | '.' | '*'))
                .rsplit(':')
                .next()
                .unwrap_or("")
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        "home".into()
    } else {
        slug(&parts.join("-"))
    }
}

/// The API resource of a route: its first literal segment after `api` and
/// version prefixes (`/api/v1/orders/{id}` → `orders`).
fn resource(path: &str) -> String {
    path.split('/')
        .map(str::to_lowercase)
        .find(|s| {
            !s.is_empty()
                && !matches!(s.as_str(), "api" | "rest")
                && !(s.starts_with('v')
                    && s[1..].chars().all(|c| c.is_ascii_digit())
                    && s.len() > 1)
                && !s.starts_with([':', '{', '<', '[', '*', '$'])
        })
        .unwrap_or_else(|| "root".into())
}

/// Find a flow by `--flow` value: its name, or its entry path.
pub fn find_flow<'f>(flows: &'f [Flow], wanted: &str) -> Option<&'f Flow> {
    let w = wanted.trim();
    flows
        .iter()
        .find(|f| f.summary.name.eq_ignore_ascii_case(w))
        .or_else(|| flows.iter().find(|f| f.summary.name == slug(w)))
        .or_else(|| flows.iter().find(|f| f.summary.entry == w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(flow_name("/"), "home");
        assert_eq!(flow_name("/checkout"), "checkout");
        assert_eq!(flow_name("/orders/[id]"), "orders-id");
        assert_eq!(flow_name("/orders/:orderId/edit"), "orders-orderid-edit");
        assert_eq!(flow_name("/files/[...slug]"), "files-slug");
        assert_eq!(resource("/api/v1/orders/{id}"), "orders");
        assert_eq!(resource("/events"), "events");
        assert_eq!(resource("/"), "root");
        assert_eq!(resource("/:id"), "root");
    }

    #[test]
    fn lanes_follow_kinds() {
        use crate::ir::{DiagramKind, Node};
        let node = |id: &str, kind| Node {
            id: id.into(),
            label: id.into(),
            kind,
            tech: None,
            group: Some("whatever".into()),
            description: None,
            evidence: vec![],
        };
        let mut d = Diagram {
            kind: DiagramKind::Workflow,
            title: "t".into(),
            groups: vec![],
            nodes: vec![
                node("s", NodeKind::Start),
                node("db", NodeKind::Database),
                node("p", NodeKind::Screen),
            ],
            edges: vec![],
            notes: vec![],
            questions: vec![],
        };
        assign_lanes(&mut d);
        let groups: Vec<&str> = d.groups.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(groups, vec!["lane-user", "lane-frontend", "lane-backend"]);
        assert_eq!(d.nodes[1].group.as_deref(), Some("lane-backend"));
        assert!(d.groups.iter().all(|g| g.kind == GroupKind::Lane));
    }
}
