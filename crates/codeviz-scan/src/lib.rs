//! codeviz-scan: walk a repo (honoring `.gitignore`, `.ignore`, `.codevizignore`),
//! detect languages, hash files, and find candidate unit roots.

use std::collections::BTreeMap;
use std::path::Path;

use codeviz_core::error::StageError;
use codeviz_core::pipeline::Scanner;
use codeviz_core::repo::{
    FileEntry, Language, RepoIndex, UnitRoot, file_name, parent_dir, rel_path,
};
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;
use thiserror::Error;

/// Files larger than this are skipped.
pub const MAX_FILE_SIZE: u64 = 1024 * 1024;

/// Directories that never hold first-party source.
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".codeviz",
    ".hg",
    ".svn",
    "node_modules",
    "vendor",
    "target",
    "dist",
    "build",
    ".venv",
    "venv",
    "__pycache__",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".tox",
    ".mypy_cache",
    ".pytest_cache",
    ".ruff_cache",
    ".gradle",
    ".idea",
    ".vscode",
    "coverage",
    ".terraform",
    ".turbo",
    ".devcontainer",
    "fixtures",
    "__fixtures__",
    "testdata",
    "__mocks__",
    ".cache",
];

/// Lock files and generated files, matched against the base name.
const SKIP_FILES: &[&str] = &[
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lockb",
    "Cargo.lock",
    "poetry.lock",
    "uv.lock",
    "Pipfile.lock",
    "go.sum",
    "Gemfile.lock",
    "composer.lock",
    "gradle.lockfile",
];

const SKIP_GLOBS: &[&str] = &[
    "*.min.js",
    "*.min.css",
    "*.map",
    "*.drawio",
    "*.pb.go",
    "*_pb2.py",
    "*_pb2_grpc.py",
    "*.generated.*",
    "*.lock",
    "*.png",
    "*.jpg",
    "*.jpeg",
    "*.gif",
    "*.ico",
    "*.pdf",
    "*.woff",
    "*.woff2",
    "*.ttf",
    "*.zip",
    "*.gz",
    "*.jar",
    "*.class",
    "*.so",
    "*.dylib",
    "*.dll",
    "*.exe",
];

/// Manifests that mark a unit root.
pub const MANIFESTS: &[&str] = &[
    "package.json",
    "pyproject.toml",
    "requirements.txt",
    "setup.py",
    "Pipfile",
    "Cargo.toml",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
];

/// Directory conventions whose children are candidate units.
const UNIT_CONVENTIONS: &[&str] = &["services", "apps"];

#[derive(Debug, Error)]
pub enum ScanError {
    #[error("{0} is not a directory")]
    NotADirectory(String),
    #[error("invalid ignore glob `{glob}`: {message}")]
    BadGlob { glob: String, message: String },
}

impl From<ScanError> for StageError {
    fn from(e: ScanError) -> Self {
        StageError::new("scan", e.to_string())
    }
}

/// The default filesystem scanner.
#[derive(Debug, Clone, Copy)]
pub struct FsScanner {
    pub max_file_size: u64,
}

impl Default for FsScanner {
    fn default() -> Self {
        FsScanner {
            max_file_size: MAX_FILE_SIZE,
        }
    }
}

impl Scanner for FsScanner {
    fn scan(&self, root: &Path, ignore: &[String]) -> Result<RepoIndex, StageError> {
        Ok(scan(root, ignore, self.max_file_size)?)
    }
}

fn build_globset(patterns: impl IntoIterator<Item = String>) -> Result<GlobSet, ScanError> {
    let mut b = GlobSetBuilder::new();
    for p in patterns {
        let glob = Glob::new(&p).map_err(|e| ScanError::BadGlob {
            glob: p.clone(),
            message: e.to_string(),
        })?;
        b.add(glob);
    }
    b.build().map_err(|e| ScanError::BadGlob {
        glob: "<set>".into(),
        message: e.to_string(),
    })
}

/// Scan `root`. `ignore` holds extra globs relative to the root (e.g. `legacy/**`).
pub fn scan(root: &Path, ignore: &[String], max_file_size: u64) -> Result<RepoIndex, ScanError> {
    if !root.is_dir() {
        return Err(ScanError::NotADirectory(root.display().to_string()));
    }
    let skip_names = build_globset(SKIP_GLOBS.iter().map(|s| s.to_string()))?;
    let user_ignore = build_globset(ignore.iter().cloned())?;

    let walker = WalkBuilder::new(root)
        .hidden(false)
        .git_global(false)
        .git_exclude(false)
        .require_git(false)
        .add_custom_ignore_filename(".codevizignore")
        .filter_entry(|e| {
            let is_dir = e.file_type().is_some_and(|t| t.is_dir());
            !(is_dir
                && e.depth() > 0
                && SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref()))
        })
        .build();

    let mut files = Vec::new();
    for entry in walker {
        // An unreadable entry is skipped, never fatal.
        let Ok(entry) = entry else {
            continue;
        };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Some(rel) = rel_path(root, entry.path()) else {
            continue;
        };
        let name = file_name(&rel);
        if SKIP_FILES.contains(&name)
            || skip_names.is_match(name)
            || user_ignore.is_match(&rel)
            || is_secret_file(name)
        {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.len() > max_file_size {
            continue;
        }
        let Ok(bytes) = std::fs::read(entry.path()) else {
            continue;
        };
        if looks_binary(&bytes) {
            continue;
        }
        let language = detect_language(name, &bytes);
        files.push(FileEntry {
            hash: blake3::hash(&bytes).to_hex().to_string(),
            size: meta.len(),
            language,
            path: rel,
        });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));

    let name = root
        .canonicalize()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "repo".to_string());

    let unit_roots = find_unit_roots(&files);
    Ok(RepoIndex {
        root: root.to_path_buf(),
        name,
        files,
        unit_roots,
    })
}

/// Example env files are safe to read and useful; everything else that looks like
/// an env file or a key may hold secrets and is never read.
pub const EXAMPLE_ENV_FILES: &[&str] = &[
    ".env.example",
    ".env.sample",
    ".env.template",
    ".env.dist",
    ".env.defaults",
    "example.env",
    "sample.env",
];

pub fn is_secret_file(name: &str) -> bool {
    if EXAMPLE_ENV_FILES.contains(&name) {
        return false;
    }
    let lower = name.to_lowercase();
    lower == ".env"
        || lower.starts_with(".env.")
        || lower.ends_with(".env")
        || lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.ends_with(".p12")
        || lower.ends_with(".pfx")
        || lower.starts_with("id_rsa")
        || lower.starts_with("id_ed25519")
}

fn looks_binary(bytes: &[u8]) -> bool {
    bytes.iter().take(8192).any(|b| *b == 0)
}

/// Language from the file name, with a shebang fallback for extensionless files.
pub fn detect_language(name: &str, content: &[u8]) -> Option<Language> {
    if name == "Dockerfile" || name.starts_with("Dockerfile.") || name.ends_with(".dockerfile") {
        return Some(Language::Dockerfile);
    }
    if let Some((_, ext)) = name.rsplit_once('.') {
        let lang = match ext.to_ascii_lowercase().as_str() {
            "py" | "pyi" => Some(Language::Python),
            "ts" | "tsx" | "mts" | "cts" => Some(Language::TypeScript),
            "js" | "jsx" | "mjs" | "cjs" => Some(Language::JavaScript),
            "rs" => Some(Language::Rust),
            "go" => Some(Language::Go),
            "java" => Some(Language::Java),
            "kt" | "kts" => Some(Language::Kotlin),
            "sh" | "bash" | "zsh" => Some(Language::Shell),
            "tf" => Some(Language::Terraform),
            "yml" | "yaml" => Some(Language::Yaml),
            "json" => Some(Language::Json),
            "toml" => Some(Language::Toml),
            "xml" => Some(Language::Xml),
            _ => None,
        };
        if lang.is_some() || !name.starts_with('.') {
            return lang;
        }
    }
    shebang_language(content)
}

fn shebang_language(content: &[u8]) -> Option<Language> {
    let first = content.split(|b| *b == b'\n').next()?;
    let line = std::str::from_utf8(first).ok()?;
    let rest = line.strip_prefix("#!")?;
    let interp = rest
        .split_whitespace()
        .find(|w| !w.ends_with("/env") && !w.starts_with('-'))?;
    let base = interp.rsplit('/').next().unwrap_or(interp);
    if base.starts_with("python") {
        Some(Language::Python)
    } else if base == "node" || base == "deno" || base == "bun" {
        Some(Language::JavaScript)
    } else if matches!(base, "sh" | "bash" | "zsh" | "dash") {
        Some(Language::Shell)
    } else {
        None
    }
}

/// Directories with a manifest, plus `services/*` and `apps/*` children.
pub fn find_unit_roots(files: &[FileEntry]) -> Vec<UnitRoot> {
    let mut roots: BTreeMap<String, UnitRoot> = BTreeMap::new();
    for f in files {
        let name = f.name();
        let dir = f.dir();
        if MANIFESTS.contains(&name) {
            let r = roots.entry(dir.to_string()).or_insert_with(|| UnitRoot {
                path: dir.to_string(),
                manifests: vec![],
                convention: None,
            });
            r.manifests.push(name.to_string());
        }
        let mut parts = dir.split('/');
        if let (Some(top), Some(child)) = (parts.next(), parts.next())
            && UNIT_CONVENTIONS.contains(&top)
        {
            let path = format!("{top}/{child}");
            roots
                .entry(path.clone())
                .or_insert_with(|| UnitRoot {
                    path,
                    manifests: vec![],
                    convention: None,
                })
                .convention = Some(format!("{top}/*"));
        }
    }
    let mut out: Vec<UnitRoot> = roots.into_values().collect();
    for r in &mut out {
        r.manifests.sort();
        r.manifests.dedup();
    }
    out
}

/// Re-exported for detectors that need a file's directory.
pub fn dir_of(path: &str) -> &str {
    parent_dir(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &Path, rel: &str, content: &[u8]) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    #[test]
    fn scans_and_filters() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        write(r, ".gitignore", b"secret/\n");
        write(r, ".codevizignore", b"legacy/\n");
        write(r, "api/main.py", b"print('hi')\n");
        write(r, "api/requirements.txt", b"fastapi\n");
        write(r, "web/package.json", b"{}");
        write(r, "web/package-lock.json", b"{}");
        write(r, "web/node_modules/x/index.js", b"x");
        write(r, "secret/key.py", b"x");
        write(r, "legacy/old.py", b"x");
        write(r, "skipme/a.py", b"x");
        write(r, "bin/tool", b"#!/usr/bin/env python3\nprint(1)\n");
        write(r, "img.dat", b"\x00\x01\x02");
        write(r, "big.txt", &vec![b'a'; 2048]);
        write(r, ".env.example", b"DATABASE_URL=postgres://db/x\n");
        write(r, ".env", b"SECRET=1\n");
        write(r, ".env.production", b"SECRET=1\n");
        write(r, "certs/server.pem", b"-----BEGIN-----\n");
        write(r, "services/billing/handler.go", b"package main\n");

        let idx = scan(r, &["skipme/**".to_string()], 1024).unwrap();
        let paths: Vec<&str> = idx.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                ".codevizignore",
                ".env.example",
                ".gitignore",
                "api/main.py",
                "api/requirements.txt",
                "bin/tool",
                "services/billing/handler.go",
                "web/package.json",
            ]
        );
        assert_eq!(
            idx.file("bin/tool").unwrap().language,
            Some(Language::Python)
        );
        assert_eq!(idx.file("api/main.py").unwrap().hash.len(), 64);

        let roots: Vec<(&str, Vec<String>, Option<String>)> = idx
            .unit_roots
            .iter()
            .map(|u| (u.path.as_str(), u.manifests.clone(), u.convention.clone()))
            .collect();
        assert_eq!(
            roots,
            vec![
                ("api", vec!["requirements.txt".to_string()], None),
                ("services/billing", vec![], Some("services/*".to_string())),
                ("web", vec!["package.json".to_string()], None),
            ]
        );
    }

    #[test]
    fn scanning_is_deterministic() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..20 {
            write(
                dir.path(),
                &format!("m{}/f{i}.rs", i % 3),
                format!("fn f{i}() {{}}").as_bytes(),
            );
        }
        let a = scan(dir.path(), &[], MAX_FILE_SIZE).unwrap();
        let b = scan(dir.path(), &[], MAX_FILE_SIZE).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn language_detection() {
        assert_eq!(
            detect_language("Dockerfile", b""),
            Some(Language::Dockerfile)
        );
        assert_eq!(
            detect_language("Dockerfile.prod", b""),
            Some(Language::Dockerfile)
        );
        assert_eq!(detect_language("a.tsx", b""), Some(Language::TypeScript));
        assert_eq!(
            detect_language("build.gradle.kts", b""),
            Some(Language::Kotlin)
        );
        assert_eq!(
            detect_language("run", b"#!/bin/bash\n"),
            Some(Language::Shell)
        );
        assert_eq!(
            detect_language("serve", b"#!/usr/bin/env node\n"),
            Some(Language::JavaScript)
        );
        assert_eq!(detect_language("README.md", b""), None);
    }

    #[test]
    fn not_a_directory() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("x");
        fs::write(&f, "x").unwrap();
        assert!(matches!(
            scan(&f, &[], MAX_FILE_SIZE),
            Err(ScanError::NotADirectory(_))
        ));
    }
}
