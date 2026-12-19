//! codeviz-llm: the LLM layer. Providers (Anthropic, OpenAI-compatible,
//! Ollama, host), versioned prompts, context compression, structured-output
//! schemas, and the response-cached synthesizer.
//!
//! The model only ever returns Graph IR JSON; validation, layout and
//! rendering stay in deterministic code.

pub mod anthropic;
pub mod context;
pub mod host;
pub mod ollama;
pub mod openai;
pub mod prompts;
pub mod provider;
pub mod replay;
mod retry;
pub mod schema;
pub mod select;
pub mod synth;

pub use provider::{LlmError, LlmProvider, Message, Role, StructuredRequest};
pub use select::{ProviderKind, ProviderSpec, Selection, Source, select};
pub use synth::LlmSynthesizer;

/// Block on an Ollama reachability probe (for [`select`]).
pub fn ollama_reachable(host: &str) -> bool {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map(|rt| rt.block_on(ollama::reachable(host)))
        .unwrap_or(false)
}
