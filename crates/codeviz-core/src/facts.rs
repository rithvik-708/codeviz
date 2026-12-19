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
    /// Owner of the fact: `dir:<path>` or `compose:<service>` for stack facts,
    /// `unit:<id>` for code facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub kind: FactKind,
}

/// What a fact says. Stack facts come from manifests and infra files; the
/// other kinds come from the tree-sitter extractors.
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
    /// An HTTP route served by this code. `path` is as written (after joining
    /// same-file prefixes); `pattern` is normalized for matching (`/orders/{}`).
    /// `method` is an uppercase HTTP method, `ANY`, or `PAGE` for a frontend
    /// page (a Next.js page or a React Router route).
    Route {
        method: String,
        path: String,
        pattern: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        handler: Option<String>,
        framework: String,
    },
    /// A router mounted under a prefix (`app.use("/api", r)`, `include_router`,
    /// `.nest`). Resolved across files later.
    Mount {
        prefix: String,
        target: String,
        framework: String,
        /// Import specifier of the mounted router when it comes from another
        /// file (`./routes/orders`, `app.routers.notes`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        module: Option<String>,
    },
    /// A call leaving this unit: HTTP, gRPC or a vendor SDK.
    OutboundCall {
        protocol: String,
        /// URL, path, or service name for SDK calls.
        target: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        method: Option<String>,
        client: String,
    },
    /// A read or write against a data store.
    DataAccess {
        /// Store technology, or `SQL` / an ORM name when the store is not known.
        store: String,
        /// `read` or `write`.
        op: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity: Option<String>,
    },
    /// Producing to or consuming from a topic, queue or task.
    Message {
        system: String,
        topic: String,
        direction: MessageDirection,
    },
    /// Authentication: middleware, guards, OAuth providers, token checks.
    Auth {
        mechanism: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// Moving to another screen: `<Link href>`, `router.push`, `navigate`, `redirect`.
    Navigation { target: String, via: String },
    /// A user event handler: `onSubmit`, `onClick`, `<form action>`.
    UiAction {
        /// `submit`, `click` or `press`.
        event: String,
        /// Visible text of the element (a button's caption).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// The component the element is in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        component: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        handler: Option<String>,
        /// Calls and navigation inside the handler (facts in the same file).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        effects: Vec<FactId>,
        /// Imported functions the handler calls.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        calls: Vec<Callee>,
    },
    /// A UI component: what it renders and what runs when it renders.
    Component {
        name: String,
        /// Components it renders (`module` None: defined in the same file).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        renders: Vec<Callee>,
        /// Calls and navigation when it renders (not in event handlers).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        effects: Vec<FactId>,
        /// Imported functions called when it renders.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        calls: Vec<Callee>,
    },
    /// Code that runs together: a named function with calls, data access or
    /// messages in it, or the handler of a route (`route`).
    Function {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        route: Option<FactId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        effects: Vec<FactId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        calls: Vec<Callee>,
    },
}

/// A function or component used from another place: `name` from `module`.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
pub struct Callee {
    pub name: String,
    /// Import specifier as written (`./api`, `@/lib/api`, `app.services.orders`);
    /// None for something defined in the same file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum MessageDirection {
    Produce,
    Consume,
}

impl FactKind {
    pub fn kind_name(&self) -> String {
        match self {
            FactKind::Stack { signal, .. } => format!("stack.{}", signal.as_str()),
            FactKind::Route { .. } => "route".into(),
            FactKind::Mount { .. } => "mount".into(),
            FactKind::OutboundCall { .. } => "call".into(),
            FactKind::DataAccess { .. } => "data".into(),
            FactKind::Message { .. } => "message".into(),
            FactKind::Auth { .. } => "auth".into(),
            FactKind::Navigation { .. } => "navigation".into(),
            FactKind::UiAction { .. } => "ui_action".into(),
            FactKind::Component { .. } => "component".into(),
            FactKind::Function { .. } => "function".into(),
        }
    }

    /// True for facts found in source code (as opposed to manifests).
    pub fn is_code(&self) -> bool {
        !matches!(self, FactKind::Stack { .. })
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
