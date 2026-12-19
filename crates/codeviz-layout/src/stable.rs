//! Stable re-runs: merge a fresh layout with the file it replaces.
//!
//! - A box the user moved or resized (its drawn geometry differs from the
//!   `codeviz_auto_pos`/`codeviz_auto_size` written last time) keeps its
//!   geometry, if it is still in the same container.
//! - Every other box takes its place in the fresh layout, so an unchanged
//!   diagram gives the same file.
//! - A new box with an edge to a box the user moved is put to the right of it.
//! - Boxes that now overlap a kept one move down, and containers grow to hold
//!   their boxes.

use std::collections::BTreeSet;

use codeviz_core::ir::Diagram;
use codeviz_core::layout::{Layout, Previous, Rect, Stable, snap};

/// Space between a box and one it was moved clear of.
const GAP: i32 = 24;
/// Space from a container's edge to its boxes.
const PAD: i32 = 24;
/// Space between a moved box and a new neighbour placed beside it.
const BESIDE: i32 = 48;
/// The top layer's id in draw.io.
const ROOT: &str = "1";

pub fn stabilize(d: &Diagram, auto: Layout, prev: &Previous) -> Stable {
    let mut layout = auto.clone();
    let mut kept: BTreeSet<String> = BTreeSet::new();

    for id in auto.groups.keys() {
        if let Some(c) = prev.cells.get(id)
            && c.group
            && !c.edge
            && c.parent == ROOT
            && c.moved()
            && let Some(r) = c.rect
        {
            layout.groups.insert(id.clone(), r);
            kept.insert(id.clone());
        }
    }
    let parent_of = |id: &str| -> String {
        d.nodes
            .iter()
            .find(|n| n.id == id)
            .and_then(|n| n.group.as_deref())
            .filter(|g| auto.groups.contains_key(*g))
            .unwrap_or(ROOT)
            .to_string()
    };
    for n in &d.nodes {
        if !auto.nodes.contains_key(&n.id) {
            continue;
        }
        if let Some(c) = prev.cells.get(&n.id)
            && !c.edge
            && !c.group
            && c.parent == parent_of(&n.id)
            && c.moved()
            && let Some(r) = c.rect
        {
            layout.nodes.insert(n.id.clone(), r);
            kept.insert(n.id.clone());
        }
    }
    if kept.is_empty() {
        // Nothing was moved: the fresh layout as it is.
        return Stable {
            placed: auto.clone(),
            layout: auto,
        };
    }

    // New boxes go beside a moved neighbour in the same container. Such a box
    // belongs to the user's arrangement: its recorded place stays the fresh
    // one, so later runs keep it where it was put, like a moved box.
    let mut beside: BTreeSet<String> = BTreeSet::new();
    for n in &d.nodes {
        if prev.cells.contains_key(&n.id) || !layout.nodes.contains_key(&n.id) {
            continue;
        }
        let parent = parent_of(&n.id);
        let neighbour = d
            .edges
            .iter()
            .filter_map(|e| match (e.from == n.id, e.to == n.id) {
                (true, _) => Some(e.to.as_str()),
                (_, true) => Some(e.from.as_str()),
                _ => None,
            })
            .find(|o| kept.contains(*o) && parent_of(o) == parent);
        if let Some(o) = neighbour
            && let (Some(nb), Some(mine)) =
                (layout.nodes.get(o).copied(), layout.nodes.get_mut(&n.id))
        {
            mine.x = snap(nb.x + nb.w + BESIDE);
            mine.y = nb.y;
            beside.insert(n.id.clone());
        }
    }

    // Inside each container, then at the top level.
    let containers: Vec<String> = d
        .groups
        .iter()
        .map(|g| g.id.clone())
        .filter(|g| layout.groups.contains_key(g))
        .collect();
    for g in &containers {
        let members: Vec<String> = d
            .nodes
            .iter()
            .filter(|n| layout.nodes.contains_key(&n.id) && parent_of(&n.id) == *g)
            .map(|n| n.id.clone())
            .collect();
        separate(&members, &mut layout.nodes, &kept);
        let need = members
            .iter()
            .filter_map(|m| layout.nodes.get(m))
            .fold((0, 0), |(w, h), r| {
                (w.max(r.x + r.w + PAD), h.max(r.y + r.h + PAD))
            });
        if let Some(r) = layout.groups.get_mut(g) {
            r.w = r.w.max(snap_up(need.0));
            r.h = r.h.max(snap_up(need.1));
        }
    }
    // Top level: containers and boxes outside any, in one space.
    let mut top: Vec<(String, Rect)> = containers
        .iter()
        .filter_map(|g| layout.groups.get(g).map(|r| (g.clone(), *r)))
        .collect();
    top.extend(
        d.nodes
            .iter()
            .filter(|n| parent_of(&n.id) == ROOT)
            .filter_map(|n| layout.nodes.get(&n.id).map(|r| (n.id.clone(), *r))),
    );
    let mut rects: std::collections::BTreeMap<String, Rect> = top.iter().cloned().collect();
    let order: Vec<String> = top.into_iter().map(|(id, _)| id).collect();
    separate(&order, &mut rects, &kept);
    for (id, r) in rects {
        if let Some(g) = layout.groups.get_mut(&id) {
            *g = r;
        } else if let Some(n) = layout.nodes.get_mut(&id) {
            *n = r;
        }
    }

    // What codeviz placed: the drawn box, except where the user's box was
    // kept or a new box was put beside one.
    let mut placed = auto;
    for (id, r) in &layout.nodes {
        if !kept.contains(id) && !beside.contains(id) {
            placed.nodes.insert(id.clone(), *r);
        }
    }
    for (id, r) in &layout.groups {
        if !kept.contains(id) {
            placed.groups.insert(id.clone(), *r);
        }
    }
    Stable { layout, placed }
}

/// Move boxes down, in order, until none overlaps a kept box or one already
/// placed. Kept boxes do not move.
fn separate(
    order: &[String],
    rects: &mut std::collections::BTreeMap<String, Rect>,
    kept: &BTreeSet<String>,
) {
    let mut fixed: Vec<Rect> = order
        .iter()
        .filter(|id| kept.contains(*id))
        .filter_map(|id| rects.get(id).copied())
        .collect();
    for id in order.iter().filter(|id| !kept.contains(*id)) {
        let Some(mut r) = rects.get(id).copied() else {
            continue;
        };
        // Each step moves below a box, so this ends; the bound is a guard.
        for _ in 0..=fixed.len() {
            match fixed.iter().find(|f| overlaps(&r, f)) {
                Some(f) => r.y = snap_up(f.y + f.h + GAP),
                None => break,
            }
        }
        fixed.push(r);
        rects.insert(id.clone(), r);
    }
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Round up to the grid.
fn snap_up(v: i32) -> i32 {
    let s = snap(v);
    if s < v {
        s + codeviz_core::layout::GRID
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeviz_core::ir::{DiagramKind, Edge, EdgeKind, Group, GroupKind, Node, NodeKind};
    use codeviz_core::layout::PrevCell;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    fn node(id: &str, group: Option<&str>) -> Node {
        Node {
            id: id.into(),
            label: id.into(),
            kind: NodeKind::Service,
            tech: None,
            group: group.map(str::to_string),
            description: None,
            evidence: vec![],
        }
    }

    fn cell(parent: &str, drawn: Rect, auto: Rect) -> PrevCell {
        PrevCell {
            edge: false,
            group: false,
            parent: parent.into(),
            rect: Some(drawn),
            auto_pos: Some((auto.x, auto.y)),
            auto_size: Some((auto.w, auto.h)),
            source: None,
            target: None,
            geometry: None,
            points: vec![],
            auto_route: vec![],
            raw: String::new(),
        }
    }

    fn diagram(nodes: Vec<Node>, edges: &[(&str, &str)]) -> Diagram {
        Diagram {
            kind: DiagramKind::System,
            title: "t".into(),
            groups: vec![Group {
                id: "g".into(),
                label: "g".into(),
                kind: GroupKind::Deployment,
            }],
            nodes,
            edges: edges
                .iter()
                .enumerate()
                .map(|(i, (f, t))| Edge {
                    id: format!("e{i}"),
                    from: f.to_string(),
                    to: t.to_string(),
                    label: None,
                    kind: EdgeKind::Sync,
                    evidence: vec![],
                })
                .collect(),
            notes: vec![],
            questions: vec![],
        }
    }

    fn auto() -> Layout {
        let mut l = Layout::default();
        l.groups.insert("g".into(), rect(40, 40, 400, 200));
        l.nodes.insert("a".into(), rect(24, 48, 160, 64));
        l.nodes.insert("b".into(), rect(216, 48, 160, 64));
        l.nodes.insert("c".into(), rect(600, 48, 160, 64));
        l
    }

    /// The file a run writes, as the next run reads it.
    fn written(d: &Diagram, s: &Stable) -> Previous {
        let mut p = Previous::default();
        for (id, r) in &s.layout.groups {
            let a = s.placed.groups[id];
            let mut c = cell("1", *r, a);
            c.group = true;
            p.cells.insert(id.clone(), c);
        }
        for n in &d.nodes {
            let (Some(r), Some(a)) = (s.layout.nodes.get(&n.id), s.placed.nodes.get(&n.id)) else {
                continue;
            };
            let parent = n
                .group
                .as_deref()
                .filter(|g| s.layout.groups.contains_key(*g))
                .unwrap_or("1");
            p.cells.insert(n.id.clone(), cell(parent, *r, *a));
        }
        p
    }

    /// Run again on the file just written, with the same code: nothing moves.
    fn assert_stable(d: &Diagram, auto: Layout, prev: &Previous) {
        let first = stabilize(d, auto.clone(), prev);
        let second = stabilize(d, auto.clone(), &written(d, &first));
        assert_eq!(first.layout, second.layout);
        let third = stabilize(d, auto, &written(d, &second));
        assert_eq!(second, third);
    }

    #[test]
    fn nothing_moved_keeps_the_fresh_layout() {
        let d = diagram(
            vec![node("a", Some("g")), node("b", Some("g")), node("c", None)],
            &[],
        );
        let mut prev = Previous::default();
        let a = rect(24, 48, 160, 64);
        prev.cells.insert("a".into(), cell("g", a, a));
        let s = stabilize(&d, auto(), &prev);
        assert_eq!(s.layout, auto());
        assert_eq!(s.placed, auto());
    }

    #[test]
    fn a_moved_box_is_kept_and_others_make_room() {
        let d = diagram(
            vec![
                node("a", Some("g")),
                node("b", Some("g")),
                node("c", None),
                node("new", Some("g")),
            ],
            &[("new", "a")],
        );
        let mut l = auto();
        l.nodes.insert("new".into(), rect(24, 136, 160, 64));
        let mut prev = Previous::default();
        // The user dragged `a` onto `b`'s fresh place.
        prev.cells.insert(
            "a".into(),
            cell("g", rect(208, 56, 160, 64), rect(24, 48, 160, 64)),
        );
        let b = rect(216, 48, 160, 64);
        prev.cells.insert("b".into(), cell("g", b, b));
        let s = stabilize(&d, l.clone(), &prev);
        assert_eq!(s.layout.nodes["a"], rect(208, 56, 160, 64));
        // `b` moved below the kept box.
        assert_eq!(s.layout.nodes["b"], rect(216, 144, 160, 64));
        // The new box went beside its moved neighbour.
        assert_eq!(s.layout.nodes["new"], rect(416, 56, 160, 64));
        // The container grew to hold them.
        assert!(s.layout.groups["g"].w >= 416 + 160 + PAD);
        // codeviz's own place for `a` is the fresh one, so the next run keeps it again.
        assert_eq!(s.placed.nodes["a"], l.nodes["a"]);
        assert_eq!(s.placed.nodes["b"], s.layout.nodes["b"]);
        // Same input, same result; and the next run changes nothing.
        assert_eq!(s, stabilize(&d, l.clone(), &prev));
        assert_stable(&d, l, &prev);
    }

    #[test]
    fn a_box_in_another_container_now_takes_the_fresh_place() {
        let d = diagram(vec![node("a", None)], &[]);
        let mut l = Layout::default();
        l.nodes.insert("a".into(), rect(24, 48, 160, 64));
        let mut prev = Previous::default();
        prev.cells.insert(
            "a".into(),
            cell("g", rect(300, 300, 160, 64), rect(24, 48, 160, 64)),
        );
        assert_eq!(stabilize(&d, l.clone(), &prev).layout, l);
    }

    #[test]
    fn a_resized_container_is_kept_and_grows_to_fit() {
        let d = diagram(vec![node("a", Some("g"))], &[]);
        let mut l = Layout::default();
        l.groups.insert("g".into(), rect(40, 40, 400, 200));
        l.nodes.insert("a".into(), rect(24, 48, 160, 64));
        let mut prev = Previous::default();
        let mut g = cell("1", rect(80, 40, 120, 80), rect(40, 40, 400, 200));
        g.group = true;
        prev.cells.insert("g".into(), g);
        let s = stabilize(&d, l.clone(), &prev);
        let r = s.layout.groups["g"];
        assert_eq!((r.x, r.y), (80, 40));
        assert_eq!((r.w, r.h), (208, 136));
        assert_stable(&d, l, &prev);
    }
}
