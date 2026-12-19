//! Retry transient HTTP failures (rate limits, overload, connection errors).
//! Timeouts are not retried: one already waited ten minutes.

use std::future::Future;
use std::time::Duration;

use crate::provider::LlmError;

const BACKOFF: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(8)];

pub(crate) fn is_transient(e: &LlmError) -> bool {
    match e {
        LlmError::Status { status, .. } => *status == 429 || *status >= 500,
        LlmError::Http { .. } => true,
        _ => false,
    }
}

/// Run `f`, retrying transient failures twice with backoff.
pub(crate) async fn with_retries<F, Fut, T>(mut f: F) -> Result<T, LlmError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, LlmError>>,
{
    let mut attempt = 0;
    loop {
        match f().await {
            Err(e) if is_transient(&e) && attempt < BACKOFF.len() => {
                tokio::time::sleep(BACKOFF[attempt]).await;
                attempt += 1;
            }
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_transient_errors_retry() {
        let s = |status| LlmError::Status {
            provider: "p".into(),
            status,
            body: String::new(),
        };
        assert!(is_transient(&s(429)));
        assert!(is_transient(&s(529)));
        assert!(!is_transient(&s(400)));
        assert!(!is_transient(&s(401)));
        // A timeout already waited ten minutes; do not wait thirty.
        assert!(!is_transient(&LlmError::Timeout {
            provider: "p".into()
        }));
        assert!(!is_transient(&LlmError::Refusal {
            provider: "p".into()
        }));
    }
}
