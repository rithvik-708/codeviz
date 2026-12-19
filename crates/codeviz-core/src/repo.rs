//! The scanned repository: file list, languages, hashes, and candidate unit roots.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    Python,
    TypeScript,
    JavaScript,
    Rust,
    Go,
    Java,
    Kotlin,
    Shell,
    Terraform,
    Yaml,
    Json,
    Toml,
    Xml,
    Dockerfile,
}

impl Language {
    /// Languages with source code (as opposed to config and infra files).
    pub fn is_source(self) -> bool {
        matches!(
            self,
            Language::Python
                | Language::TypeScript
                | Language::JavaScript
                | Language::Rust
                | Language::Go
                | Language::Java
                | Language::Kotlin
        )
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Language::Python => "Python",
            Language::TypeScript => "TypeScript",
            Language::JavaScript => "JavaScript",
            Language::Rust => "Rust",
            Language::Go => "Go",
            Language::Java => "Java",
            Language::Kotlin => "Kotlin",
            Language::Shell => "Shell",
            Language::Terraform => "Terraform",
            Language::Yaml => "YAML",
            Language::Json => "JSON",
            Language::Toml => "TOML",
            Language::Xml => "XML",
            Language::Dockerfile => "Dockerfile",
        }
    }
}

/// One scanned file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FileEntry {
    /// Repo-relative path with forward slashes.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<Language>,
    pub size: u64,
    /// blake3 hex digest of the content. The cache key for every later stage.
    pub hash: String,
}

impl FileEntry {
    pub fn name(&self) -> &str {
        file_name(&self.path)
    }

    pub fn dir(&self) -> &str {
        parent_dir(&self.path)
    }
}

/// A directory that may hold a unit: it has a manifest, or follows the
/// `services/*` / `apps/*` convention.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnitRoot {
    /// Repo-relative directory; empty for the repo root.
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manifests: Vec<String>,
    /// Set when the directory was found by convention (`services/*`, `apps/*`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub convention: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RepoIndex {
    /// Absolute root on this machine. Never serialized, so outputs stay portable.
    #[serde(skip)]
    pub root: PathBuf,
    /// Repo name (root directory name).
    pub name: String,
    /// Files sorted by path.
    pub files: Vec<FileEntry>,
    /// Candidate unit roots sorted by path.
    pub unit_roots: Vec<UnitRoot>,
}

impl RepoIndex {
    pub fn file(&self, rel: &str) -> Option<&FileEntry> {
        self.files
            .binary_search_by(|f| f.path.as_str().cmp(rel))
            .ok()
            .and_then(|i| self.files.get(i))
    }

    /// Files whose base name satisfies `pred`, in path order.
    pub fn files_where<'a>(
        &'a self,
        pred: impl Fn(&FileEntry) -> bool + 'a,
    ) -> impl Iterator<Item = &'a FileEntry> + 'a {
        self.files.iter().filter(move |f| pred(f))
    }

    pub fn abs_path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub fn read_to_string(&self, rel: &str) -> std::io::Result<String> {
        std::fs::read_to_string(self.abs_path(rel))
    }

    /// A single hash over every file path and content hash.
    pub fn fingerprint(&self) -> String {
        let mut h = blake3::Hasher::new();
        for f in &self.files {
            h.update(f.path.as_bytes());
            h.update(&[0]);
            h.update(f.hash.as_bytes());
            h.update(&[0]);
        }
        h.finalize().to_hex().to_string()
    }

    /// Count of source files per language.
    pub fn language_counts(&self) -> std::collections::BTreeMap<Language, usize> {
        let mut out = std::collections::BTreeMap::new();
        for f in &self.files {
            if let Some(l) = f.language {
                *out.entry(l).or_insert(0) += 1;
            }
        }
        out
    }
}

/// Base name of a repo-relative path.
pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Parent directory of a repo-relative path; empty for top-level files.
pub fn parent_dir(path: &str) -> &str {
    match path.rfind('/') {
        Some(i) => &path[..i],
        None => "",
    }
}

/// Join a repo-relative directory and a relative path, resolving `.` and `..`.
/// Returns `None` if the result escapes the repo.
pub fn join_rel(dir: &str, rel: &str) -> Option<String> {
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in rel.split(['/', '\\']) {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    Some(parts.join("/"))
}

/// Convert a path under `root` to a repo-relative forward-slash string.
pub fn rel_path(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_helpers() {
        assert_eq!(file_name("a/b/c.txt"), "c.txt");
        assert_eq!(file_name("c.txt"), "c.txt");
        assert_eq!(parent_dir("a/b/c.txt"), "a/b");
        assert_eq!(parent_dir("c.txt"), "");
        assert_eq!(join_rel("", "./api").as_deref(), Some("api"));
        assert_eq!(
            join_rel("deploy", "../services/api").as_deref(),
            Some("services/api")
        );
        assert_eq!(join_rel("", "."), Some(String::new()));
        assert_eq!(join_rel("", ".."), None);
    }
}
