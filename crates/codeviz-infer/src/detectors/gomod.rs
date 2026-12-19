//! `go.mod`.

use codeviz_core::facts::Span;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::{Signal, SignalKind};

use super::{Detector, dir_scope, language_signal, package_signals, unit_detail};
use crate::catalog::Eco;

pub struct GoDetector;

/// A name with the 1-based line it was found on.
pub type Located = (String, u32);

/// Module path and `(module, line)` requirements from go.mod text.
pub fn parse_go_mod(text: &str) -> (Option<Located>, Vec<Located>) {
    let mut module = None;
    let mut reqs = Vec::new();
    let mut in_block = false;
    for (i, raw) in text.lines().enumerate() {
        let line_no = i as u32 + 1;
        let l = raw.split("//").next().unwrap_or("").trim();
        if let Some(m) = l.strip_prefix("module ") {
            module = Some((m.trim().trim_matches('"').to_string(), line_no));
        } else if l.starts_with("require (") || l == "require(" {
            in_block = true;
        } else if in_block && l == ")" {
            in_block = false;
        } else if let Some(r) = l.strip_prefix("require ") {
            if let Some(m) = r.split_whitespace().next() {
                reqs.push((m.to_string(), line_no));
            }
        } else if in_block && let Some(m) = l.split_whitespace().next() {
            reqs.push((m.to_string(), line_no));
        }
    }
    (module, reqs)
}

impl Detector for GoDetector {
    fn name(&self) -> &'static str {
        "go"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        for f in index.files_where(|f| f.name() == "go.mod") {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            let dir = f.dir();
            let scope = dir_scope(dir);
            let (module, reqs) = parse_go_mod(&text);
            let (module, line) = module.unwrap_or_else(|| (index.name.clone(), 1));
            let name = module.rsplit('/').next().unwrap_or(&module).to_string();
            let prefix = if dir.is_empty() {
                String::new()
            } else {
                format!("{dir}/")
            };
            let is_main = index
                .files
                .iter()
                .any(|x| x.path.starts_with(&prefix) && x.name() == "main.go");
            out.push(
                Signal::new(SignalKind::Unit, name, Span::line(&f.path, line))
                    .detail(if is_main {
                        unit_detail::APP
                    } else {
                        unit_detail::PACKAGE
                    })
                    .scope(&scope),
            );
            out.push(language_signal("Go", &f.path, &scope));
            for (m, l) in reqs {
                out.extend(package_signals(Eco::Go, &m, &f.path, l, &scope));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::testutil::{brief, repo};

    #[test]
    fn gin_service() {
        let (_d, idx) = repo(&[
            (
                "go.mod",
                "module github.com/acme/orders\n\ngo 1.23\n\nrequire github.com/gin-gonic/gin v1.10.0\n\nrequire (\n\tgorm.io/gorm v1.25.0 // indirect\n\tgithub.com/jackc/pgx/v5 v5.6.0\n)\n",
            ),
            ("cmd/orders/main.go", "package main\n"),
        ]);
        let s = GoDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit orders [app] @go.mod:1",
                "language Go @go.mod:1",
                "framework Gin [github.com/gin-gonic/gin] @go.mod:5",
                "orm GORM [gorm.io/gorm] @go.mod:8",
                "datastore PostgreSQL [github.com/jackc/pgx/v5] @go.mod:9",
            ]
        );
    }
}
