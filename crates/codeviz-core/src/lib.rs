//! codeviz-core: Graph IR, facts, stack profile, config, cache, validation, and
//! pipeline orchestration over pluggable stages.
//!
//! Static analysis finds the facts, synthesis groups and names them, and
//! deterministic code draws them.

pub mod cache;
pub mod clarify;
pub mod config;
pub mod enrich;
pub mod error;
pub mod facts;
pub mod fallback;
pub mod host;
pub mod ir;
pub mod layout;
pub mod pipeline;
pub mod repo;
pub mod routes;
pub mod stack;
pub mod synth;
pub mod util;
pub mod validate;
pub mod workflow;

pub use clarify::{Clarified, Clarifier, RunRecord};
pub use config::Config;
pub use error::{CoreError, StageError};
pub use facts::{Fact, FactId, FactKind, Facts, Span};
pub use ir::{
    AnswerSource, AnswerValue, Answered, Diagram, DiagramKind, Edge, EdgeKind, Group, GroupKind,
    Node, NodeKind, Question, QuestionKind,
};
pub use layout::{Layout, Layouter, Rect};
pub use pipeline::{
    Analysis, FactExtractor, NoExtractor, RenderInput, Renderer, RunConfig, RunResult, RunStatus,
    Scanner, StackInferrer, Stages, analyze, run,
};
pub use repo::{FileEntry, Language, RepoIndex, UnitRoot};
pub use stack::{
    Component, ComponentKind, Link, LinkVia, Signal, SignalKind, StackProfile, Unit, UnitKind,
};
pub use synth::{Proposal, Repair, SynthContext, Synthesizer};
