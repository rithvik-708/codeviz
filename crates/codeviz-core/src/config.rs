//! `codeviz.toml`: optional per-repo configuration.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::ir::AnswerValue;

pub const CONFIG_FILE: &str = "codeviz.toml";
pub const DEFAULT_OUTPUT_DIR: &str = "docs/diagrams";
pub const CACHE_DIR: &str = ".codeviz";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// e.g. "anthropic:claude-sonnet-5-5", "ollama:qwen3", "host".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Output directory, relative to the repo root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_dir: Option<String>,
    /// Extra ignore globs, relative to the repo root.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore: Vec<String>,
    /// Path to a styles TOML file that overrides the built-in presets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub styles: Option<String>,
    /// Saved answers to clarifying questions, keyed by question id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub answers: BTreeMap<String, AnswerValue>,
    /// Node-name overrides: node id or detected name -> label.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub names: BTreeMap<String, String>,
}

impl Config {
    /// Load `codeviz.toml` from the repo root. A missing file gives the defaults.
    pub fn load(root: &Path) -> Result<Config, CoreError> {
        let path = root.join(CONFIG_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
            Err(e) => return Err(CoreError::io(&path, e)),
        };
        toml::from_str(&text).map_err(|e| CoreError::Config {
            path: path.display().to_string(),
            message: e.to_string(),
        })
    }

    pub fn to_toml(&self) -> Result<String, CoreError> {
        toml::to_string_pretty(self).map_err(|e| CoreError::Config {
            path: CONFIG_FILE.to_string(),
            message: e.to_string(),
        })
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf, CoreError> {
        let path = root.join(CONFIG_FILE);
        std::fs::write(&path, self.to_toml()?).map_err(|e| CoreError::io(&path, e))?;
        Ok(path)
    }

    pub fn output_dir(&self) -> &str {
        self.output_dir.as_deref().unwrap_or(DEFAULT_OUTPUT_DIR)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config::load(dir.path()).unwrap();
        assert_eq!(cfg, Config::default());
        assert_eq!(cfg.output_dir(), "docs/diagrams");
    }

    #[test]
    fn round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = Config {
            provider: Some("host".into()),
            ..Config::default()
        };
        cfg.answers
            .insert("primary-db".into(), AnswerValue::Index(1));
        cfg.names.insert("svc-a".into(), "Payments API".into());
        cfg.save(dir.path()).unwrap();
        let back = Config::load(dir.path()).unwrap();
        assert_eq!(back, cfg);
    }

    #[test]
    fn unknown_keys_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(CONFIG_FILE), "nope = 1\n").unwrap();
        assert!(Config::load(dir.path()).is_err());
    }
}
