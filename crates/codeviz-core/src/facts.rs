//! Facts: what static analysis found, each with a source location.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::stack::SignalKind;

/// A source location. Paths are repo-relative with forward slashes; lines are 1-based.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub struct Span {
    pub file: String,
    pub line_start: u32,
    pub line_end: u32,
}

impl Span {
    pub fn line(file: impl Into<String>, line: u32) -> Self {
        Span {
            file: file.into(),
            line_start: line,
            line_end: line,
        }
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.line_end > self.line_start {
            write!(f, "{}:{}-{}", self.file, self.line_start, self.line_end)
        } else {
            write!(f, "{}:{}", self.file, self.line_start)
        }
    }
}

/// Content-derived fact identifier, e.g. `f3a91c02d4e7`.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct FactId(pub String);

impl FactId {
    /// Derive an id from the parts that make a fact unique. Same input, same id.
    pub fn derive(parts: &[&str]) -> Self {
        let mut hasher = blake3::Hasher::new();
        for p in parts {
            hasher.update(p.as_bytes());
            hasher.update(&[0x1f]);
        }
        let hex = hasher.finalize().to_hex();
        FactId(format!("f{}", &hex.as_str()[..11]))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One piece of evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Fact {
    pub id: FactId,
    pub span: Span,
    /// Key of the unit the fact belongs to (`dir:<path>` or `compose:<service>`), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub kind: FactKind,
}

/// What a fact says. Phase 1 only produces stack-level facts; code-level facts
/// (routes, calls, data access, messages) are added by the extractors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FactKind {
    /// A stack signal found in a manifest, compose file, Dockerfile or env file.
    Stack {
        signal: SignalKind,
        value: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
}

impl FactKind {
    pub fn kind_name(&self) -> String {
        match self {
            FactKind::Stack { signal, .. } => format!("stack.{}", signal.as_str()),
        }
    }
}

/// All facts of a run, sorted by span then id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Facts {
    pub facts: Vec<Fact>,
}

impl Facts {
    pub fn new(mut facts: Vec<Fact>) -> Self {
        facts.sort_by(|a, b| a.span.cmp(&b.span).then_with(|| a.id.cmp(&b.id)));
        facts.dedup_by(|a, b| a.id == b.id);
        Facts { facts }
    }

    pub fn get(&self, id: &FactId) -> Option<&Fact> {
        self.facts.iter().find(|f| &f.id == id)
    }

    pub fn contains(&self, id: &FactId) -> bool {
        self.get(id).is_some()
    }

    /// Merge another set of facts into this one, keeping the order rules.
    pub fn extend(&mut self, other: Facts) {
        let mut all = std::mem::take(&mut self.facts);
        all.extend(other.facts);
        *self = Facts::new(all);
    }

    pub fn len(&self) -> usize {
        self.facts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.facts.is_empty()
    }

    /// Count facts by kind name, sorted by name.
    pub fn counts(&self) -> std::collections::BTreeMap<String, usize> {
        let mut out = std::collections::BTreeMap::new();
        for f in &self.facts {
            *out.entry(f.kind.kind_name()).or_insert(0) += 1;
        }
        out
    }

    /// Resolve fact ids to `file:line` strings, keeping order and dropping unknown ids.
    pub fn spans_of(&self, ids: &[FactId]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in ids {
            if let Some(f) = self.get(id) {
                let s = f.span.to_string();
                if !out.contains(&s) {
                    out.push(s);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fact_ids_are_content_derived() {
        let a = FactId::derive(&["stack", "a.json", "3"]);
        let b = FactId::derive(&["stack", "a.json", "3"]);
        let c = FactId::derive(&["stack", "a.json", "4"]);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.as_str().len(), 12);
    }

    #[test]
    fn span_display() {
        assert_eq!(Span::line("a/b.py", 7).to_string(), "a/b.py:7");
        let s = Span {
            file: "x".into(),
            line_start: 1,
            line_end: 3,
        };
        assert_eq!(s.to_string(), "x:1-3");
    }
}
