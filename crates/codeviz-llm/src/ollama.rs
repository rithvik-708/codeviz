//! Ollama's chat API with a `format` JSON schema.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::anthropic::http_client;
use crate::provider::{LlmError, LlmProvider, StructuredRequest, parse_json_text, post_json};
use crate::retry::with_retries;

pub const DEFAULT_MODEL: &str = "qwen3";
pub const DEFAULT_HOST: &str = "http://localhost:11434";

pub struct OllamaProvider {
    name: String,
    model: String,
    host: String,
    client: reqwest::Client,
}

/// `OLLAMA_HOST`, with a scheme added when it is a bare `host:port`.
pub fn host_from_env(env: &dyn Fn(&str) -> Option<String>) -> String {
    let h = env("OLLAMA_HOST").unwrap_or_else(|| DEFAULT_HOST.to_string());
    let h = h.trim_end_matches('/');
    if h.starts_with("http://") || h.starts_with("https://") {
        h.to_string()
    } else {
        format!("http://{h}")
    }
}

impl OllamaProvider {
    pub fn from_env(
        model: Option<&str>,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, LlmError> {
        let model = model.unwrap_or(DEFAULT_MODEL).to_string();
        Ok(OllamaProvider {
            name: format!("ollama:{model}"),
            model,
            host: host_from_env(env),
            client: http_client()?,
        })
    }
}

/// Is an Ollama server answering at `host`? Used for provider auto-detection.
pub async fn reachable(host: &str) -> bool {
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_millis(500))
        .build()
    else {
        return false;
    };
    client
        .get(format!("{host}/api/tags"))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

pub fn build_body(model: &str, req: &StructuredRequest) -> Value {
    let mut messages = vec![json!({"role": "system", "content": req.system})];
    messages.extend(
        req.messages
            .iter()
            .map(|m| json!({"role": m.role, "content": m.content})),
    );
    json!({
        "model": model,
        "messages": messages,
        "stream": false,
        "format": req.json_schema,
        "options": {"temperature": 0, "num_predict": req.max_tokens}
    })
}

pub fn parse_response(provider: &str, resp: &Value) -> Result<Value, LlmError> {
    if resp.get("done_reason").and_then(Value::as_str) == Some("length") {
        return Err(LlmError::Truncated {
            provider: provider.to_string(),
        });
    }
    let text = resp
        .pointer("/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| LlmError::Response {
            provider: provider.to_string(),
            message: "no message content".into(),
        })?;
    parse_json_text(provider, text)
}

#[async_trait]
impl LlmProvider for OllamaProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn complete_structured(&self, req: StructuredRequest) -> Result<Value, LlmError> {
        let body = build_body(&self.model, &req);
        let url = format!("{}/api/chat", self.host);
        let resp = with_retries(|| post_json(&self.name, self.client.post(&url), &body)).await?;
        parse_response(&self.name, &resp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Message;

    #[test]
    fn body_response_and_host() {
        let req = StructuredRequest {
            system: "s".into(),
            messages: vec![Message::user("c")],
            json_schema: json!({"type": "object"}),
            max_tokens: 5,
        };
        let b = build_body("qwen3", &req);
        assert_eq!(b["format"]["type"], "object");
        assert_eq!(b["stream"], false);
        let r = json!({"message": {"content": "{\"a\": 2}"}, "done_reason": "stop"});
        assert_eq!(parse_response("o", &r).unwrap()["a"], 2);
        let bare = |_: &str| Some("127.0.0.1:9999".to_string());
        assert_eq!(host_from_env(&bare), "http://127.0.0.1:9999");
        let none = |_: &str| None;
        assert_eq!(host_from_env(&none), DEFAULT_HOST);
    }
}
