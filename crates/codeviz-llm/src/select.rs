//! Choose a provider: `--provider`/`--model`, then `codeviz.toml`, then the
//! environment (`ANTHROPIC_API_KEY`, then `OPENAI_API_KEY`, then a reachable
//! Ollama), and finally none (facts-only, with a warning).

use crate::anthropic::AnthropicProvider;
use crate::host::HostProvider;
use crate::ollama::{self, OllamaProvider};
use crate::openai::OpenAiProvider;
use crate::provider::{LlmError, LlmProvider};
use crate::replay::ReplayProvider;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderKind {
    Anthropic,
    OpenAi,
    Ollama,
    Host,
    Replay,
}

impl ProviderKind {
    fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "anthropic" | "claude" => ProviderKind::Anthropic,
            "openai" | "openai-compatible" => ProviderKind::OpenAi,
            "ollama" => ProviderKind::Ollama,
            "host" => ProviderKind::Host,
            "replay" => ProviderKind::Replay,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::OpenAi => "openai",
            ProviderKind::Ollama => "ollama",
            ProviderKind::Host => "host",
            ProviderKind::Replay => "replay",
        }
    }
}

/// A parsed provider spec such as `anthropic:claude-opus-5-5` or `host`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSpec {
    pub kind: ProviderKind,
    /// The model, or for `replay` the file path.
    pub model: Option<String>,
}

impl ProviderSpec {
    pub fn parse(s: &str) -> Result<Self, LlmError> {
        let (kind, model) = match s.split_once(':') {
            Some((k, m)) => (k, Some(m.trim().to_string()).filter(|m| !m.is_empty())),
            None => (s, None),
        };
        let kind = ProviderKind::parse(kind).ok_or_else(|| {
            LlmError::Config(format!(
                "unknown provider `{kind}` in `{s}`; use anthropic, openai, ollama or host"
            ))
        })?;
        if kind == ProviderKind::Replay && model.is_none() {
            return Err(LlmError::Config(
                "replay needs a file: replay:<path>".into(),
            ));
        }
        Ok(ProviderSpec { kind, model })
    }

    /// Combine `--provider` and `--model`. `--model` may carry its own
    /// provider (`openai:gpt-5`); a bare Claude model implies anthropic.
    pub fn from_flags(
        provider: Option<&str>,
        model: Option<&str>,
    ) -> Result<Option<Self>, LlmError> {
        let mut spec = provider.map(Self::parse).transpose()?;
        if let Some(m) = model {
            let from_model = match m.split_once(':') {
                Some((k, _)) if ProviderKind::parse(k).is_some() => Some(Self::parse(m)?),
                _ => None,
            };
            spec = match (spec, from_model) {
                (Some(p), Some(m)) if p.kind != m.kind => {
                    return Err(LlmError::Config(format!(
                        "--provider {} conflicts with --model {}",
                        p.kind.as_str(),
                        m.kind.as_str()
                    )));
                }
                (_, Some(m)) => Some(m),
                (Some(p), None) => Some(ProviderSpec {
                    kind: p.kind,
                    model: Some(m.to_string()),
                }),
                (None, None) if m.starts_with("claude") => Some(ProviderSpec {
                    kind: ProviderKind::Anthropic,
                    model: Some(m.to_string()),
                }),
                (None, None) => {
                    return Err(LlmError::Config(format!(
                        "say which provider serves `{m}`, e.g. --model openai:{m} or --model ollama:{m}"
                    )));
                }
            };
        }
        Ok(spec)
    }

    pub fn build(
        &self,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Box<dyn LlmProvider>, LlmError> {
        let m = self.model.as_deref();
        Ok(match self.kind {
            ProviderKind::Anthropic => Box::new(AnthropicProvider::from_env(m, env)?),
            ProviderKind::OpenAi => Box::new(OpenAiProvider::from_env(m, env)?),
            ProviderKind::Ollama => Box::new(OllamaProvider::from_env(m, env)?),
            ProviderKind::Host => Box::new(HostProvider),
            ProviderKind::Replay => Box::new(ReplayProvider::from_file(m.unwrap_or_default())?),
        })
    }
}

/// Where the chosen provider came from, for messages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Flag,
    Config,
    Env,
}

pub enum Selection {
    Provider {
        provider: Box<dyn LlmProvider>,
        source: Source,
    },
    /// No provider found; draw facts-only.
    None { reason: String },
}

/// Pick a provider. An explicit flag or `codeviz.toml` entry that cannot be
/// built (e.g. a missing key) is an error; auto-detection never is.
///
/// `ollama_up` checks whether an Ollama server answers at the given host.
pub fn select(
    flag: Option<&ProviderSpec>,
    config: Option<&str>,
    env: &dyn Fn(&str) -> Option<String>,
    ollama_up: &dyn Fn(&str) -> bool,
) -> Result<Selection, LlmError> {
    if let Some(spec) = flag {
        return Ok(Selection::Provider {
            provider: spec.build(env)?,
            source: Source::Flag,
        });
    }
    if let Some(c) = config {
        let spec = ProviderSpec::parse(c)?;
        return Ok(Selection::Provider {
            provider: spec.build(env)?,
            source: Source::Config,
        });
    }
    let has = |k: &str| env(k).is_some_and(|v| !v.is_empty());
    let kind = if has("ANTHROPIC_API_KEY") || has("ANTHROPIC_AUTH_TOKEN") {
        Some(ProviderKind::Anthropic)
    } else if has("OPENAI_API_KEY") {
        Some(ProviderKind::OpenAi)
    } else if ollama_up(&ollama::host_from_env(env)) {
        Some(ProviderKind::Ollama)
    } else {
        None
    };
    match kind {
        Some(kind) => Ok(Selection::Provider {
            provider: ProviderSpec { kind, model: None }.build(env)?,
            source: Source::Env,
        }),
        None => Ok(Selection::None {
            reason: "no LLM provider found (set ANTHROPIC_API_KEY or OPENAI_API_KEY, start Ollama, or pass --provider); drew a facts-only diagram. In Claude Code or Codex, use the codeviz MCP tools instead: the agent writes the diagram, with no API key".into(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(sel: Selection) -> String {
        match sel {
            Selection::Provider { provider, .. } => provider.name().to_string(),
            Selection::None { .. } => "none".into(),
        }
    }

    #[test]
    fn specs_parse() {
        let s = ProviderSpec::parse("anthropic:claude-sonnet-5-5").unwrap();
        assert_eq!(s.kind, ProviderKind::Anthropic);
        assert_eq!(s.model.as_deref(), Some("claude-sonnet-5-5"));
        assert_eq!(
            ProviderSpec::parse("host").unwrap().kind,
            ProviderKind::Host
        );
        assert!(ProviderSpec::parse("gemini:x").is_err());
        assert!(ProviderSpec::parse("replay").is_err());
    }

    #[test]
    fn flags_combine() {
        let f = |p, m| ProviderSpec::from_flags(p, m);
        assert_eq!(f(None, None).unwrap(), None);
        let s = f(Some("ollama"), Some("llama3.3")).unwrap().unwrap();
        assert_eq!(
            (s.kind, s.model.as_deref()),
            (ProviderKind::Ollama, Some("llama3.3"))
        );
        let s = f(None, Some("claude-haiku-5-5")).unwrap().unwrap();
        assert_eq!(s.kind, ProviderKind::Anthropic);
        let s = f(None, Some("openai:gpt-5")).unwrap().unwrap();
        assert_eq!(s.kind, ProviderKind::OpenAi);
        assert!(f(Some("ollama"), Some("openai:gpt-5")).is_err());
        assert!(f(None, Some("qwen3")).is_err());
    }

    #[test]
    fn selection_order() {
        let env_of = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(a, _)| *a == k)
                    .map(|(_, v)| v.to_string())
            }
        };
        let up = |_: &str| true;
        let down = |_: &str| false;

        let both = env_of(&[("ANTHROPIC_API_KEY", "a"), ("OPENAI_API_KEY", "o")]);
        assert_eq!(
            name(select(None, None, &both, &down).unwrap()),
            "anthropic:claude-opus-5-5"
        );
        // codeviz.toml beats the environment.
        assert_eq!(
            name(select(None, Some("openai:gpt-5"), &both, &down).unwrap()),
            "openai:gpt-5"
        );
        // A flag beats codeviz.toml.
        let flag = ProviderSpec::parse("anthropic:claude-sonnet-5-5").unwrap();
        assert_eq!(
            name(select(Some(&flag), Some("openai:gpt-5"), &both, &down).unwrap()),
            "anthropic:claude-sonnet-5-5"
        );
        let openai = env_of(&[("OPENAI_API_KEY", "o")]);
        assert_eq!(
            name(select(None, None, &openai, &down).unwrap()),
            "openai:gpt-5"
        );
        let nothing = env_of(&[]);
        assert_eq!(
            name(select(None, None, &nothing, &up).unwrap()),
            "ollama:qwen3"
        );
        assert_eq!(name(select(None, None, &nothing, &down).unwrap()), "none");
        // An explicit choice that cannot work is an error, not a silent fallback.
        let a = ProviderSpec::parse("anthropic").unwrap();
        assert!(select(Some(&a), None, &nothing, &down).is_err());
    }
}
