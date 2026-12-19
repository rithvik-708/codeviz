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

/// Positions for every node and group. Node positions are relative to the
/// node's group when it has one, absolute otherwise (draw.io convention).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Layout {
    pub nodes: BTreeMap<String, Rect>,
    pub groups: BTreeMap<String, Rect>,
}

/// Places boxes and containers. Edges are routed by draw.io itself.
pub trait Layouter: Send + Sync {
    fn name(&self) -> &str;
    fn layout(&self, diagram: &Diagram) -> Result<Layout, StageError>;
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
