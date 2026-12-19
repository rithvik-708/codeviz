//! [`LlmSynthesizer`]: the core `Synthesizer` backed by an [`LlmProvider`],
//! with a response cache so a re-run with unchanged inputs costs nothing and
//! draws byte-identical output.

use codeviz_core::cache::Cache;
use codeviz_core::error::StageError;
use codeviz_core::ir::DiagramKind;
use codeviz_core::synth::{Proposal, Repair, SynthContext, Synthesizer};

use crate::context;
use crate::prompts;
use crate::provider::{LlmProvider, Message, StructuredRequest};
use crate::schema;

/// Cache namespace for model responses.
pub const CACHE_NAMESPACE: &str = "llm";
/// Room for adaptive thinking plus a 40-node diagram.
pub const MAX_TOKENS: u32 = 32_000;

pub struct LlmSynthesizer {
    provider: Box<dyn LlmProvider>,
    cache: Option<Cache>,
    runtime: tokio::runtime::Runtime,
}

impl LlmSynthesizer {
    /// `cache` None disables the response cache (`--no-cache`).
    pub fn new(provider: Box<dyn LlmProvider>, cache: Option<Cache>) -> Result<Self, StageError> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| StageError::new("synthesize", format!("cannot start a runtime: {e}")))?;
        Ok(LlmSynthesizer {
            provider,
            cache,
            runtime,
        })
    }
}

/// The exact request sent for a context and optional repair turn.
///
/// The repair turn is one user message holding the context, the rejected
/// output and the errors, not a replayed assistant turn: some models tie
/// their (unreturned) reasoning to their own turns, and a single message
/// works the same on every provider.
pub fn build_request(ctx: &SynthContext<'_>, repair: Option<&Repair<'_>>) -> StructuredRequest {
    let mut text = context::build(ctx);
    if let Some(r) = repair {
        text.push_str("\n## Your previous output\n```json\n");
        text.push_str(&serde_json::to_string(r.previous).unwrap_or_default());
        text.push_str("\n```\n\n");
        text.push_str(&prompts::repair(r.errors));
    }
    StructuredRequest {
        system: prompts::for_kind(ctx.kind).1.to_string(),
        messages: vec![Message::user(text)],
        json_schema: schema::diagram_schema(),
        max_tokens: MAX_TOKENS,
    }
}

/// Cache key: prompt version and text, provider and model, and the request
/// (context, answers, focus, depth, repair turn and schema).
pub fn cache_key(provider: &str, kind: DiagramKind, req: &StructuredRequest) -> String {
    let body = serde_json::to_string(req).unwrap_or_default();
    Cache::key(&[
        prompts::for_kind(kind).0,
        &prompts::fingerprint(kind),
        provider,
        &body,
    ])
}

impl Synthesizer for LlmSynthesizer {
    fn name(&self) -> String {
        self.provider.name().to_string()
    }

    fn propose(
        &self,
        ctx: &SynthContext<'_>,
        repair: Option<&Repair<'_>>,
    ) -> Result<Proposal, StageError> {
        let req = build_request(ctx, repair);
        let key = cache_key(self.provider.name(), ctx.kind, &req);
        if let Some(value) = self
            .cache
            .as_ref()
            .and_then(|c| c.get::<serde_json::Value>(CACHE_NAMESPACE, &key))
        {
            return Ok(Proposal {
                value,
                cached: true,
            });
        }
        let value = self
            .runtime
            .block_on(self.provider.complete_structured(req))
            .map_err(|e| StageError::new("synthesize", e.to_string()))?;
        if let Some(c) = &self.cache {
            // A failed cache write only costs a model call next time.
            let _ = c.put(CACHE_NAMESPACE, &key, &value);
        }
        Ok(Proposal {
            value,
            cached: false,
        })
    }

    fn discard(&self, ctx: &SynthContext<'_>, repair: Option<&Repair<'_>>) {
        if let Some(c) = &self.cache {
            let key = cache_key(self.provider.name(), ctx.kind, &build_request(ctx, repair));
            let _ = c.remove(CACHE_NAMESPACE, &key);
        }
    }
}
