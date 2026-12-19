//! Replays recorded responses from a JSON file: `--provider replay:<file>`.
//!
//! The file holds one response, or an array of responses served in order
//! (the last one repeats). For tests and CI: no network, no key.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use serde_json::Value;

use crate::provider::{LlmError, LlmProvider, StructuredRequest};

pub struct ReplayProvider {
    name: String,
    responses: Vec<Value>,
    next: AtomicUsize,
}

impl ReplayProvider {
    pub fn from_file(path: impl Into<PathBuf>) -> Result<Self, LlmError> {
        let path = path.into();
        let text = std::fs::read_to_string(&path).map_err(|e| {
            LlmError::Config(format!("cannot read replay file {}: {e}", path.display()))
        })?;
        let value: Value = serde_json::from_str(&text).map_err(|e| {
            LlmError::Config(format!("replay file {} is not JSON: {e}", path.display()))
        })?;
        let responses = match value {
            Value::Array(items) if !items.is_empty() => items,
            Value::Array(_) => {
                return Err(LlmError::Config(format!(
                    "replay file {} is an empty array",
                    path.display()
                )));
            }
            other => vec![other],
        };
        let file = path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(ReplayProvider {
            name: format!("replay:{file}"),
            responses,
            next: AtomicUsize::new(0),
        })
    }

    /// Calls served so far.
    pub fn calls(&self) -> usize {
        self.next.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl LlmProvider for ReplayProvider {
    fn name(&self) -> &str {
        &self.name
    }

    async fn complete_structured(&self, _req: StructuredRequest) -> Result<Value, LlmError> {
        let i = self.next.fetch_add(1, Ordering::SeqCst);
        let r = self
            .responses
            .get(i.min(self.responses.len() - 1))
            .cloned()
            .unwrap_or(Value::Null);
        // A recorded error: {"error": "..."}.
        if let Some(e) = r.get("error").and_then(Value::as_str) {
            return Err(LlmError::Unavailable(e.to_string()));
        }
        Ok(r)
    }
}
