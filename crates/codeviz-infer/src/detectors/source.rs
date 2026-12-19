//! Units for code that has no manifest: `services/*` and `apps/*` directories,
//! or, when the repo has no manifest or deploy file at all, the repo itself.
//! This keeps `--no-llm` diagrams non-empty for script-style repos.

use std::collections::BTreeMap;

use codeviz_core::facts::Span;
use codeviz_core::repo::{Language, RepoIndex};
use codeviz_core::stack::{Signal, SignalKind};

use super::compose::is_compose_file;
use super::node::dir_name;
use super::{Detector, dir_scope, unit_detail};

pub struct SourceDetector;

/// Signals for a unit at `dir` made of the source files under it.
fn source_unit(index: &RepoIndex, dir: &str, out: &mut Vec<Signal>) {
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    // First file of each source language: the evidence that the language is used.
    let mut first: BTreeMap<Language, &str> = BTreeMap::new();
    for f in &index.files {
        if let Some(l) = f.language.filter(|l| l.is_source())
            && f.path.starts_with(&prefix)
        {
            first.entry(l).or_insert(&f.path);
        }
    }
    let Some((_, anchor)) = first.iter().min_by_key(|(_, p)| **p) else {
        return;
    };
    let scope = dir_scope(dir);
    out.push(
        Signal::new(
            SignalKind::Unit,
            dir_name(dir, &index.name),
            Span::line(*anchor, 1),
        )
        .detail(unit_detail::APP)
        .scope(&scope)
        .confidence(0.6),
    );
    for (lang, path) in first {
        out.push(
            Signal::new(
                SignalKind::Language,
                lang.display_name(),
                Span::line(path, 1),
            )
            .scope(&scope),
        );
    }
}

impl Detector for SourceDetector {
    fn name(&self) -> &'static str {
        "source"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        for r in &index.unit_roots {
            if r.convention.is_some() && r.manifests.is_empty() {
                source_unit(index, &r.path, &mut out);
            }
        }
        let has_deploy_files = index
            .files
            .iter()
            .any(|f| f.language == Some(Language::Dockerfile) || is_compose_file(f.name()));
        if index.unit_roots.is_empty() && !has_deploy_files {
            source_unit(index, "", &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::testutil::{brief, repo};

    #[test]
    fn script_repo_becomes_one_unit() {
        let (_d, idx) = repo(&[
            ("tool/run.py", "print(1)\n"),
            ("lib/util.sh", "echo\n"),
            ("a.py", "x\n"),
        ]);
        let s = SourceDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                format!("unit {} [app] @a.py:1", idx.name),
                "language Python @a.py:1".to_string(),
            ]
        );
    }

    #[test]
    fn convention_dirs_without_manifest() {
        let (_d, idx) = repo(&[
            ("services/billing/handler.go", "package main\n"),
            ("services/users/package.json", "{}"),
        ]);
        let s = SourceDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit billing [app] @services/billing/handler.go:1",
                "language Go @services/billing/handler.go:1",
            ]
        );
    }

    #[test]
    fn manifests_suppress_the_repo_unit() {
        let (_d, idx) = repo(&[("package.json", "{}"), ("index.js", "x\n")]);
        assert!(SourceDetector.detect(&idx).is_empty());
    }
}
