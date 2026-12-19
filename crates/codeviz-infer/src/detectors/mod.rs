//! Stack detectors. Each one is a small pure function of the repo index.
//! Files a detector cannot parse are skipped, never fatal.

pub mod cargo;
pub mod compose;
pub mod dockerfile;
pub mod dotenv;
pub mod env;
pub mod gomod;
pub mod jvm;
pub mod k8s;
pub mod node;
pub mod python;
pub mod source;
pub mod terraform;

use codeviz_core::facts::Span;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::{Signal, SignalKind};

use crate::catalog::{self, Eco};

/// A detector turns repo files into signals.
pub trait Detector: Send + Sync {
    fn name(&self) -> &'static str;
    fn detect(&self, index: &RepoIndex) -> Vec<Signal>;
}

/// Unit detail values carried by `SignalKind::Unit` signals.
pub mod unit_detail {
    /// A package with an entrypoint (binary, `main` package, app module).
    pub const APP: &str = "app";
    /// A package without an obvious entrypoint.
    pub const PACKAGE: &str = "package";
    /// A workspace root that only lists members.
    pub const WORKSPACE: &str = "workspace";
    /// A directory with a Dockerfile.
    pub const DOCKERFILE: &str = "dockerfile";
    /// Compose prefixes: `build:<path>` or `image:<image>`.
    pub const BUILD_PREFIX: &str = "build:";
    pub const IMAGE_PREFIX: &str = "image:";
}

pub fn dir_scope(dir: &str) -> String {
    format!("dir:{dir}")
}

/// Signals for one dependency of a package, located at `line`.
pub fn package_signals(eco: Eco, package: &str, file: &str, line: u32, scope: &str) -> Vec<Signal> {
    catalog::lookup(eco, package)
        .into_iter()
        .map(|hit| {
            Signal::new(hit.kind, hit.name, Span::line(file, line))
                .detail(package)
                .scope(scope)
                .confidence(hit.confidence)
        })
        .collect()
}

pub fn language_signal(lang: &str, file: &str, scope: &str) -> Signal {
    Signal::new(SignalKind::Language, lang, Span::line(file, 1)).scope(scope)
}

/// The default detector set.
pub fn default_detectors() -> Vec<Box<dyn Detector>> {
    vec![
        Box::new(node::NodeDetector),
        Box::new(python::PythonDetector),
        Box::new(cargo::CargoDetector),
        Box::new(gomod::GoDetector),
        Box::new(jvm::JvmDetector),
        Box::new(compose::ComposeDetector),
        Box::new(k8s::K8sDetector),
        Box::new(terraform::TerraformDetector),
        Box::new(dockerfile::DockerfileDetector),
        Box::new(dotenv::DotenvDetector),
        Box::new(source::SourceDetector),
    ]
}

#[cfg(test)]
pub(crate) mod testutil {
    use std::path::Path;

    use codeviz_core::repo::RepoIndex;
    use codeviz_core::stack::{Signal, SignalKind};

    /// Build a repo on disk and scan it.
    pub fn repo(files: &[(&str, &str)]) -> (tempfile::TempDir, RepoIndex) {
        let dir = tempfile::tempdir().unwrap();
        for (rel, content) in files {
            let p = dir.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap_or(Path::new("."))).unwrap();
            std::fs::write(p, content).unwrap();
        }
        let idx = codeviz_scan::scan(dir.path(), &[], codeviz_scan::MAX_FILE_SIZE).unwrap();
        (dir, idx)
    }

    /// Compact `kind value @file:line` strings for assertions.
    pub fn brief(signals: &[Signal]) -> Vec<String> {
        signals
            .iter()
            .map(|s| {
                format!(
                    "{} {}{} @{}",
                    s.kind.as_str(),
                    s.value,
                    s.detail
                        .as_deref()
                        .map(|d| format!(" [{d}]"))
                        .unwrap_or_default(),
                    s.evidence
                        .first()
                        .map(|e| e.to_string())
                        .unwrap_or_default()
                )
            })
            .collect()
    }

    pub fn has(signals: &[Signal], kind: SignalKind, value: &str) -> bool {
        signals.iter().any(|s| s.kind == kind && s.value == value)
    }
}
