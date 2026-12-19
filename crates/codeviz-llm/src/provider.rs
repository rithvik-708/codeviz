//! The provider trait and the request every provider receives.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

impl Message {
    pub fn user(content: impl Into<String>) -> Self {
        Message {
            role: Role::User,
            content: content.into(),
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Message {
            role: Role::Assistant,
            content: content.into(),
        }
    }
}

/// One structured-output call: the model must answer with JSON matching
/// `json_schema`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructuredRequest {
    pub system: String,
    pub messages: Vec<Message>,
    /// Already reduced to what structured-output APIs accept
    /// (see [`crate::schema::for_structured_output`]).
    pub json_schema: serde_json::Value,
    pub max_tokens: u32,
}

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("{0}")]
    Config(String),
    #[error("request to {provider} failed: {message}")]
    Http { provider: String, message: String },
    #[error("{provider} returned HTTP {status}: {body}")]
    Status {
        provider: String,
        status: u16,
        body: String,
    },
    #[error("{provider} did not answer within the time limit")]
    Timeout { provider: String },
    #[error("{provider} declined the request (refusal)")]
    Refusal { provider: String },
    #[error("{provider} stopped at the max_tokens limit before finishing the JSON")]
    Truncated { provider: String },
    #[error("{provider} returned an unexpected response: {message}")]
    Response { provider: String, message: String },
    #[error("{0}")]
    Unavailable(String),
}

#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// e.g. "anthropic:claude-opus-5-5". Part of the response cache key.
    fn name(&self) -> &str;
    async fn complete_structured(
        &self,
        req: StructuredRequest,
    ) -> Result<serde_json::Value, LlmError>;
}

/// Parse a model's JSON text, tolerating a Markdown code fence around it.
pub(crate) fn parse_json_text(provider: &str, text: &str) -> Result<serde_json::Value, LlmError> {
    let t = text.trim();
    let t = t
        .strip_prefix("```json")
        .or_else(|| t.strip_prefix("```"))
        .and_then(|s| s.strip_suffix("```"))
        .unwrap_or(t)
        .trim();
    serde_json::from_str(t).map_err(|e| LlmError::Response {
        provider: provider.to_string(),
        message: format!("output is not valid JSON ({e})"),
    })
}

/// Shorten an error body for messages.
pub(crate) fn clip(body: &str) -> String {
    const MAX: usize = 300;
    let body = body.trim();
    if body.chars().count() <= MAX {
        body.to_string()
    } else {
        let mut s: String = body.chars().take(MAX).collect();
        s.push('…');
        s
    }
}

/// POST a JSON body and return the JSON response, mapping failures.
pub(crate) async fn post_json(
    provider: &str,
    req: reqwest::RequestBuilder,
    body: &serde_json::Value,
) -> Result<serde_json::Value, LlmError> {
    let http = |e: reqwest::Error| {
        if e.is_timeout() {
            LlmError::Timeout {
                provider: provider.to_string(),
            }
        } else {
            LlmError::Http {
                provider: provider.to_string(),
                message: e.to_string(),
            }
        }
    };
    let resp = req.json(body).send().await.map_err(http)?;
    let status = resp.status();
    let text = resp.text().await.map_err(http)?;
    if !status.is_success() {
        return Err(LlmError::Status {
            provider: provider.to_string(),
            status: status.as_u16(),
            body: clip(&text),
        });
    }
    serde_json::from_str(&text).map_err(|e| LlmError::Response {
        provider: provider.to_string(),
        message: format!("body is not JSON ({e})"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_text_with_fence_parses() {
        let v = parse_json_text("p", "```json\n{\"a\": 1}\n```").unwrap();
        assert_eq!(v["a"], 1);
        assert!(parse_json_text("p", "not json").is_err());
    }
}
