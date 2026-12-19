//! Host mode: the host agent (Claude Code, Codex) writes the graph itself
//! through MCP (`codeviz_extract`, then `codeviz_render`). There is no model
//! to call from the CLI.

use async_trait::async_trait;

use crate::provider::{LlmError, LlmProvider, StructuredRequest};

#[derive(Debug, Default)]
pub struct HostProvider;

#[async_trait]
impl LlmProvider for HostProvider {
    fn name(&self) -> &str {
        "host"
    }

    async fn complete_structured(
        &self,
        _req: StructuredRequest,
    ) -> Result<serde_json::Value, LlmError> {
        Err(LlmError::Unavailable(
            "host mode works through the MCP server (`codeviz mcp`): the host agent calls codeviz_extract, writes the graph, and passes it to codeviz_render. From the CLI, pick another provider or use --no-llm"
                .into(),
        ))
    }
}
