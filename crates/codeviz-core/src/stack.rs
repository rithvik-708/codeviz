//! Stack inference types: signals from detectors and the merged `StackProfile`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::facts::{FactId, Span};
use crate::ir::{NodeKind, Question};

/// Below this confidence a signal becomes a clarifying question.
pub const QUESTION_THRESHOLD: f32 = 0.6;

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SignalKind {
    /// A deployable or library unit (manifest package or compose service).
    Unit,
    Language,
    Framework,
    Orm,
    Datastore,
    Cache,
    Queue,
    ExternalService,
    /// A compose `depends_on` entry.
    DependsOn,
    /// A hostname or connection string found in env configuration.
    EnvHost,
    Port,
    Image,
}

impl SignalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SignalKind::Unit => "unit",
            SignalKind::Language => "language",
            SignalKind::Framework => "framework",
            SignalKind::Orm => "orm",
            SignalKind::Datastore => "datastore",
            SignalKind::Cache => "cache",
            SignalKind::Queue => "queue",
            SignalKind::ExternalService => "external_service",
            SignalKind::DependsOn => "depends_on",
            SignalKind::EnvHost => "env_host",
            SignalKind::Port => "port",
            SignalKind::Image => "image",
        }
    }
}

/// One observation from a detector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Signal {
    pub kind: SignalKind,
    /// The technology or name, e.g. "FastAPI", "postgres", "orders".
    pub value: String,
    /// Extra detail, e.g. a build path, a version, an env var name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Unit key: `dir:<path>` for manifests and env files, `compose:<service>` for compose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
    pub confidence: f32,
    pub evidence: Vec<Span>,
}

impl Signal {
    pub fn new(kind: SignalKind, value: impl Into<String>, span: Span) -> Self {
        Signal {
            kind,
            value: value.into(),
            detail: None,
            scope: None,
            confidence: 0.9,
            evidence: vec![span],
        }
    }

    pub fn detail(mut self, d: impl Into<String>) -> Self {
        self.detail = Some(d.into());
        self
    }

    pub fn scope(mut self, s: impl Into<String>) -> Self {
        self.scope = Some(s.into());
        self
    }

    pub fn confidence(mut self, c: f32) -> Self {
        self.confidence = c;
        self
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum UnitKind {
    Service,
    Frontend,
    Worker,
    Gateway,
    /// A non-deployable package. Omitted from depth-1 system diagrams.
    Library,
}

/// A deployable unit (or library package) of the repo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Unit {
    /// Stable slug, unique among units and components.
    pub id: String,
    pub name: String,
    pub kind: UnitKind,
    /// Repo-relative directory, if the unit has source in this repo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub frameworks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ports: Vec<String>,
    /// Compose file that declares this unit, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_file: Option<String>,
    pub evidence: Vec<FactId>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    Database,
    Cache,
    Queue,
    ExternalApi,
}

impl ComponentKind {
    pub fn node_kind(self) -> NodeKind {
        match self {
            ComponentKind::Database => NodeKind::Database,
            ComponentKind::Cache => NodeKind::Cache,
            ComponentKind::Queue => NodeKind::Queue,
            ComponentKind::ExternalApi => NodeKind::ExternalApi,
        }
    }
}

/// Infrastructure a unit talks to: data stores, caches, queues, external APIs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Component {
    pub id: String,
    pub name: String,
    pub kind: ComponentKind,
    /// Technology family, e.g. "PostgreSQL", "Redis", "Stripe".
    pub tech: String,
    /// Version or image tag, if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compose_file: Option<String>,
    pub evidence: Vec<FactId>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LinkVia {
    DependsOn,
    Env,
    Package,
    /// Found in source code by an extractor.
    Code,
}

/// A unit-to-unit or unit-to-component dependency with evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub via: Vec<LinkVia>,
    pub evidence: Vec<FactId>,
    /// Short description from code facts, e.g. "publishes order.created".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Everything the infer stage learned about the repo's stack.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct StackProfile {
    pub units: Vec<Unit>,
    pub components: Vec<Component>,
    pub links: Vec<Link>,
    /// Things the tool decided on its own; shown on the legend page.
    #[serde(default)]
    pub assumptions: Vec<String>,
    #[serde(default)]
    pub questions: Vec<Question>,
    pub signals: Vec<Signal>,
}

impl StackProfile {
    pub fn unit(&self, id: &str) -> Option<&Unit> {
        self.units.iter().find(|u| u.id == id)
    }

    pub fn component(&self, id: &str) -> Option<&Component> {
        self.components.iter().find(|c| c.id == id)
    }
}
