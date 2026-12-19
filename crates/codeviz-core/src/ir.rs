//! Graph IR: the only structure the synthesis step (LLM or deterministic) produces.
//!
//! The IR carries no coordinates and no XML. Layout and rendering happen later in
//! deterministic Rust code.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::facts::FactId;

/// Maximum label length allowed by validation.
pub const MAX_LABEL_LEN: usize = 40;

/// The two diagram families codeviz draws.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DiagramKind {
    System,
    Workflow,
}

impl DiagramKind {
    pub fn as_str(self) -> &'static str {
        match self {
            DiagramKind::System => "system",
            DiagramKind::Workflow => "workflow",
        }
    }
}

/// A complete diagram in Graph IR form.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Diagram {
    pub kind: DiagramKind,
    pub title: String,
    /// Containers: deployable unit, bounded context, or a lane/actor.
    #[serde(default)]
    pub groups: Vec<Group>,
    pub nodes: Vec<Node>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    /// Assumptions and deliberate omissions, shown on the legend page.
    #[serde(default)]
    pub notes: Vec<String>,
    /// Optional: ambiguities that change the diagram. Triggers the clarify step.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
}

/// A container drawn as a draw.io swimlane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Group {
    /// Stable slug, e.g. "grp-backend".
    pub id: String,
    pub label: String,
    pub kind: GroupKind,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum GroupKind {
    /// A deployable unit or deployment boundary (e.g. a docker-compose project).
    Deployment,
    /// A bounded context or domain.
    Domain,
    /// A workflow swimlane for one actor.
    Lane,
}

/// A box on the diagram.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Node {
    /// Stable slug, e.g. "svc-orders", "db-postgres".
    pub id: String,
    pub label: String,
    pub kind: NodeKind,
    /// Technology badge, e.g. "FastAPI", "Postgres 16".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tech: Option<String>,
    /// Id of the containing group, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Tooltip text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Ids of the facts that justify this node.
    #[serde(default)]
    pub evidence: Vec<FactId>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Service,
    Frontend,
    Database,
    Cache,
    Queue,
    ExternalApi,
    Actor,
    Screen,
    Action,
    Decision,
    Start,
    End,
    Job,
}

impl NodeKind {
    pub const ALL: [NodeKind; 13] = [
        NodeKind::Actor,
        NodeKind::Frontend,
        NodeKind::Service,
        NodeKind::Job,
        NodeKind::Queue,
        NodeKind::Database,
        NodeKind::Cache,
        NodeKind::ExternalApi,
        NodeKind::Screen,
        NodeKind::Action,
        NodeKind::Decision,
        NodeKind::Start,
        NodeKind::End,
    ];

    /// The snake_case name used in styles and attributes.
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Service => "service",
            NodeKind::Frontend => "frontend",
            NodeKind::Database => "database",
            NodeKind::Cache => "cache",
            NodeKind::Queue => "queue",
            NodeKind::ExternalApi => "external_api",
            NodeKind::Actor => "actor",
            NodeKind::Screen => "screen",
            NodeKind::Action => "action",
            NodeKind::Decision => "decision",
            NodeKind::Start => "start",
            NodeKind::End => "end",
            NodeKind::Job => "job",
        }
    }

    /// Human-readable name for the legend.
    pub fn display_name(self) -> &'static str {
        match self {
            NodeKind::Service => "Service",
            NodeKind::Frontend => "Frontend",
            NodeKind::Database => "Database",
            NodeKind::Cache => "Cache",
            NodeKind::Queue => "Queue / topic",
            NodeKind::ExternalApi => "External API",
            NodeKind::Actor => "Actor",
            NodeKind::Screen => "Screen",
            NodeKind::Action => "Action",
            NodeKind::Decision => "Decision",
            NodeKind::Start => "Start",
            NodeKind::End => "End",
            NodeKind::Job => "Job / worker",
        }
    }

    /// Data stores and external APIs must appear in system diagrams.
    pub fn is_store_or_external(self) -> bool {
        matches!(
            self,
            NodeKind::Database | NodeKind::Cache | NodeKind::Queue | NodeKind::ExternalApi
        )
    }
}

/// A connection between two nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Edge {
    pub id: String,
    pub from: String,
    pub to: String,
    /// e.g. "REST POST /orders", "publishes order.created".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub kind: EdgeKind,
    /// Ids of supporting facts. Empty means the edge is drawn dashed and marked inferred.
    #[serde(default)]
    pub evidence: Vec<FactId>,
}

impl Edge {
    pub fn is_inferred(&self) -> bool {
        self.evidence.is_empty()
    }
}

/// How an edge behaves. Serialized with an internal `"type"` tag, e.g.
/// `{"type": "branch", "condition": "valid"}`.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EdgeKind {
    Sync,
    Async,
    Data,
    Navigation,
    Branch { condition: String },
}

impl EdgeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            EdgeKind::Sync => "sync",
            EdgeKind::Async => "async",
            EdgeKind::Data => "data",
            EdgeKind::Navigation => "navigation",
            EdgeKind::Branch { .. } => "branch",
        }
    }
}

/// A clarifying question. Shared by the CLI, MCP and (later) the web UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Question {
    pub id: String,
    pub text: String,
    pub kind: QuestionKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Default answer: an option index for choices, a string for text, a bool for confirm.
    pub default: AnswerValue,
    /// `file:line` references shown under the question.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    SingleChoice,
    MultiChoice,
    Text,
    Confirm,
}

/// An answer to a [`Question`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum AnswerValue {
    Bool(bool),
    Index(u32),
    Indices(Vec<u32>),
    Text(String),
}

impl Question {
    /// Human-readable rendering of an answer, e.g. the chosen option text.
    pub fn describe_answer(&self, answer: &AnswerValue) -> String {
        let option = |i: u32| {
            self.options
                .get(i as usize)
                .cloned()
                .unwrap_or_else(|| format!("option {i}"))
        };
        match answer {
            AnswerValue::Bool(b) => if *b { "yes" } else { "no" }.to_string(),
            AnswerValue::Index(i) => option(*i),
            AnswerValue::Indices(is) => {
                is.iter().map(|i| option(*i)).collect::<Vec<_>>().join(", ")
            }
            AnswerValue::Text(t) => t.clone(),
        }
    }
}

/// Where an answer to a clarifying question came from.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AnswerSource {
    /// Saved in `codeviz.toml` or passed with `--answers`.
    Saved,
    /// Given by the user during this run.
    User,
    /// Nobody answered; the question's default was used.
    Default,
}

/// A question together with the answer used for this run. Listed on the legend page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Answered {
    pub id: String,
    pub text: String,
    pub answer: String,
    pub source: AnswerSource,
}

/// JSON schema of [`Diagram`], sent to models as the structured-output contract.
pub fn diagram_json_schema() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(Diagram)).unwrap_or(serde_json::Value::Null)
}

/// Cap a label at [`MAX_LABEL_LEN`] characters, ending with an ellipsis when cut.
pub fn cap_label(label: &str) -> String {
    if label.chars().count() <= MAX_LABEL_LEN {
        return label.to_string();
    }
    let mut out: String = label.chars().take(MAX_LABEL_LEN - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_edge_kind_uses_type_tag() {
        let k = EdgeKind::Branch {
            condition: "valid".into(),
        };
        let v = serde_json::to_value(&k).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"type": "branch", "condition": "valid"})
        );
        let s: EdgeKind = serde_json::from_value(serde_json::json!({"type": "sync"})).unwrap();
        assert_eq!(s, EdgeKind::Sync);
    }

    #[test]
    fn schema_mentions_core_types() {
        let schema = diagram_json_schema().to_string();
        for needle in ["NodeKind", "EdgeKind", "external_api", "condition"] {
            assert!(schema.contains(needle), "schema lacks {needle}");
        }
    }

    #[test]
    fn answer_values_deserialize_untagged() {
        let a: AnswerValue = serde_json::from_str("0").unwrap();
        assert_eq!(a, AnswerValue::Index(0));
        let b: AnswerValue = serde_json::from_str("true").unwrap();
        assert_eq!(b, AnswerValue::Bool(true));
        let c: AnswerValue = serde_json::from_str("[1,2]").unwrap();
        assert_eq!(c, AnswerValue::Indices(vec![1, 2]));
        let d: AnswerValue = serde_json::from_str("\"x\"").unwrap();
        assert_eq!(d, AnswerValue::Text("x".into()));
    }

    #[test]
    fn labels_are_capped() {
        let long = "a".repeat(50);
        let capped = cap_label(&long);
        assert_eq!(capped.chars().count(), MAX_LABEL_LEN);
        assert!(capped.ends_with('…'));
        assert_eq!(cap_label("short"), "short");
    }
}
