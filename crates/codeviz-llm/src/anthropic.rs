//! Anthropic Messages API, with JSON structured outputs.
//!
//! The schema goes in `output_config.format` rather than a forced tool call:
//! current models (Claude Opus 5.5, Sonnet 5.5) reject a forced `tool_choice`.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::provider::{LlmError, LlmProvider, StructuredRequest, parse_json_text, post_json};
use crate::retry::with_retries;

pub const DEFAULT_MODEL: &str = "claude-opus-5-5";
pub const DEFAULT_SUMMARIZE_MODEL: &str = "claude-haiku-5-5";
pub const API_VERSION: &str = "2026-10-21";
const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// Synthesis is reasoning-heavy; the default on Opus 5.5 is `medium`.
const EFFORT: &str = "high";

/// Models that accept the server-side refusal fallback (`fallbacks: "default"`).
const FALLBACK_MODELS: &[&str] = &[
    "claude-fable-5-2",
    "claude-fable-5-1",
    "claude-opus-5-5",
    "claude-opus-5",
    "claude-sonnet-5-5",
];

#[derive(Debug, Clone)]
enum Auth {
    ApiKey(String),
    Bearer(String),
}

pub struct AnthropicProvider {
    name: String,
    model: String,
    base_url: String,
    auth: Auth,
    client: reqwest::Client,
}

impl AnthropicProvider {
    /// Credentials from `ANTHROPIC_API_KEY` (or `ANTHROPIC_AUTH_TOKEN`), base
    /// URL from `ANTHROPIC_BASE_URL`.
    pub fn from_env(
        model: Option<&str>,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, LlmError> {
        let auth = match (env("ANTHROPIC_API_KEY"), env("ANTHROPIC_AUTH_TOKEN")) {
            (Some(k), _) => Auth::ApiKey(k),
            (None, Some(t)) => Auth::Bearer(t),
            (None, None) => {
                return Err(LlmError::Config(
                    "the anthropic provider needs ANTHROPIC_API_KEY (or ANTHROPIC_AUTH_TOKEN)"
                        .into(),
                ));
            }
        };
        let model = model.unwrap_or(DEFAULT_MODEL).to_string();
        let base_url = env("ANTHROPIC_BASE_URL")
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
            .trim_end_matches('/')
            .to_string();
        Ok(AnthropicProvider {
            name: format!("anthropic:{model}"),
            model,
            base_url,
            auth,
            client: http_client()?,
        })
    }

    fn uses_fallbacks(&self) -> bool {
        self.base_url == DEFAULT_BASE_URL && FALLBACK_MODELS.contains(&self.model.as_str())
    }
}

pub(crate) fn http_client() -> Result<reqwest::Client, LlmError> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(600))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| LlmError::Config(format!("cannot build an HTTP client: {e}")))
}

/// Whether the model takes `output_config.effort` (older Haiku and Sonnet
/// 4.5 reject it).
fn supports_effort(model: &str) -> bool {
    !(model.starts_with("claude-3")
        || model.contains("haiku-4")
        || model.contains("sonnet-4-5")
        || model.contains("sonnet-4-0")
        || model.contains("opus-4-0")
        || model.contains("opus-4-1"))
}

/// The request body.
pub fn build_body(model: &str, req: &StructuredRequest, fallbacks: bool) -> Value {
    let mut output_config = json!({
        "format": {"type": "json_schema", "schema": req.json_schema}
    });
    if supports_effort(model) {
        output_config["effort"] = json!(EFFORT);
    }
    let mut body = json!({
        "model": model,
        "max_tokens": req.max_tokens,
        "system": req.system,
        "messages": req.messages,
        "output_config": output_config,
    });
    if fallbacks {
        body["fallbacks"] = json!("default");
    }
    body
}

/// Pull the JSON answer out of a Messages API response.
pub fn parse_response(provider: &str, resp: &Value) -> Result<Value, LlmError> {
    match resp.get("stop_reason").and_then(Value::as_str) {
        Some("refusal") => {
            return Err(LlmError::Refusal {
                provider: provider.to_string(),
            });
        }
        Some("max_tokens") => {
            return Err(LlmError::Truncated {
                provider: provider.to_string(),
            });
        }
        _ => {}
    }
    // Thinking and fallback blocks may come first; only text blocks hold the answer.
    let text: String = resp
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    if text.trim().is_empty() {
        return Err(LlmError::Response {
            provider: provider.to_string(),
            message: "no text block in the response".into(),
        });
    }
    parse_json_text(provider, &text)
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn complete_structured(&self, req: StructuredRequest) -> Result<Value, LlmError> {
        let fallbacks = self.uses_fallbacks();
        let body = build_body(&self.model, &req, fallbacks);
        let url = format!("{}/v1/messages", self.base_url);
        let resp = with_retries(|| {
            let mut rb = self
                .client
                .post(&url)
                .header("anthropic-version", API_VERSION);
            rb = match &self.auth {
                Auth::ApiKey(k) => rb.header("x-api-key", k),
                Auth::Bearer(t) => rb.bearer_auth(t),
            };
            if fallbacks {
                rb = rb.header("anthropic-beta", FALLBACK_BETA);
            }
            post_json(&self.name, rb, &body)
        })
        .await?;
        parse_response(&self.name, &resp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Message;

    fn req() -> StructuredRequest {
        StructuredRequest {
            system: "sys".into(),
            messages: vec![Message::user("ctx")],
            json_schema: json!({"type": "object", "additionalProperties": false}),
            max_tokens: 100,
        }
    }

    #[test]
    fn body_uses_structured_outputs_not_tools() {
        let b = build_body("claude-opus-5-5", &req(), true);
        assert_eq!(b["output_config"]["format"]["type"], "json_schema");
        assert_eq!(b["output_config"]["effort"], "high");
        assert_eq!(b["fallbacks"], "default");
        assert_eq!(b["messages"][0]["role"], "user");
        for absent in ["tools", "tool_choice", "temperature", "thinking"] {
            assert!(b.get(absent).is_none(), "{absent} must not be sent");
        }
        let old = build_body("claude-haiku-4-5", &req(), false);
        assert!(old["output_config"].get("effort").is_none());
        assert!(old.get("fallbacks").is_none());
    }

    #[test]
    fn response_text_after_thinking_is_parsed() {
        let r = json!({
            "stop_reason": "end_turn",
            "content": [
                {"type": "thinking", "thinking": ""},
                {"type": "text", "text": "{\"title\": \"x\"}"}
            ]
        });
        assert_eq!(parse_response("a", &r).unwrap()["title"], "x");
    }

    #[test]
    fn refusal_and_truncation_are_errors() {
        let r = json!({"stop_reason": "refusal", "content": []});
        assert!(matches!(
            parse_response("a", &r),
            Err(LlmError::Refusal { .. })
        ));
        let r = json!({"stop_reason": "max_tokens", "content": [{"type": "text", "text": "{"}]});
        assert!(matches!(
            parse_response("a", &r),
            Err(LlmError::Truncated { .. })
        ));
        let r = json!({"stop_reason": "end_turn", "content": []});
        assert!(parse_response("a", &r).is_err());
    }

    #[test]
    fn missing_key_is_a_config_error() {
        let none = |_: &str| None;
        assert!(matches!(
            AnthropicProvider::from_env(None, &none),
            Err(LlmError::Config(_))
        ));
        let key = |k: &str| (k == "ANTHROPIC_API_KEY").then(|| "k".to_string());
        let p = AnthropicProvider::from_env(None, &key).unwrap();
        assert_eq!(p.name(), "anthropic:claude-opus-5-5");
        assert!(p.uses_fallbacks());
    }
}
