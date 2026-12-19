//! Interpreting one env var: connection strings, hosts, API keys.

use codeviz_core::facts::Span;
use codeviz_core::stack::{Signal, SignalKind};

use crate::catalog;

/// A host found in a value, with its scheme if it had one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostRef {
    pub scheme: Option<String>,
    pub host: String,
}

impl HostRef {
    /// Encoded as the signal value: `scheme://host` or `host`.
    pub fn encode(&self) -> String {
        match &self.scheme {
            Some(s) => format!("{s}://{}", self.host),
            None => self.host.clone(),
        }
    }

    pub fn decode(value: &str) -> HostRef {
        match value.split_once("://") {
            Some((s, h)) => HostRef {
                scheme: Some(s.to_string()),
                host: h.to_string(),
            },
            None => HostRef {
                scheme: None,
                host: value.to_string(),
            },
        }
    }
}

fn valid_host(h: &str) -> bool {
    !h.is_empty()
        && !h.contains('$')
        && !h.contains('{')
        && h.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
        && h.chars().any(|c| c.is_ascii_alphabetic())
}

/// Parse a host out of a URL or a `host:port[,host:port]` value.
pub fn parse_host(var: &str, value: &str) -> Option<HostRef> {
    let value = value.trim().trim_matches(['"', '\'']);
    if let Some((scheme, rest)) = value.split_once("://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let hostport = authority.rsplit('@').next().unwrap_or(authority);
        let first = hostport.split(',').next().unwrap_or(hostport);
        let host = first.split(':').next().unwrap_or(first).to_lowercase();
        if !valid_host(&host) || scheme.is_empty() {
            return None;
        }
        return Some(HostRef {
            scheme: Some(scheme.to_lowercase()),
            host,
        });
    }
    let v = var.to_uppercase();
    let hostish = [
        "_HOST",
        "_HOSTNAME",
        "_ADDR",
        "_ADDRESS",
        "_BROKERS",
        "_BROKER",
        "_SERVERS",
        "_SERVER",
    ];
    if hostish.iter().any(|s| v.ends_with(s)) {
        let first = value.split(',').next().unwrap_or(value);
        let host = first.split(':').next().unwrap_or(first).to_lowercase();
        if valid_host(&host) {
            return Some(HostRef { scheme: None, host });
        }
    }
    None
}

/// External service named by an API-key-like variable, with confidence.
pub fn key_service(var: &str) -> Option<(String, f32)> {
    let v = var.to_uppercase();
    let suffixes = [
        "_API_KEY",
        "_SECRET_KEY",
        "_API_TOKEN",
        "_ACCESS_TOKEN",
        "_AUTH_TOKEN",
        "_TOKEN",
        "_KEY",
        "_DSN",
    ];
    let prefix = suffixes.iter().find_map(|s| v.strip_suffix(s))?;
    let head = prefix.split('_').next().unwrap_or(prefix);
    if let Some(name) = catalog::key_prefix_service(head) {
        return Some((name.to_string(), 0.9));
    }
    if v == "AWS_ACCESS_KEY_ID" || v == "AWS_SECRET_ACCESS_KEY" {
        return Some(("AWS".into(), 0.5));
    }
    // Only explicit API-key names count for unknown vendors.
    if !(v.ends_with("_API_KEY") || v.ends_with("_API_TOKEN")) {
        return None;
    }
    if catalog::GENERIC_KEY_PREFIXES.contains(&prefix) || prefix.contains("INTERNAL") {
        return None;
    }
    let pretty = prefix
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            match c.next() {
                Some(f) => f.to_string() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    Some((pretty, 0.5))
}

/// Signals for one `VAR=value` pair.
pub fn interpret(var: &str, value: &str, span: Span, scope: &str) -> Vec<Signal> {
    let mut out = Vec::new();
    if let Some(h) = parse_host(var, value) {
        out.push(
            Signal::new(SignalKind::EnvHost, h.encode(), span.clone())
                .detail(var)
                .scope(scope),
        );
    }
    if let Some((name, conf)) = key_service(var) {
        out.push(
            Signal::new(SignalKind::ExternalService, name, span)
                .detail(var)
                .scope(scope)
                .confidence(conf),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        let h = parse_host("DATABASE_URL", "postgres://u:p@db:5432/app").unwrap();
        assert_eq!(h.encode(), "postgres://db");
        let k = parse_host("KAFKA_BROKERS", "kafka:9092,kafka2:9092").unwrap();
        assert_eq!(k.encode(), "kafka");
        assert_eq!(parse_host("X_URL", "${HOST}/x"), None);
        assert_eq!(parse_host("NAME", "hello"), None);
        assert_eq!(
            parse_host("API", "https://api.stripe.com/v1")
                .unwrap()
                .encode(),
            "https://api.stripe.com"
        );
        assert_eq!(HostRef::decode("redis://cache").host, "cache");
    }

    #[test]
    fn keys() {
        assert_eq!(
            key_service("STRIPE_SECRET_KEY"),
            Some(("Stripe".into(), 0.9))
        );
        assert_eq!(key_service("OPENAI_API_KEY"), Some(("OpenAI".into(), 0.9)));
        assert_eq!(
            key_service("ACME_PAY_API_KEY"),
            Some(("Acme Pay".into(), 0.5))
        );
        assert_eq!(key_service("JWT_SECRET_KEY"), None);
        assert_eq!(key_service("API_KEY"), None);
        assert_eq!(key_service("SOME_KEY"), None);
    }
}
