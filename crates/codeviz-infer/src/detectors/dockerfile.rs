//! `Dockerfile`: marks a directory as deployable, plus `EXPOSE` ports and the base image.

use codeviz_core::facts::Span;
use codeviz_core::repo::Language;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::{Signal, SignalKind};

use super::node::dir_name;
use super::{Detector, dir_scope, unit_detail};

pub struct DockerfileDetector;

impl Detector for DockerfileDetector {
    fn name(&self) -> &'static str {
        "dockerfile"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        for f in index.files_where(|f| f.language == Some(Language::Dockerfile)) {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            let dir = f.dir();
            let scope = dir_scope(dir);
            out.push(
                Signal::new(
                    SignalKind::Unit,
                    dir_name(dir, &index.name),
                    Span::line(&f.path, 1),
                )
                .detail(unit_detail::DOCKERFILE)
                .scope(&scope)
                .confidence(0.7),
            );
            // The last FROM is the runtime stage.
            let mut base: Option<(String, u32)> = None;
            for (i, raw) in text.lines().enumerate() {
                let line = i as u32 + 1;
                let l = raw.trim();
                let upper = l.to_uppercase();
                if upper.starts_with("FROM ") {
                    let img = l[5..]
                        .split_whitespace()
                        .find(|w| !w.starts_with("--"))
                        .unwrap_or("")
                        .to_string();
                    if !img.is_empty() {
                        base = Some((img, line));
                    }
                } else if upper.starts_with("EXPOSE ") {
                    for p in l[7..].split_whitespace() {
                        out.push(
                            Signal::new(SignalKind::Port, p, Span::line(&f.path, line))
                                .scope(&scope),
                        );
                    }
                }
            }
            if let Some((img, line)) = base {
                out.push(
                    Signal::new(SignalKind::Image, img, Span::line(&f.path, line))
                        .detail("base")
                        .scope(&scope),
                );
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
    fn multi_stage() {
        let (_d, idx) = repo(&[(
            "api/Dockerfile",
            "FROM --platform=linux/amd64 node:20 AS build\nRUN npm ci\nFROM node:20-alpine\nEXPOSE 3000 9229\n",
        )]);
        let s = DockerfileDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit api [dockerfile] @api/Dockerfile:1",
                "port 3000 @api/Dockerfile:4",
                "port 9229 @api/Dockerfile:4",
                "image node:20-alpine [base] @api/Dockerfile:3",
            ]
        );
    }
}
