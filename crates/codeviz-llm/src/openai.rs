//! OpenAI Chat Completions, or any server that speaks the same API (vLLM,
//! LM Studio, llama.cpp, OpenRouter, …), with a JSON-schema response format.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::anthropic::http_client;
use crate::provider::{LlmError, LlmProvider, StructuredRequest, parse_json_text, post_json};
use crate::retry::with_retries;

/// Used when no model is given. Override with `--model openai:<model>`.
pub const DEFAULT_MODEL: &str = "gpt-5";
const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";

pub struct OpenAiProvider {
    name: String,
    model: String,
    base_url: String,
    api_key: Option<String>,
    client: reqwest::Client,
}

impl OpenAiProvider {
    /// Key from `OPENAI_API_KEY`, base URL from `OPENAI_BASE_URL`, model from
    /// the argument, else `OPENAI_MODEL`. A custom base URL may need no key.
    pub fn from_env(
        model: Option<&str>,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self, LlmError> {
        let base_url = env("OPENAI_BASE_URL")
            .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
            .trim_end_matches('/')
            .to_string();
        let api_key = env("OPENAI_API_KEY");
        if api_key.is_none() && base_url == DEFAULT_BASE_URL {
            return Err(LlmError::Config(
                "the openai provider needs OPENAI_API_KEY (or OPENAI_BASE_URL for a local server)"
                    .into(),
            ));
        }
        let model = model
            .map(str::to_string)
            .or_else(|| env("OPENAI_MODEL"))
            .unwrap_or_else(|| DEFAULT_MODEL.to_string());
        Ok(OpenAiProvider {
            name: format!("openai:{model}"),
            model,
            base_url,
            api_key,
            client: http_client()?,
        })
    }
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
        "max_completion_tokens": req.max_tokens,
        "response_format": {
            "type": "json_schema",
            // Not strict: strict mode demands every property be required.
            "json_schema": {"name": "diagram", "schema": req.json_schema, "strict": false}
        }
    })
}

pub fn parse_response(provider: &str, resp: &Value) -> Result<Value, LlmError> {
    let choice = resp
        .get("choices")
        .and_then(|c| c.get(0))
        .ok_or_else(|| LlmError::Response {
            provider: provider.to_string(),
            message: "no choices".into(),
        })?;
    match choice.get("finish_reason").and_then(Value::as_str) {
        Some("length") => {
            return Err(LlmError::Truncated {
                provider: provider.to_string(),
            });
        }
        Some("content_filter") => {
            return Err(LlmError::Refusal {
                provider: provider.to_string(),
            });
        }
        _ => {}
    }
    let msg = &choice["message"];
    if msg.get("refusal").is_some_and(|r| !r.is_null()) {
        return Err(LlmError::Refusal {
            provider: provider.to_string(),
        });
    }
    let text = msg
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| LlmError::Response {
            provider: provider.to_string(),
            message: "no message content".into(),
        })?;
    parse_json_text(provider, text)
}

#[async_trait]
impl LlmProvider for OpenAiProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn complete_structured(&self, req: StructuredRequest) -> Result<Value, LlmError> {
        let body = build_body(&self.model, &req);
        let url = format!("{}/chat/completions", self.base_url);
        let resp = with_retries(|| {
            let mut rb = self.client.post(&url);
            if let Some(k) = &self.api_key {
                rb = rb.bearer_auth(k);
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

    #[test]
    fn body_and_response() {
        let req = StructuredRequest {
            system: "sys".into(),
            messages: vec![Message::user("ctx")],
            json_schema: json!({"type": "object"}),
            max_tokens: 10,
        };
        let b = build_body("m", &req);
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["messages"][1]["role"], "user");
        assert_eq!(b["response_format"]["type"], "json_schema");
        let r =
            json!({"choices": [{"finish_reason": "stop", "message": {"content": "{\"a\":1}"}}]});
        assert_eq!(parse_response("o", &r).unwrap()["a"], 1);
        let r = json!({"choices": [{"finish_reason": "length", "message": {"content": "{"}}]});
        assert!(matches!(
            parse_response("o", &r),
            Err(LlmError::Truncated { .. })
        ));
    }

    #[test]
    fn key_is_needed_only_for_the_default_url() {
        let none = |_: &str| None;
        assert!(OpenAiProvider::from_env(None, &none).is_err());
        let local = |k: &str| (k == "OPENAI_BASE_URL").then(|| "http://localhost:8000/v1/".into());
        let p = OpenAiProvider::from_env(Some("qwen"), &local).unwrap();
        assert_eq!(p.name(), "openai:qwen");
        assert_eq!(p.base_url, "http://localhost:8000/v1");
    }
}
