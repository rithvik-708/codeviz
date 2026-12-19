//! Style presets: built-in defaults from `styles.toml`, optionally overridden.

use std::collections::BTreeMap;

use codeviz_core::ir::{EdgeKind, NodeKind};
use serde::Deserialize;

use crate::DrawioError;

const BUILTIN: &str = include_str!("../styles.toml");

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StylePresets {
    #[serde(default)]
    pub nodes: BTreeMap<String, String>,
    #[serde(default)]
    pub edges: BTreeMap<String, String>,
    #[serde(default)]
    pub other: BTreeMap<String, String>,
}

impl StylePresets {
    /// The presets shipped in `styles.toml`.
    pub fn builtin() -> Result<Self, DrawioError> {
        Self::parse(BUILTIN)
    }

    pub fn parse(text: &str) -> Result<Self, DrawioError> {
        toml::from_str(text).map_err(|e| DrawioError::Styles(e.to_string()))
    }

    /// Built-ins with the keys from `text` laid over them.
    pub fn builtin_with_overrides(text: &str) -> Result<Self, DrawioError> {
        let mut base = Self::builtin()?;
        let over = Self::parse(text)?;
        base.nodes.extend(over.nodes);
        base.edges.extend(over.edges);
        base.other.extend(over.other);
        Ok(base)
    }

    pub fn node(&self, kind: NodeKind) -> &str {
        self.nodes
            .get(kind.as_str())
            .map(String::as_str)
            .unwrap_or("rounded=1;whiteSpace=wrap;html=1;")
    }

    pub fn edge(&self, kind: &EdgeKind, inferred: bool) -> String {
        let get = |k: &str| self.edges.get(k).map(String::as_str).unwrap_or("");
        let mut s = format!("{}{}", get("base"), get(kind.as_str()));
        if inferred {
            s.push_str(get("inferred"));
        }
        s
    }

    pub fn other(&self, key: &str) -> &str {
        self.other.get(key).map(String::as_str).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_covers_every_kind() {
        let s = StylePresets::builtin().unwrap();
        for k in NodeKind::ALL {
            assert!(
                s.nodes.contains_key(k.as_str()),
                "no style for {}",
                k.as_str()
            );
        }
        for k in [
            "base",
            "sync",
            "async",
            "data",
            "navigation",
            "branch",
            "inferred",
        ] {
            assert!(s.edges.contains_key(k), "no edge style {k}");
        }
        assert!(s.node(NodeKind::Database).contains("cylinder3"));
        assert!(s.edge(&EdgeKind::Sync, true).contains("dashed=1"));
        assert!(!s.edge(&EdgeKind::Sync, false).contains("dashed=1"));
    }

    #[test]
    fn overrides_merge() {
        let s =
            StylePresets::builtin_with_overrides("[nodes]\nservice = \"rounded=0;\"\n").unwrap();
        assert_eq!(s.node(NodeKind::Service), "rounded=0;");
        assert!(s.node(NodeKind::Database).contains("cylinder3"));
        assert!(StylePresets::parse("[bogus]\n").is_err());
    }
}
