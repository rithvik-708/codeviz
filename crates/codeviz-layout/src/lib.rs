//! codeviz-layout: deterministic placement of nodes and containers.
//!
//! [`LayeredLayouter`] (system diagrams) is pure Rust: nodes are put in tiers
//! (columns, left to right) by kind, ordered within a column by barycenter
//! sweeps, and snapped to an 8 px grid. [`SwimlaneLayouter`] does workflows.
//! [`DefaultLayouter`] picks by diagram kind. draw.io routes the edges itself.

pub mod stable;
pub mod swimlane;

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use codeviz_core::error::StageError;
use codeviz_core::ir::{Diagram, DiagramKind, Node, NodeKind};
use codeviz_core::layout::{Layout, Layouter, Previous, Rect, Stable, snap};

pub use swimlane::SwimlaneLayouter;

/// Layered tiers for system diagrams, swimlanes for workflows.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultLayouter {
    pub layered: LayeredLayouter,
    pub swimlane: SwimlaneLayouter,
}

impl Layouter for DefaultLayouter {
    fn stabilize(&self, d: &Diagram, auto: Layout, previous: &Previous) -> Stable {
        stable::stabilize(d, auto, previous)
    }

    fn name(&self) -> &str {
        "default"
    }

    fn layout(&self, d: &Diagram) -> Result<Layout, StageError> {
        match d.kind {
            DiagramKind::System => self.layered.layout(d),
            DiagramKind::Workflow => self.swimlane.layout(d),
        }
    }
}

/// Proxy and gateway technologies, placed in the edge tier.
const GATEWAY_TECH: &[&str] = &[
    "nginx", "traefik", "caddy", "envoy", "haproxy", "kong", "gateway",
];

/// Column index of a node in a system diagram (clients → edge → services → async → data → external).
pub fn tier(node: &Node) -> u8 {
    match node.kind {
        NodeKind::Actor => 0,
        NodeKind::Frontend | NodeKind::Screen => 1,
        NodeKind::Service
            if node
                .tech
                .as_deref()
                .is_some_and(|t| GATEWAY_TECH.iter().any(|g| t.to_lowercase().contains(g))) =>
        {
            2
        }
        NodeKind::Service
        | NodeKind::Action
        | NodeKind::Decision
        | NodeKind::Start
        | NodeKind::End => 3,
        NodeKind::Job | NodeKind::Queue => 4,
        NodeKind::Database | NodeKind::Cache => 5,
        NodeKind::ExternalApi => 6,
    }
}

/// Default box size of a node kind.
pub fn node_size(kind: NodeKind) -> (i32, i32) {
    match kind {
        NodeKind::Actor => (40, 64),
        NodeKind::Database | NodeKind::Cache => (120, 80),
        NodeKind::Queue => (160, 64),
        NodeKind::ExternalApi => (160, 88),
        NodeKind::Decision => (120, 80),
        NodeKind::Start | NodeKind::End => (120, 48),
        _ => (160, 64),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LayeredLayouter {
    /// Gap between boxes in a column.
    pub node_gap: i32,
    /// Gap between columns.
    pub column_gap: i32,
    /// Padding inside a container.
    pub group_padding: i32,
    /// Height of a container's title bar.
    pub group_header: i32,
    /// Margin around the whole diagram.
    pub margin: i32,
    /// Barycenter sweeps.
    pub sweeps: usize,
}

impl Default for LayeredLayouter {
    fn default() -> Self {
        LayeredLayouter {
            node_gap: 32,
            column_gap: 96,
            group_padding: 24,
            group_header: 24,
            margin: 40,
            sweeps: 4,
        }
    }
}

/// A thing placed in a column: one node, or a whole container.
#[derive(Debug, Clone)]
struct Item {
    id: String,
    w: i32,
    h: i32,
}

/// Order the items of each column (keyed by tier) to reduce crossings.
/// `adj` maps an item id to the ids it is connected to. Ties break by id.
fn order_columns(
    columns: &mut BTreeMap<u8, Vec<Item>>,
    adj: &BTreeMap<String, BTreeSet<String>>,
    sweeps: usize,
) {
    for col in columns.values_mut() {
        col.sort_by(|a, b| a.id.cmp(&b.id));
    }
    let tiers: Vec<u8> = columns.keys().copied().collect();
    for sweep in 0..sweeps {
        let forward = sweep % 2 == 0;
        let order: Vec<u8> = if forward {
            tiers.clone()
        } else {
            tiers.iter().rev().copied().collect()
        };
        for (k, t) in order.iter().enumerate() {
            if k == 0 {
                continue;
            }
            // Positions of every item in the other columns already ordered this sweep.
            let mut pos: BTreeMap<&str, f64> = BTreeMap::new();
            for prev in &order[..k] {
                if let Some(col) = columns.get(prev) {
                    for (i, it) in col.iter().enumerate() {
                        pos.insert(it.id.as_str(), i as f64);
                    }
                }
            }
            let Some(col) = columns.get(t) else {
                continue;
            };
            let mut keyed: Vec<(f64, Item)> = col
                .iter()
                .enumerate()
                .map(|(i, it)| {
                    let ps: Vec<f64> = adj
                        .get(&it.id)
                        .into_iter()
                        .flatten()
                        .filter_map(|n| pos.get(n.as_str()).copied())
                        .collect();
                    let key = if ps.is_empty() {
                        i as f64
                    } else {
                        ps.iter().sum::<f64>() / ps.len() as f64
                    };
                    (key, it.clone())
                })
                .collect();
            keyed.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap_or(Ordering::Equal)
                    .then_with(|| a.1.id.cmp(&b.1.id))
            });
            if let Some(col) = columns.get_mut(t) {
                *col = keyed.into_iter().map(|(_, it)| it).collect();
            }
        }
    }
}

/// Place ordered columns left to right, each centred vertically on the tallest.
/// Returns positions relative to `(ox, oy)` and the total size.
fn place_columns(
    columns: &BTreeMap<u8, Vec<Item>>,
    ox: i32,
    oy: i32,
    node_gap: i32,
    column_gap: i32,
) -> (BTreeMap<String, Rect>, i32, i32) {
    let heights: Vec<i32> = columns
        .values()
        .map(|c| c.iter().map(|i| i.h).sum::<i32>() + node_gap * (c.len() as i32 - 1).max(0))
        .collect();
    let max_h = heights.iter().copied().max().unwrap_or(0);
    let mut out = BTreeMap::new();
    let mut x = ox;
    for (col, h) in columns.values().zip(heights) {
        let w = col.iter().map(|i| i.w).max().unwrap_or(0);
        let mut y = oy + snap((max_h - h) / 2);
        for it in col {
            let ix = x + snap((w - it.w) / 2);
            out.insert(
                it.id.clone(),
                Rect {
                    x: snap(ix),
                    y: snap(y),
                    w: it.w,
                    h: it.h,
                },
            );
            y += it.h + node_gap;
        }
        x += w + column_gap;
    }
    let total_w = (x - column_gap - ox).max(0);
    (out, total_w, max_h)
}

impl Layouter for LayeredLayouter {
    fn stabilize(&self, d: &Diagram, auto: Layout, previous: &Previous) -> Stable {
        stable::stabilize(d, auto, previous)
    }

    fn name(&self) -> &str {
        "layered"
    }

    fn layout(&self, d: &Diagram) -> Result<Layout, StageError> {
        let group_ids: BTreeSet<&str> = d.groups.iter().map(|g| g.id.as_str()).collect();
        let group_of = |n: &Node| -> Option<String> {
            n.group.clone().filter(|g| group_ids.contains(g.as_str()))
        };
        let block_of: BTreeMap<&str, String> = d
            .nodes
            .iter()
            .map(|n| (n.id.as_str(), group_of(n).unwrap_or_else(|| n.id.clone())))
            .collect();

        // Node-level adjacency (for ordering inside containers) and block-level adjacency.
        let mut node_adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut block_adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for e in &d.edges {
            let (Some(a), Some(b)) = (block_of.get(e.from.as_str()), block_of.get(e.to.as_str()))
            else {
                continue;
            };
            node_adj
                .entry(e.from.clone())
                .or_default()
                .insert(e.to.clone());
            node_adj
                .entry(e.to.clone())
                .or_default()
                .insert(e.from.clone());
            if a != b {
                block_adj.entry(a.clone()).or_default().insert(b.clone());
                block_adj.entry(b.clone()).or_default().insert(a.clone());
            }
        }

        let mut layout = Layout::default();
        let mut blocks: BTreeMap<u8, Vec<Item>> = BTreeMap::new();

        // Lay out each container internally.
        for g in &d.groups {
            let members: Vec<&Node> = d
                .nodes
                .iter()
                .filter(|n| group_of(n).as_deref() == Some(g.id.as_str()))
                .collect();
            if members.is_empty() {
                continue;
            }
            let mut cols: BTreeMap<u8, Vec<Item>> = BTreeMap::new();
            for n in &members {
                let (w, h) = node_size(n.kind);
                cols.entry(tier(n)).or_default().push(Item {
                    id: n.id.clone(),
                    w,
                    h,
                });
            }
            order_columns(&mut cols, &node_adj, self.sweeps);
            let top = self.group_header + self.group_padding;
            let (pos, w, h) = place_columns(
                &cols,
                self.group_padding,
                top,
                self.node_gap,
                self.column_gap / 2,
            );
            layout.nodes.extend(pos);
            let gw = snap(w + 2 * self.group_padding);
            let gh = snap(h + top + self.group_padding);
            let t = members.iter().map(|n| tier(n)).min().unwrap_or(3);
            blocks.entry(t).or_default().push(Item {
                id: g.id.clone(),
                w: gw,
                h: gh,
            });
        }
        for n in d.nodes.iter().filter(|n| group_of(n).is_none()) {
            let (w, h) = node_size(n.kind);
            blocks.entry(tier(n)).or_default().push(Item {
                id: n.id.clone(),
                w,
                h,
            });
        }

        order_columns(&mut blocks, &block_adj, self.sweeps);
        let (pos, _, _) = place_columns(
            &blocks,
            self.margin,
            self.margin,
            self.node_gap,
            self.column_gap,
        );
        for (id, r) in pos {
            if group_ids.contains(id.as_str()) {
                layout.groups.insert(id, r);
            } else {
                layout.nodes.insert(id, r);
            }
        }
        Ok(layout)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeviz_core::ir::{DiagramKind, Edge, EdgeKind, Group, GroupKind};

    fn node(id: &str, kind: NodeKind, group: Option<&str>) -> Node {
        Node {
            id: id.into(),
            label: id.into(),
            kind,
            tech: None,
            group: group.map(str::to_string),
            description: None,
            evidence: vec![],
        }
    }

    fn edge(from: &str, to: &str) -> Edge {
        Edge {
            id: format!("e-{from}-{to}"),
            from: from.into(),
            to: to.into(),
            label: None,
            kind: EdgeKind::Sync,
            evidence: vec![],
        }
    }

    fn sample() -> Diagram {
        Diagram {
            kind: DiagramKind::System,
            title: "t".into(),
            groups: vec![Group {
                id: "grp".into(),
                label: "g".into(),
                kind: GroupKind::Deployment,
            }],
            nodes: vec![
                node("user", NodeKind::Actor, None),
                node("web", NodeKind::Frontend, Some("grp")),
                node("api", NodeKind::Service, Some("grp")),
                node("db", NodeKind::Database, Some("grp")),
                node("stripe", NodeKind::ExternalApi, None),
                node("openai", NodeKind::ExternalApi, None),
            ],
            edges: vec![
                edge("user", "web"),
                edge("web", "api"),
                edge("api", "db"),
                edge("api", "stripe"),
            ],
            notes: vec![],
            questions: vec![],
        }
    }

    fn overlaps(a: &Rect, b: &Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    #[test]
    fn deterministic_grid_aligned_and_non_overlapping() {
        let d = sample();
        let l1 = LayeredLayouter::default().layout(&d).unwrap();
        let l2 = LayeredLayouter::default().layout(&d).unwrap();
        assert_eq!(l1, l2);
        for r in l1.nodes.values().chain(l1.groups.values()) {
            assert_eq!(r.x % 8, 0);
            assert_eq!(r.y % 8, 0);
        }
        // Top-level blocks never overlap.
        let top: Vec<Rect> = ["user", "stripe", "openai"]
            .iter()
            .map(|id| l1.nodes[*id])
            .chain([l1.groups["grp"]])
            .collect();
        for (i, a) in top.iter().enumerate() {
            for b in &top[i + 1..] {
                assert!(!overlaps(a, b), "{a:?} overlaps {b:?}");
            }
        }
        // Children fit inside their container.
        let g = l1.groups["grp"];
        for id in ["web", "api", "db"] {
            let r = l1.nodes[id];
            assert!(
                r.x >= 0 && r.y >= 24 && r.x + r.w <= g.w && r.y + r.h <= g.h,
                "{id} {r:?} in {g:?}"
            );
        }
    }

    #[test]
    fn tiers_go_left_to_right() {
        let d = sample();
        let l = LayeredLayouter::default().layout(&d).unwrap();
        assert!(l.nodes["user"].x < l.groups["grp"].x);
        assert!(l.groups["grp"].x < l.nodes["stripe"].x);
        let (web, api, db) = (l.nodes["web"], l.nodes["api"], l.nodes["db"]);
        assert!(web.x < api.x && api.x < db.x);
    }

    #[test]
    fn barycenter_puts_connected_items_together() {
        let mut d = sample();
        d.groups.clear();
        for n in &mut d.nodes {
            n.group = None;
        }
        // Two services; "zeta" talks to "a-db", "alpha" to "z-db". Ordering should follow edges.
        d.nodes = vec![
            node("alpha", NodeKind::Service, None),
            node("zeta", NodeKind::Service, None),
            node("a-db", NodeKind::Database, None),
            node("z-db", NodeKind::Database, None),
        ];
        d.edges = vec![edge("zeta", "a-db"), edge("alpha", "z-db")];
        let l = LayeredLayouter::default().layout(&d).unwrap();
        let alpha_above = l.nodes["alpha"].y < l.nodes["zeta"].y;
        let zdb_above = l.nodes["z-db"].y < l.nodes["a-db"].y;
        assert_eq!(alpha_above, zdb_above);
    }
}
