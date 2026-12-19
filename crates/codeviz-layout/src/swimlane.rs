//! Swimlane layout for workflow diagrams: lanes are columns (User, Frontend,
//! Backend, External) side by side, and the flow runs top to bottom.
//!
//! Each node gets a row from the longest path from the start (cycles are cut
//! at their back edges, End goes to the last row), nodes that share a lane and
//! a row are ordered by barycenter sweeps, and everything snaps to the grid.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use codeviz_core::error::StageError;
use codeviz_core::ir::{Diagram, GroupKind, NodeKind};
use codeviz_core::layout::{Layout, Layouter, Previous, Rect, Route, Stable, snap};
use codeviz_core::workflow::lane_of;

use crate::node_size;

#[derive(Debug, Clone, Copy)]
pub struct SwimlaneLayouter {
    /// Gap between boxes side by side in a lane.
    pub node_gap: i32,
    /// Gap between rows.
    pub row_gap: i32,
    /// Padding inside a lane.
    pub lane_padding: i32,
    /// Height of a lane's title bar (the `lane` style's `startSize`).
    pub lane_header: i32,
    pub min_lane_width: i32,
    pub margin: i32,
    pub sweeps: usize,
}

impl Default for SwimlaneLayouter {
    fn default() -> Self {
        SwimlaneLayouter {
            node_gap: 32,
            row_gap: 48,
            lane_padding: 24,
            lane_header: 32,
            min_lane_width: 200,
            margin: 40,
            sweeps: 4,
        }
    }
}

impl Layouter for SwimlaneLayouter {
    fn stabilize(&self, d: &Diagram, auto: Layout, previous: &Previous) -> Stable {
        crate::stable::stabilize(d, auto, previous)
    }

    fn route(&self, d: &Diagram, layout: &Layout) -> BTreeMap<String, Route> {
        crate::route::Router {
            flow: crate::route::Flow::TopToBottom,
            group_header: self.lane_header,
            lane_header: self.lane_header,
        }
        .route(d, layout)
    }

    fn name(&self) -> &str {
        "swimlane"
    }

    fn layout(&self, d: &Diagram) -> Result<Layout, StageError> {
        let lanes: Vec<&str> = d
            .groups
            .iter()
            .filter(|g| g.kind == GroupKind::Lane)
            .map(|g| g.id.as_str())
            .collect();
        // A node outside every lane goes to its kind's lane, else to an extra
        // column right of the lanes.
        let extra = lanes.len();
        let lane_of_node: Vec<usize> = d
            .nodes
            .iter()
            .map(|n| {
                n.group
                    .as_deref()
                    .and_then(|g| lanes.iter().position(|l| *l == g))
                    .or_else(|| lanes.iter().position(|l| *l == lane_of(n.kind)))
                    .unwrap_or(extra)
            })
            .collect();
        let rank = ranks(d);
        let last = rank.iter().copied().max().unwrap_or(0);

        // Cells: (lane, row) → node indexes, ordered by barycenter.
        let mut cells: BTreeMap<(usize, usize), Vec<usize>> = BTreeMap::new();
        for (i, (l, r)) in lane_of_node.iter().zip(&rank).enumerate() {
            cells.entry((*l, *r)).or_default().push(i);
        }
        let index: BTreeMap<&str, usize> = d
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let mut preds: Vec<Vec<usize>> = vec![vec![]; d.nodes.len()];
        let mut succs: Vec<Vec<usize>> = vec![vec![]; d.nodes.len()];
        for e in &d.edges {
            if let (Some(a), Some(b)) = (index.get(e.from.as_str()), index.get(e.to.as_str()))
                && a != b
            {
                succs[*a].push(*b);
                preds[*b].push(*a);
            }
        }
        for sweep in 0..self.sweeps {
            let down = sweep % 2 == 0;
            // Horizontal position of every node: lane first, then slot.
            let mut pos = vec![0.0f64; d.nodes.len()];
            for ((l, _), members) in &cells {
                for (k, i) in members.iter().enumerate() {
                    pos[*i] = (*l as f64) * 1000.0 + k as f64;
                }
            }
            let rows: Vec<usize> = if down {
                (0..=last).collect()
            } else {
                (0..=last).rev().collect()
            };
            for r in rows {
                for ((_, row), members) in cells.iter_mut() {
                    if *row != r || members.len() < 2 {
                        continue;
                    }
                    let mut keyed: Vec<(f64, usize)> = members
                        .iter()
                        .enumerate()
                        .map(|(k, i)| {
                            let near = if down { &preds[*i] } else { &succs[*i] };
                            let ps: Vec<f64> = near.iter().map(|j| pos[*j]).collect();
                            let key = if ps.is_empty() {
                                k as f64
                            } else {
                                ps.iter().sum::<f64>() / ps.len() as f64
                            };
                            (key, *i)
                        })
                        .collect();
                    keyed.sort_by(|a, b| {
                        a.0.partial_cmp(&b.0)
                            .unwrap_or(Ordering::Equal)
                            .then_with(|| d.nodes[a.1].id.cmp(&d.nodes[b.1].id))
                    });
                    *members = keyed.into_iter().map(|(_, i)| i).collect();
                }
            }
        }

        // Sizes: lane widths from their widest row, row heights from their tallest box.
        let size: Vec<(i32, i32)> = d.nodes.iter().map(|n| node_size(n.kind)).collect();
        let cell_width = |members: &[usize]| -> i32 {
            members.iter().map(|i| size[*i].0).sum::<i32>()
                + self.node_gap * (members.len() as i32 - 1).max(0)
        };
        let mut lane_w: Vec<i32> = vec![self.min_lane_width; extra + 1];
        for ((l, _), members) in &cells {
            lane_w[*l] = lane_w[*l].max(cell_width(members) + 2 * self.lane_padding);
        }
        let lane_w: Vec<i32> = lane_w.into_iter().map(snap).collect();
        let mut row_h = vec![0i32; last + 1];
        for (i, r) in rank.iter().enumerate() {
            row_h[*r] = row_h[*r].max(size[i].1);
        }
        let mut row_y = vec![0i32; last + 1];
        let mut y = self.lane_header + self.lane_padding;
        for r in 0..=last {
            row_y[r] = y;
            y += row_h[r] + self.row_gap;
        }
        let lane_h = snap(y - self.row_gap + self.lane_padding);

        let mut layout = Layout::default();
        let mut x = self.margin;
        let mut lane_x = vec![0i32; extra + 1];
        for (l, id) in lanes.iter().enumerate() {
            lane_x[l] = x;
            let used = cells.keys().any(|(cl, _)| *cl == l);
            if used {
                layout.groups.insert(
                    (*id).to_string(),
                    Rect {
                        x: snap(x),
                        y: snap(self.margin),
                        w: lane_w[l],
                        h: lane_h,
                    },
                );
                x += lane_w[l];
            }
        }
        lane_x[extra] = x + self.node_gap;
        for ((l, r), members) in &cells {
            let w = cell_width(members);
            let mut nx = (lane_w[*l] - w) / 2;
            for i in members {
                let (bw, bh) = size[*i];
                let ny = row_y[*r] + (row_h[*r] - bh) / 2;
                // Lane members are placed inside their lane; others absolutely.
                let (ox, oy) = if *l == extra {
                    (lane_x[extra], self.margin)
                } else {
                    (0, 0)
                };
                layout.nodes.insert(
                    d.nodes[*i].id.clone(),
                    Rect {
                        x: snap(ox + nx),
                        y: snap(oy + ny),
                        w: bw,
                        h: bh,
                    },
                );
                nx += bw + self.node_gap;
            }
        }
        Ok(layout)
    }
}

/// Row of every node: longest path from the sources, back edges ignored,
/// End nodes on the last row.
fn ranks(d: &Diagram) -> Vec<usize> {
    let n = d.nodes.len();
    let index: BTreeMap<&str, usize> = d
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (n.id.as_str(), i))
        .collect();
    let mut succ: Vec<Vec<usize>> = vec![vec![]; n];
    let mut has_pred = vec![false; n];
    for e in &d.edges {
        if let (Some(a), Some(b)) = (index.get(e.from.as_str()), index.get(e.to.as_str()))
            && a != b
        {
            succ[*a].push(*b);
            has_pred[*b] = true;
        }
    }
    // Roots: Start first, then nodes nothing points at, then the rest (cycles).
    let mut roots: Vec<usize> = (0..n)
        .filter(|i| d.nodes[*i].kind == NodeKind::Start)
        .collect();
    roots.extend((0..n).filter(|i| !has_pred[*i] && d.nodes[*i].kind != NodeKind::Start));
    roots.extend(0..n);

    // Depth-first search marks back edges (edges into a node on the stack).
    let mut state = vec![0u8; n]; // 0 new, 1 on stack, 2 done
    let mut back: BTreeSet<(usize, usize)> = BTreeSet::new();
    for r in roots {
        if state[r] != 0 {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(r, 0)];
        state[r] = 1;
        while let Some((v, k)) = stack.pop() {
            if k < succ[v].len() {
                stack.push((v, k + 1));
                let w = succ[v][k];
                match state[w] {
                    0 => {
                        state[w] = 1;
                        stack.push((w, 0));
                    }
                    1 => {
                        back.insert((v, w));
                    }
                    _ => {}
                }
            } else {
                state[v] = 2;
            }
        }
    }

    // Longest path over the remaining DAG (Kahn's order, smallest index first).
    let mut indeg = vec![0usize; n];
    for (v, ws) in succ.iter().enumerate() {
        for w in ws {
            if !back.contains(&(v, *w)) {
                indeg[*w] += 1;
            }
        }
    }
    let mut ready: BTreeSet<usize> = (0..n).filter(|i| indeg[*i] == 0).collect();
    let mut rank = vec![0usize; n];
    while let Some(v) = ready.pop_first() {
        for w in &succ[v] {
            if back.contains(&(v, *w)) {
                continue;
            }
            rank[*w] = rank[*w].max(rank[v] + 1);
            indeg[*w] -= 1;
            if indeg[*w] == 0 {
                ready.insert(*w);
            }
        }
    }
    let ends: Vec<usize> = (0..n)
        .filter(|i| d.nodes[*i].kind == NodeKind::End)
        .collect();
    if !ends.is_empty() {
        let deepest = (0..n)
            .filter(|i| d.nodes[*i].kind != NodeKind::End)
            .map(|i| rank[i])
            .max()
            .unwrap_or(0);
        for e in ends {
            rank[e] = deepest + 1;
        }
    }
    rank
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeviz_core::ir::{DiagramKind, Edge, EdgeKind, Node};
    use codeviz_core::workflow::assign_lanes;

    fn node(id: &str, kind: NodeKind) -> Node {
        Node {
            id: id.into(),
            label: id.into(),
            kind,
            tech: None,
            group: None,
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
            kind: EdgeKind::Navigation,
            evidence: vec![],
        }
    }

    fn flow() -> Diagram {
        let mut d = Diagram {
            kind: DiagramKind::Workflow,
            title: "t".into(),
            groups: vec![],
            nodes: vec![
                node("start", NodeKind::Start),
                node("scr", NodeKind::Screen),
                node("buy", NodeKind::Action),
                node("cancel", NodeKind::Action),
                node("api", NodeKind::Service),
                node("db", NodeKind::Database),
                node("pay", NodeKind::ExternalApi),
                node("end", NodeKind::End),
            ],
            edges: vec![
                edge("start", "scr"),
                edge("scr", "buy"),
                edge("scr", "cancel"),
                edge("buy", "api"),
                edge("api", "db"),
                edge("api", "pay"),
                edge("buy", "end"),
                edge("cancel", "end"),
                // A retry loop: drawn, but it does not change the rows.
                edge("api", "scr"),
            ],
            notes: vec![],
            questions: vec![],
        };
        assign_lanes(&mut d);
        d
    }

    #[test]
    fn rows_run_top_to_bottom_in_lanes() {
        let d = flow();
        let l = SwimlaneLayouter::default().layout(&d).unwrap();
        assert_eq!(l, SwimlaneLayouter::default().layout(&d).unwrap());
        let y = |id: &str| l.nodes[id].y;
        assert!(y("start") < y("scr") && y("scr") < y("buy") && y("buy") < y("api"));
        assert!(y("api") < y("db") && y("db") < y("end"));
        assert_eq!(y("buy"), y("cancel"));
        // Lanes left to right in order, side by side, all the same height.
        let lanes: Vec<Rect> = [
            "lane-user",
            "lane-frontend",
            "lane-backend",
            "lane-external",
        ]
        .iter()
        .map(|id| l.groups[*id])
        .collect();
        for w in lanes.windows(2) {
            assert_eq!(w[0].x + w[0].w, w[1].x);
            assert_eq!(w[0].h, w[1].h);
        }
        // Every box sits inside its lane, below the title bar, on the grid.
        for n in &d.nodes {
            let r = l.nodes[&n.id];
            let g = l.groups[n.group.as_deref().unwrap()];
            assert!(
                r.x >= 0 && r.x + r.w <= g.w && r.y >= 32 && r.y + r.h <= g.h,
                "{}",
                n.id
            );
            assert_eq!((r.x % 8, r.y % 8), (0, 0));
        }
        // Boxes in one lane and row do not overlap.
        let (b, c) = (l.nodes["buy"], l.nodes["cancel"]);
        assert!(b.x + b.w <= c.x || c.x + c.w <= b.x);
    }
}
