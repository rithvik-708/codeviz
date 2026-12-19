//! Orthogonal edge routing over a finished layout.
//!
//! Every edge leaves its source from the side facing the target and enters
//! the target from the side facing the source. The edges that share a side
//! of a box are spread along it, ordered by where their other end is, so
//! they do not cross at the box. Between the two sides the route is the
//! cheapest path along free lanes (lines just outside the boxes, and the
//! middles of the gaps between them): length, plus a cost per bend, plus a
//! cost for running along a lane an earlier edge already uses. Boxes and
//! container title bars are obstacles, so no route passes through a box.
//!
//! Only rectangles are used, so boxes the user moved are avoided too. An edge
//! with no free path gets no route and is left to draw.io's own router.
//! Everything is integer arithmetic with fixed tie-breaks: the same layout
//! always gives the same routes.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};

use codeviz_core::ir::{Diagram, Edge, EdgeKind, GroupKind, NodeKind};
use codeviz_core::layout::{Anchor, Layout, Rect, Route};

/// The direction a diagram flows in: system diagrams left to right,
/// workflows top to bottom. An edge leaves through a side across this axis
/// when its ends are apart along it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    LeftToRight,
    TopToBottom,
}

#[derive(Debug, Clone, Copy)]
pub struct Router {
    pub flow: Flow,
    /// Title bar height of a container (`startSize` of the `group` style).
    pub group_header: i32,
    /// Title bar height of a lane (`startSize` of the `lane` style).
    pub lane_header: i32,
}

/// Clearance kept around every box.
const PAD: i32 = 8;
/// Length of the first and last segment, straight out of the box.
const STUB: i32 = 16;
/// Cost of one bend, in pixels of length.
const BEND: i64 = 48;
/// Extra cost per pixel of lane another edge already runs along.
const SHARE: i64 = 3;
/// Room kept between a label and any box.
const LABEL_ROOM: i32 = 4;
/// Lanes closer than this to a container's border do not run along it.
const BORDER: i32 = 12;
/// Larger lane grids are not routed (draw.io routes those edges).
const MAX_CELLS: usize = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// Directions of travel: 0 right, 1 left, 2 down, 3 up.
const DX: [i32; 4] = [1, -1, 0, 0];
const DY: [i32; 4] = [0, 0, 1, -1];

impl Side {
    /// The direction pointing out of the box.
    fn out(self) -> usize {
        match self {
            Side::Right => 0,
            Side::Left => 1,
            Side::Bottom => 2,
            Side::Top => 3,
        }
    }
}

fn opposite(d: usize) -> usize {
    d ^ 1
}

/// Shapes that fill their box can take edges anywhere along a side; others
/// only at the side's middle, where the shape touches its box.
fn spreads(kind: NodeKind, side: Side) -> bool {
    match kind {
        NodeKind::Service
        | NodeKind::Job
        | NodeKind::Frontend
        | NodeKind::Screen
        | NodeKind::Action
        | NodeKind::End => true,
        // Upright cylinders: straight sides left and right.
        NodeKind::Database | NodeKind::Cache => matches!(side, Side::Left | Side::Right),
        // Lying cylinder: straight sides top and bottom.
        NodeKind::Queue => matches!(side, Side::Top | Side::Bottom),
        NodeKind::ExternalApi | NodeKind::Actor | NodeKind::Start | NodeKind::Decision => false,
    }
}

/// Shapes whose outline is inside their box: draw.io moves the end point
/// onto the outline (straight in from the side's middle, so the last segment
/// stays straight).
fn on_perimeter(kind: NodeKind) -> bool {
    matches!(
        kind,
        NodeKind::ExternalApi | NodeKind::Actor | NodeKind::Start | NodeKind::Decision
    )
}

/// Absolute rectangles of the nodes (node rects in `layout` are relative to
/// their container, which is always at the top level).
pub fn absolute(d: &Diagram, layout: &Layout) -> BTreeMap<String, Rect> {
    d.nodes
        .iter()
        .filter_map(|n| {
            let mut r = *layout.nodes.get(&n.id)?;
            if let Some(g) = n.group.as_ref().and_then(|g| layout.groups.get(g)) {
                r.x += g.x;
                r.y += g.y;
            }
            Some((n.id.clone(), r))
        })
        .collect()
}

/// The sides an edge leaves and enters by.
fn sides(s: &Rect, t: &Rect, flow: Flow) -> (Side, Side) {
    let across = if t.x >= s.x + s.w {
        Some((Side::Right, Side::Left))
    } else if t.x + t.w <= s.x {
        Some((Side::Left, Side::Right))
    } else {
        None
    };
    let down = if t.y >= s.y + s.h {
        Some((Side::Bottom, Side::Top))
    } else if t.y + t.h <= s.y {
        Some((Side::Top, Side::Bottom))
    } else {
        None
    };
    match flow {
        Flow::LeftToRight => across.or(down),
        Flow::TopToBottom => down.or(across),
    }
    .unwrap_or((Side::Right, Side::Left))
}

fn center(r: &Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

/// `len * num / den`, rounded.
fn part(len: i32, num: i32, den: i32) -> i32 {
    let (len, num, den) = (i64::from(len), i64::from(num), i64::from(den));
    ((2 * len * num + den) / (2 * den)) as i32
}

/// An edge end on a side of a box: (far end's position along the side, edge id, source end).
type SideEnd<'a> = (i32, &'a str, bool);

/// Label spot preference: (fits, horizontal, segment length, earlier segment, middle first).
type SpotKey = (bool, bool, i32, usize, usize);

/// One end of one edge.
struct End {
    point: (i32, i32),
    stub: (i32, i32),
    side: Side,
    anchor: Anchor,
}

/// Lines a route may run along, and which stretches of them are free.
struct Grid {
    xs: Vec<i32>,
    ys: Vec<i32>,
    /// Point (i, j) is outside every obstacle.
    point: Vec<bool>,
    /// Segment (i, j)–(i + 1, j) is free.
    horiz: Vec<bool>,
    /// Segment (i, j)–(i, j + 1) is free.
    vert: Vec<bool>,
}

impl Grid {
    fn new(xs: Vec<i32>, ys: Vec<i32>, obstacles: &[Rect], borders: &[Rect]) -> Grid {
        let (nx, ny) = (xs.len(), ys.len());
        let mut g = Grid {
            point: vec![true; nx * ny],
            horiz: vec![true; nx * ny],
            vert: vec![true; nx * ny],
            xs,
            ys,
        };
        for o in obstacles {
            // Lines strictly inside the obstacle.
            let ix0 = g.xs.partition_point(|&x| x <= o.x);
            let ix1 = g.xs.partition_point(|&x| x < o.x + o.w);
            let iy0 = g.ys.partition_point(|&y| y <= o.y);
            let iy1 = g.ys.partition_point(|&y| y < o.y + o.h);
            // Segments overlapping the obstacle's open interval.
            let sx0 = g.xs.partition_point(|&x| x <= o.x).saturating_sub(1);
            let sx1 = g.xs.partition_point(|&x| x < o.x + o.w);
            let sy0 = g.ys.partition_point(|&y| y <= o.y).saturating_sub(1);
            let sy1 = g.ys.partition_point(|&y| y < o.y + o.h);
            for j in iy0..iy1 {
                for i in ix0..ix1 {
                    g.point[j * nx + i] = false;
                }
                for i in sx0..sx1.min(nx.saturating_sub(1)) {
                    if g.xs[i] < o.x + o.w && g.xs[i + 1] > o.x {
                        g.horiz[j * nx + i] = false;
                    }
                }
            }
            for i in ix0..ix1 {
                for j in sy0..sy1.min(ny.saturating_sub(1)) {
                    if g.ys[j] < o.y + o.h && g.ys[j + 1] > o.y {
                        g.vert[j * nx + i] = false;
                    }
                }
            }
        }
        // No running along a container border (crossing it is fine).
        for b in borders {
            for (j, &y) in g.ys.iter().enumerate() {
                if (y - b.y).abs() < BORDER || (y - (b.y + b.h)).abs() < BORDER {
                    for i in 0..nx.saturating_sub(1) {
                        if g.xs[i] < b.x + b.w && g.xs[i + 1] > b.x {
                            g.horiz[j * nx + i] = false;
                        }
                    }
                }
            }
            for (i, &x) in g.xs.iter().enumerate() {
                if (x - b.x).abs() < BORDER || (x - (b.x + b.w)).abs() < BORDER {
                    for j in 0..ny.saturating_sub(1) {
                        if g.ys[j] < b.y + b.h && g.ys[j + 1] > b.y {
                            g.vert[j * nx + i] = false;
                        }
                    }
                }
            }
        }
        g
    }

    fn index(&self, p: (i32, i32)) -> Option<(usize, usize)> {
        let i = self.xs.binary_search(&p.0).ok()?;
        let j = self.ys.binary_search(&p.1).ok()?;
        Some((i, j))
    }

    /// The neighbour of (i, j) in direction `d`, if the way there is free,
    /// with the key of the segment crossed.
    fn step(&self, i: usize, j: usize, d: usize) -> Option<(usize, usize, Segment)> {
        let nx = self.xs.len();
        let (ni, nj, seg) = match d {
            0 if i + 1 < nx => (i + 1, j, Segment::H(i, j)),
            1 if i > 0 => (i - 1, j, Segment::H(i - 1, j)),
            2 if j + 1 < self.ys.len() => (i, j + 1, Segment::V(i, j)),
            3 if j > 0 => (i, j - 1, Segment::V(i, j - 1)),
            _ => return None,
        };
        let free = match seg {
            Segment::H(a, b) => self.horiz[b * nx + a],
            Segment::V(a, b) => self.vert[b * nx + a],
        };
        (free && self.point[nj * nx + ni]).then_some((ni, nj, seg))
    }

    fn length(&self, seg: Segment) -> i64 {
        i64::from(match seg {
            Segment::H(i, _) => self.xs[i + 1] - self.xs[i],
            Segment::V(_, j) => self.ys[j + 1] - self.ys[j],
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Segment {
    H(usize, usize),
    V(usize, usize),
}

impl Router {
    /// Routes for the edges of `d` over `layout`, by edge id.
    pub fn route(&self, d: &Diagram, layout: &Layout) -> BTreeMap<String, Route> {
        let rects = absolute(d, layout);
        let kinds: BTreeMap<&str, NodeKind> =
            d.nodes.iter().map(|n| (n.id.as_str(), n.kind)).collect();

        // The edges to route and the sides they use.
        let edges: Vec<(&str, &str, &str, Side, Side)> = d
            .edges
            .iter()
            .filter(|e| e.from != e.to)
            .filter_map(|e| {
                let (s, t) = (rects.get(&e.from)?, rects.get(&e.to)?);
                let (ss, ts) = sides(s, t, self.flow);
                Some((e.id.as_str(), e.from.as_str(), e.to.as_str(), ss, ts))
            })
            .collect();

        // Spread the ends that share a side, ordered along it by the far end.
        // (node, side) -> (position of the far end, edge id, is the source end)
        let mut by_side: BTreeMap<(&str, Side), Vec<SideEnd<'_>>> = BTreeMap::new();
        for &(id, from, to, ss, ts) in &edges {
            let along = |side: Side, other: &str| {
                let c = center(&rects[other]);
                if matches!(side, Side::Left | Side::Right) {
                    c.1
                } else {
                    c.0
                }
            };
            by_side
                .entry((from, ss))
                .or_default()
                .push((along(ss, to), id, true));
            by_side
                .entry((to, ts))
                .or_default()
                .push((along(ts, from), id, false));
        }
        let alone: BTreeMap<(&str, Side), bool> =
            by_side.iter().map(|(&k, v)| (k, v.len() == 1)).collect();
        let mut ends: HashMap<(&str, bool), End> = HashMap::new();
        for ((node, side), mut list) in by_side {
            list.sort();
            let r = rects[node];
            let kind = kinds.get(node).copied().unwrap_or(NodeKind::Service);
            let k = list.len() as i32;
            for (n, &(_, id, src)) in list.iter().enumerate() {
                let (num, den) = if spreads(kind, side) {
                    (n as i32 + 1, k + 1)
                } else {
                    (1, 2)
                };
                let (dx, dy) = match side {
                    Side::Left => (0, part(r.h, num, den)),
                    Side::Right => (r.w, part(r.h, num, den)),
                    Side::Top => (part(r.w, num, den), 0),
                    Side::Bottom => (part(r.w, num, den), r.h),
                };
                let point = (r.x + dx, r.y + dy);
                let o = side.out();
                let stub = (point.0 + DX[o] * STUB, point.1 + DY[o] * STUB);
                let anchor = Anchor {
                    dx,
                    dy,
                    w: r.w,
                    h: r.h,
                    perimeter: on_perimeter(kind),
                };
                ends.insert(
                    (id, src),
                    End {
                        point,
                        stub,
                        side,
                        anchor,
                    },
                );
            }
        }

        // An end alone on its side lines up with the other end when the two
        // sides face each other, so neighbours connect with a straight line.
        for &(id, from, to, ss, ts) in &edges {
            let facing = matches!(
                (ss, ts),
                (Side::Right, Side::Left)
                    | (Side::Left, Side::Right)
                    | (Side::Bottom, Side::Top)
                    | (Side::Top, Side::Bottom)
            );
            if !facing {
                continue;
            }
            for (node, side, src) in [(from, ss, true), (to, ts, false)] {
                let kind = kinds.get(node).copied().unwrap_or(NodeKind::Service);
                if !alone.get(&(node, side)).copied().unwrap_or(false) || !spreads(kind, side) {
                    continue;
                }
                let Some(other) = ends.get(&(id, !src)).map(|e| e.point) else {
                    continue;
                };
                let r = rects[node];
                let Some(end) = ends.get_mut(&(id, src)) else {
                    continue;
                };
                if matches!(side, Side::Left | Side::Right) {
                    if other.1 > r.y + PAD && other.1 < r.y + r.h - PAD {
                        end.anchor.dy = other.1 - r.y;
                        end.point.1 = other.1;
                        end.stub.1 = other.1;
                    }
                } else if other.0 > r.x + PAD && other.0 < r.x + r.w - PAD {
                    end.anchor.dx = other.0 - r.x;
                    end.point.0 = other.0;
                    end.stub.0 = other.0;
                }
                break;
            }
        }

        let Some(grid) = self.grid(d, layout, &rects, ends.values()) else {
            return BTreeMap::new();
        };

        // Short edges first, so they get the straight lanes.
        let mut order: Vec<(i64, &str)> = edges
            .iter()
            .filter_map(|&(id, ..)| {
                let (a, b) = (ends.get(&(id, true))?, ends.get(&(id, false))?);
                let dist = (a.stub.0 - b.stub.0).abs() + (a.stub.1 - b.stub.1).abs();
                Some((i64::from(dist), id))
            })
            .collect();
        order.sort();

        let texts: BTreeMap<&str, String> = d
            .edges
            .iter()
            .map(|e| (e.id.as_str(), edge_text(e)))
            .collect();
        let boxes: Vec<Rect> = rects.values().copied().collect();
        let mut labels: Vec<Rect> = Vec::new();
        let mut used: HashSet<Segment> = HashSet::new();
        let mut out = BTreeMap::new();
        for (_, id) in order {
            let (Some(a), Some(b)) = (ends.get(&(id, true)), ends.get(&(id, false))) else {
                continue;
            };
            let Some(path) = search(&grid, a, b, &used) else {
                continue;
            };
            for w in path.windows(2) {
                if let Some(seg) = segment_between(w[0], w[1]) {
                    used.insert(seg);
                }
            }
            let mut line = vec![a.point];
            line.extend(path.iter().map(|&(i, j)| (grid.xs[i], grid.ys[j])));
            line.push(b.point);
            // Straight runs as one segment each (the path has a point at every lane crossing).
            let points = corners(&line);
            let mut line = vec![a.point];
            line.extend(points.iter().copied());
            line.push(b.point);
            out.insert(
                id.to_string(),
                Route {
                    exit: a.anchor,
                    entry: b.anchor,
                    label: label_at(
                        &line,
                        texts.get(id).map(String::as_str).unwrap_or(""),
                        &boxes,
                        &mut labels,
                    ),
                    points,
                },
            );
        }
        out
    }

    /// The lanes: lines just outside each box, through every stub, in the
    /// middle of the gaps between boxes, and around the whole diagram.
    fn grid<'a>(
        &self,
        d: &Diagram,
        layout: &Layout,
        rects: &BTreeMap<String, Rect>,
        ends: impl Iterator<Item = &'a End>,
    ) -> Option<Grid> {
        let mut xs: Vec<i32> = Vec::new();
        let mut ys: Vec<i32> = Vec::new();
        for r in rects.values() {
            xs.extend([r.x - STUB, r.x + r.w + STUB]);
            ys.extend([r.y - STUB, r.y + r.h + STUB]);
        }
        for e in ends {
            xs.push(e.stub.0);
            ys.push(e.stub.1);
        }
        let mid = |edges: Vec<i32>, out: &mut Vec<i32>| {
            let mut edges = edges;
            edges.sort_unstable();
            edges.dedup();
            for w in edges.windows(2) {
                if w[1] - w[0] >= 2 * STUB + 2 * PAD {
                    out.push((w[0] + w[1]) / 2);
                }
            }
        };
        mid(
            rects.values().flat_map(|r| [r.x, r.x + r.w]).collect(),
            &mut xs,
        );
        mid(
            rects.values().flat_map(|r| [r.y, r.y + r.h]).collect(),
            &mut ys,
        );
        let all = rects.values().chain(layout.groups.values());
        let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for r in all {
            x0 = x0.min(r.x);
            y0 = y0.min(r.y);
            x1 = x1.max(r.x + r.w);
            y1 = y1.max(r.y + r.h);
        }
        if x0 > x1 {
            return None;
        }
        xs.extend([x0 - 2 * STUB, x1 + 2 * STUB]);
        ys.extend([y0 - 2 * STUB, y1 + 2 * STUB]);
        xs.sort_unstable();
        xs.dedup();
        ys.sort_unstable();
        ys.dedup();
        if xs.len().saturating_mul(ys.len()) > MAX_CELLS {
            return None;
        }

        let mut obstacles: Vec<Rect> = rects
            .values()
            .map(|r| Rect {
                x: r.x - PAD,
                y: r.y - PAD,
                w: r.w + 2 * PAD,
                h: r.h + 2 * PAD,
            })
            .collect();
        // Lanes just outside each container.
        for r in layout.groups.values() {
            xs.extend([r.x - STUB, r.x + r.w + STUB]);
            ys.extend([r.y - STUB, r.y + r.h + STUB]);
        }
        xs.sort_unstable();
        xs.dedup();
        ys.sort_unstable();
        ys.dedup();
        let borders: Vec<Rect> = layout.groups.values().copied().collect();
        // Container title bars.
        for g in &d.groups {
            if let Some(r) = layout.groups.get(&g.id) {
                let h = if g.kind == GroupKind::Lane {
                    self.lane_header
                } else {
                    self.group_header
                };
                obstacles.push(Rect { h, ..*r });
            }
        }
        Some(Grid::new(xs, ys, &obstacles, &borders))
    }
}

fn segment_between(a: (usize, usize), b: (usize, usize)) -> Option<Segment> {
    match (a, b) {
        ((i, j), (k, l)) if j == l && k == i + 1 => Some(Segment::H(i, j)),
        ((i, j), (k, l)) if j == l && i == k + 1 => Some(Segment::H(k, j)),
        ((i, j), (k, l)) if i == k && l == j + 1 => Some(Segment::V(i, j)),
        ((i, j), (k, l)) if i == k && j == l + 1 => Some(Segment::V(i, l)),
        _ => None,
    }
}

/// The cheapest lane path from the source stub to the target stub (A* over
/// grid points and directions of travel).
fn search(g: &Grid, a: &End, b: &End, used: &HashSet<Segment>) -> Option<Vec<(usize, usize)>> {
    let start = g.index(a.stub)?;
    let goal = g.index(b.stub)?;
    let nx = g.xs.len();
    if !g.point[start.1 * nx + start.0] || !g.point[goal.1 * nx + goal.0] {
        return None;
    }
    let code = |i: usize, j: usize, d: usize| ((j * nx + i) * 4 + d) as u64;
    let decode = |c: u64| {
        let c = c as usize;
        let d = c % 4;
        let p = c / 4;
        (p % nx, p / nx, d)
    };
    let h = |i: usize, j: usize| {
        i64::from((g.xs[i] - g.xs[goal.0]).abs() + (g.ys[j] - g.ys[goal.1]).abs())
    };
    // The last segment runs into the target.
    let into = opposite(b.side.out());
    const DONE: u64 = u64::MAX;

    let mut best: HashMap<u64, i64> = HashMap::new();
    let mut came: HashMap<u64, u64> = HashMap::new();
    let mut heap = BinaryHeap::new();
    let s = code(start.0, start.1, a.side.out());
    best.insert(s, 0);
    heap.push(Reverse((h(start.0, start.1), 0i64, s)));
    while let Some(Reverse((_, cost, c))) = heap.pop() {
        if c == DONE {
            let mut path = Vec::new();
            let mut cur = came.get(&DONE).copied();
            while let Some(k) = cur {
                let (i, j, _) = decode(k);
                path.push((i, j));
                cur = came.get(&k).copied();
            }
            path.reverse();
            path.dedup();
            return Some(path);
        }
        if best.get(&c).is_some_and(|&b| b < cost) {
            continue;
        }
        let (i, j, d) = decode(c);
        if (i, j) == goal {
            let turn = if d == into {
                0
            } else if d == opposite(into) {
                2 * BEND
            } else {
                BEND
            };
            let total = cost + turn;
            if best.get(&DONE).is_none_or(|&b| total < b) {
                best.insert(DONE, total);
                came.insert(DONE, c);
                heap.push(Reverse((total, total, DONE)));
            }
        }
        for nd in 0..4 {
            if nd == opposite(d) {
                continue;
            }
            let Some((ni, nj, seg)) = g.step(i, j, nd) else {
                continue;
            };
            let len = g.length(seg);
            let mut step = len;
            if used.contains(&seg) {
                step += SHARE * len;
            }
            if nd != d {
                step += BEND;
            }
            let n = code(ni, nj, nd);
            let total = cost + step;
            if best.get(&n).is_none_or(|&b| total < b) {
                best.insert(n, total);
                came.insert(n, c);
                heap.push(Reverse((total + h(ni, nj), total, n)));
            }
        }
    }
    None
}

/// The label the writer puts on an edge.
pub(crate) fn edge_text(e: &Edge) -> String {
    let mut t = e.label.clone().unwrap_or_default();
    if let EdgeKind::Branch { condition } = &e.kind
        && t.is_empty()
    {
        t = condition.clone();
    }
    if e.is_inferred() {
        t = if t.is_empty() {
            "inferred".into()
        } else {
            format!("{t} (inferred)")
        };
    }
    t
}

/// Rough size of an edge label in draw.io's default 11 px font.
pub(crate) fn label_size(text: &str) -> (i32, i32) {
    let longest = text
        .split("<br>")
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0) as i32;
    let lines = text.split("<br>").count() as i32;
    (7 * longest + 8, 16 * lines)
}

/// Where a label goes along a polyline, as draw.io's relative position in
/// thousandths (-1000 at the source, 1000 at the target). Tried in order of
/// preference: the middle of a horizontal segment long enough to hold it,
/// any horizontal segment, then the rest, longest first, also a quarter of
/// the way in from each end. A spot whose label would cover a box or an
/// earlier label is skipped; when every spot does, the first spot clear of
/// boxes is used, then simply the first. The chosen label is added to
/// `placed`.
fn label_at(line: &[(i32, i32)], text: &str, boxes: &[Rect], placed: &mut Vec<Rect>) -> i32 {
    let len = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs() + (a.1 - b.1).abs();
    let total: i32 = line.windows(2).map(|w| len(w[0], w[1])).sum();
    if total == 0 || text.is_empty() {
        return 0;
    }
    let (w, h) = label_size(text);
    // (sort key, distance along the line, label box)
    // (preference, distance along the line, label box)
    let mut spots: Vec<(SpotKey, i32, Rect)> = Vec::new();
    let mut at = 0;
    for (k, seg) in line.windows(2).enumerate() {
        let (a, b) = (seg[0], seg[1]);
        let l = len(a, b);
        let horizontal = a.1 == b.1 && l > 0;
        for (pref, (num, den)) in [(1, 2), (1, 4), (3, 4)].into_iter().enumerate() {
            let d = l * num / den;
            let (sx, sy) = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
            let (cx, cy) = (a.0 + sx * d, a.1 + sy * d);
            let r = Rect {
                x: cx - w / 2,
                y: cy - h / 2,
                w,
                h,
            };
            // Larger is better: fits, horizontal, long, early, middle first.
            let key = (
                horizontal && l >= w,
                horizontal,
                l,
                usize::MAX - k,
                2 - pref,
            );
            spots.push((key, at + d, r));
        }
        at += l;
    }
    spots.sort_by_key(|s| Reverse(s.0));
    let hits = |r: &Rect, list: &[Rect]| list.iter().any(|o| crosses_box(r, o));
    // Labels keep a little room from boxes.
    let near = |r: &Rect| {
        let grown = Rect {
            x: r.x - LABEL_ROOM,
            y: r.y - LABEL_ROOM,
            w: r.w + 2 * LABEL_ROOM,
            h: r.h + 2 * LABEL_ROOM,
        };
        hits(&grown, boxes)
    };
    let pick = spots
        .iter()
        .find(|(_, _, r)| !near(r) && !hits(r, placed))
        .or_else(|| spots.iter().find(|(_, _, r)| !near(r)))
        .or_else(|| spots.first());
    let Some(&(_, mid, r)) = pick else {
        return 0;
    };
    placed.push(r);
    relative(mid, total)
}

/// Distance `mid` along a line of length `total` as draw.io's relative label
/// position in thousandths: 0 → -1000, the middle → 0, the end → 1000.
fn relative(mid: i32, total: i32) -> i32 {
    let (mid, total) = (i64::from(mid), i64::from(total));
    ((4000 * mid + total) / (2 * total) - 1000) as i32
}

/// Two boxes overlap (touching edges do not count).
fn crosses_box(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// The points where a polyline turns (not its two ends).
fn corners(line: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let mut pts: Vec<(i32, i32)> = Vec::new();
    for &p in line {
        if pts.last() != Some(&p) {
            pts.push(p);
        }
    }
    let mut out = Vec::new();
    for w in pts.windows(3) {
        let (a, b, c) = (w[0], w[1], w[2]);
        let straight = (a.0 == b.0 && b.0 == c.0) || (a.1 == b.1 && b.1 == c.1);
        if !straight {
            out.push(b);
        }
    }
    out
}

/// The full polyline of a route over `rects`: exit point, corners, entry point.
pub fn polyline(route: &Route, from: &Rect, to: &Rect) -> Vec<(i32, i32)> {
    let mut v = vec![(from.x + route.exit.dx, from.y + route.exit.dy)];
    v.extend(route.points.iter().copied());
    v.push((to.x + route.entry.dx, to.y + route.entry.dy));
    v
}

/// Problems with the routes of `d` over `layout`: a segment that is not
/// horizontal or vertical, or that passes through a box. Empty when all is
/// well. Used by the tests.
pub fn check(d: &Diagram, layout: &Layout) -> Vec<String> {
    let rects = absolute(d, layout);
    let mut out = Vec::new();
    for e in &d.edges {
        let Some(r) = layout.edges.get(&e.id) else {
            continue;
        };
        let (Some(s), Some(t)) = (rects.get(&e.from), rects.get(&e.to)) else {
            continue;
        };
        let line = polyline(r, s, t);
        for w in line.windows(2) {
            let (a, b) = (w[0], w[1]);
            if a.0 != b.0 && a.1 != b.1 {
                out.push(format!("{}: diagonal segment {a:?}-{b:?}", e.id));
            }
            for (id, o) in &rects {
                if crosses(a, b, o) {
                    out.push(format!("{}: segment {a:?}-{b:?} crosses {id}", e.id));
                }
            }
        }
    }
    out
}

/// An axis-parallel segment passes through the inside of `r`.
fn crosses(a: (i32, i32), b: (i32, i32), r: &Rect) -> bool {
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    x0 < r.x + r.w && x1 > r.x && y0 < r.y + r.h && y1 > r.y
}

#[cfg(test)]
mod tests {
    use super::*;
    use codeviz_core::ir::{DiagramKind, Edge, EdgeKind, Group, Node};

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

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    const ROUTER: Router = Router {
        flow: Flow::LeftToRight,
        group_header: 24,
        lane_header: 32,
    };

    /// Three boxes in a row; the edge from the first to the third must go
    /// around the middle one.
    fn row() -> (Diagram, Layout) {
        let d = Diagram {
            kind: DiagramKind::System,
            title: "t".into(),
            groups: vec![Group {
                id: "g".into(),
                label: "g".into(),
                kind: codeviz_core::ir::GroupKind::Deployment,
            }],
            nodes: vec![
                node("a", NodeKind::Service, Some("g")),
                node("b", NodeKind::Service, Some("g")),
                node("c", NodeKind::Service, Some("g")),
                node("ext", NodeKind::ExternalApi, None),
            ],
            edges: vec![
                edge("a", "b"),
                edge("b", "c"),
                edge("a", "c"),
                edge("a", "ext"),
            ],
            notes: vec![],
            questions: vec![],
        };
        let mut l = Layout::default();
        l.groups.insert("g".into(), rect(40, 40, 640, 112));
        l.nodes.insert("a".into(), rect(24, 48, 160, 64));
        l.nodes.insert("b".into(), rect(232, 48, 160, 64));
        l.nodes.insert("c".into(), rect(440, 48, 160, 64));
        l.nodes.insert("ext".into(), rect(776, 48, 160, 88));
        (d, l)
    }

    #[test]
    fn routes_go_around_boxes_and_are_orthogonal() {
        let (d, mut l) = row();
        l.edges = ROUTER.route(&d, &l);
        assert_eq!(l.edges.len(), 4, "{:?}", l.edges.keys());
        assert_eq!(check(&d, &l), Vec::<String>::new());
        // Neighbours connect straight across, with no bends.
        assert!(l.edges["e-b-c"].points.is_empty());
        // The long edge has to bend around b.
        assert!(!l.edges["e-a-c"].points.is_empty());
    }

    #[test]
    fn ends_on_one_side_are_spread_apart() {
        let (d, mut l) = row();
        l.edges = ROUTER.route(&d, &l);
        let a: Vec<Anchor> = ["e-a-b", "e-a-c", "e-a-ext"]
            .iter()
            .map(|id| l.edges[*id].exit)
            .collect();
        let mut ys: Vec<i32> = a.iter().map(|x| x.dy).collect();
        ys.sort();
        ys.dedup();
        assert_eq!(ys.len(), 3, "{a:?}");
        // A cloud takes edges at the middle of its side only.
        assert_eq!(l.edges["e-a-ext"].entry.dy, 44);
        assert!(l.edges["e-a-ext"].entry.perimeter);
    }

    #[test]
    fn label_positions_span_the_whole_edge() {
        assert_eq!(relative(0, 200), -1000);
        assert_eq!(relative(100, 200), 0);
        assert_eq!(relative(150, 200), 500);
        assert_eq!(relative(200, 200), 1000);
        // A straight edge: the label sits in the middle.
        let mut placed = vec![];
        assert_eq!(label_at(&[(0, 0), (400, 0)], "calls", &[], &mut placed), 0);
        // The long horizontal run is the last segment: past the middle.
        let line = [(0, 0), (0, 40), (400, 40)];
        assert!(label_at(&line, "calls", &[], &mut vec![]) > 0);
        // A label that would cover a box moves off it.
        let b = Rect {
            x: 150,
            y: 30,
            w: 100,
            h: 40,
        };
        let at = label_at(&line, "calls", &[b], &mut vec![]);
        assert_ne!(at, label_at(&line, "calls", &[], &mut vec![]));
    }

    #[test]
    fn deterministic() {
        let (d, l) = row();
        assert_eq!(ROUTER.route(&d, &l), ROUTER.route(&d, &l));
    }

    #[test]
    fn a_box_moved_into_the_way_is_avoided() {
        let (d, mut l) = row();
        // Put ext right below b and route again.
        l.nodes.insert("ext".into(), rect(272, 200, 160, 88));
        l.edges = ROUTER.route(&d, &l);
        assert_eq!(check(&d, &l), Vec::<String>::new());
        assert!(l.edges.contains_key("e-a-ext"));
    }

    #[test]
    fn the_check_finds_a_route_through_a_box() {
        let (d, mut l) = row();
        l.edges.insert(
            "e-a-c".into(),
            Route {
                exit: Anchor {
                    dx: 160,
                    dy: 32,
                    w: 160,
                    h: 64,
                    perimeter: false,
                },
                entry: Anchor {
                    dx: 0,
                    dy: 32,
                    w: 160,
                    h: 64,
                    perimeter: false,
                },
                points: vec![],
                label: 0,
            },
        );
        let problems = check(&d, &l);
        assert!(
            problems.iter().any(|p| p.contains("crosses b")),
            "{problems:?}"
        );
    }
}
