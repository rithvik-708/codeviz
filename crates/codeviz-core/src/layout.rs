//! Layout result types and the `Layouter` trait. Implementations live in `codeviz-layout`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::StageError;
use crate::ir::Diagram;

/// Grid size in pixels. Every coordinate is a multiple of it.
pub const GRID: i32 = 8;

/// An axis-aligned box in draw.io pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Positions for every node and group, and the route of every edge that has
/// one. Node positions are relative to the node's group when it has one,
/// absolute otherwise (draw.io convention). Routes are absolute.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Layout {
    pub nodes: BTreeMap<String, Rect>,
    pub groups: BTreeMap<String, Rect>,
    /// Edge id to route. An edge without one is left to draw.io's router.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub edges: BTreeMap<String, Route>,
}

/// Where an edge meets a box: `dx` pixels from the box's left side and `dy`
/// from its top, for a box `w` by `h` (draw.io writes `dx / w` as `exitX`).
/// With `perimeter`, draw.io moves the point onto the shape's outline, which
/// is used for shapes that do not fill their box (clouds, ellipses, actors).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Anchor {
    pub dx: i32,
    pub dy: i32,
    pub w: i32,
    pub h: i32,
    pub perimeter: bool,
}

/// An orthogonal edge route: it leaves the source at `exit`, turns at each of
/// `points` (absolute, every two consecutive points share an x or a y), and
/// enters the target at `entry`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Route {
    pub exit: Anchor,
    pub entry: Anchor,
    pub points: Vec<(i32, i32)>,
    /// Where the label sits along the route, in thousandths from -1000 (the
    /// source) to 1000 (the target); draw.io's relative label position.
    pub label: i32,
}

/// Places boxes and containers, and routes edges around the boxes.
pub trait Layouter: Send + Sync {
    fn name(&self) -> &str;
    fn layout(&self, diagram: &Diagram) -> Result<Layout, StageError>;

    /// Route the edges over the final layout (after [`Layouter::stabilize`]),
    /// so boxes the user moved are avoided too. The default routes nothing,
    /// which leaves every edge to draw.io.
    fn route(&self, _diagram: &Diagram, _layout: &Layout) -> BTreeMap<String, Route> {
        BTreeMap::new()
    }

    /// Merge a fresh layout with the file being replaced, so a re-run keeps
    /// what the user moved. The default keeps nothing.
    fn stabilize(&self, _diagram: &Diagram, auto: Layout, _previous: &Previous) -> Stable {
        Stable {
            placed: auto.clone(),
            layout: auto,
        }
    }
}

/// A layout merged with the previous file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stable {
    /// Where each box is drawn.
    pub layout: Layout,
    /// Where codeviz itself would put each box (written as `codeviz_auto_pos`
    /// and `codeviz_auto_size`). A box the user moved keeps its drawn place,
    /// and differs from this, so the next run keeps it too.
    pub placed: Layout,
}

/// The id of the hidden layer that holds cells removed since an earlier run.
pub const REMOVED_LAYER: &str = "codeviz-removed";

/// What a re-run keeps from the `.drawio` file it replaces. Raw XML stays
/// opaque here; the renderer that read it writes it back.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Previous {
    /// Cells codeviz drew on the diagram page (`id` equal to `codeviz_id`).
    pub cells: BTreeMap<String, PrevCell>,
    /// Cells already in the removed layer, in file order.
    pub removed: Vec<RawCell>,
    /// Cells the user added to the diagram page, in file order.
    pub user_cells: Vec<RawCell>,
    /// Pages the user added, raw.
    pub user_pages: Vec<String>,
    /// Problems reading the file.
    pub warnings: Vec<String>,
}

impl Previous {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
            && self.removed.is_empty()
            && self.user_cells.is_empty()
            && self.user_pages.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrevCell {
    pub edge: bool,
    /// `codeviz_kind="group"`.
    pub group: bool,
    pub parent: String,
    /// The drawn geometry (vertices).
    pub rect: Option<Rect>,
    /// Where codeviz put it last time (`codeviz_auto_pos`, `codeviz_auto_size`).
    pub auto_pos: Option<(i32, i32)>,
    pub auto_size: Option<(i32, i32)>,
    pub source: Option<String>,
    pub target: Option<String>,
    /// The cell's `<mxGeometry>` element, raw (edges keep their waypoints).
    pub geometry: Option<String>,
    /// An edge's waypoints as drawn, rounded.
    pub points: Vec<(i32, i32)>,
    /// The waypoints codeviz wrote last time (`codeviz_auto_route`).
    pub auto_route: Vec<(i32, i32)>,
    /// The whole element, raw.
    pub raw: String,
}

impl PrevCell {
    /// The user moved or resized it since codeviz drew it.
    pub fn moved(&self) -> bool {
        let Some(r) = self.rect else {
            return false;
        };
        let pos = self.auto_pos.is_some_and(|(x, y)| (x, y) != (r.x, r.y));
        let size = self.auto_size.is_some_and(|(w, h)| (w, h) != (r.w, r.h));
        pos || size
    }
}

impl PrevCell {
    /// An edge the user bent: its waypoints are not the ones codeviz wrote.
    /// An edge with no waypoints is not bent, so files from before codeviz
    /// routed edges get routes.
    pub fn bent(&self) -> bool {
        self.edge && !self.points.is_empty() && self.points != self.auto_route
    }
}

/// A cell kept as written: its id, the references it makes, and its XML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawCell {
    pub id: String,
    pub parent: Option<String>,
    pub source: Option<String>,
    pub target: Option<String>,
    pub raw: String,
}

/// Round to the nearest multiple of [`GRID`].
pub fn snap(v: i32) -> i32 {
    let r = v.rem_euclid(GRID);
    if r * 2 >= GRID { v - r + GRID } else { v - r }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping() {
        assert_eq!(snap(0), 0);
        assert_eq!(snap(3), 0);
        assert_eq!(snap(4), 8);
        assert_eq!(snap(13), 16);
        assert_eq!(snap(-3), 0);
    }
}
