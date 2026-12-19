//! The embedded `.scm` query files, their header directives, and compilation.
//!
//! Each query file starts with `;;` header lines:
//!
//! - `;; framework: FastAPI` names the framework recorded on route and mount facts.
//! - `;; requires: fastapi | starlette` runs the file only on sources that contain
//!   one of the tokens (a cheap, content-only gate, so caching stays per file).
//! - `;; unit_framework: Next.js` runs it only in units that use the framework.
//! - `;; grammars: tsx | javascript` compiles it only for those grammars (JSX
//!   node types do not exist in the plain TypeScript grammar).
//!
//! Patterns say what they find with `#set!` properties (`fact`, `method`, ...)
//! and fixed capture names; see `engine.rs`.

use std::collections::BTreeMap;

use tree_sitter::Query;

use crate::ExtractError;
use crate::grammar::{Family, Grammar};

/// One query file, as embedded in the binary.
#[derive(Debug, Clone, Copy)]
pub struct QuerySource {
    pub family: Family,
    pub name: &'static str,
    pub source: &'static str,
}

macro_rules! q {
    ($family:ident, $dir:literal, $name:literal) => {
        QuerySource {
            family: Family::$family,
            name: $name,
            source: include_str!(concat!("../queries/", $dir, "/", $name, ".scm")),
        }
    };
}

/// Every query file. Order is the order matches are processed in.
pub const QUERIES: &[QuerySource] = &[
    q!(Python, "python", "fastapi"),
    q!(Python, "python", "flask"),
    q!(Python, "python", "django"),
    q!(Python, "python", "http"),
    q!(Python, "python", "sdk"),
    q!(Python, "python", "data"),
    q!(Python, "python", "messaging"),
    q!(Python, "python", "auth"),
    q!(Js, "js", "express"),
    q!(Js, "js", "fastify"),
    q!(Js, "js", "nest"),
    q!(Js, "js", "nextjs"),
    q!(Js, "js", "react"),
    q!(Js, "js", "react-jsx"),
    q!(Js, "js", "http"),
    q!(Js, "js", "sdk"),
    q!(Js, "js", "data"),
    q!(Js, "js", "messaging"),
    q!(Js, "js", "auth"),
    q!(Js, "js", "navigation"),
    q!(Js, "js", "navigation-jsx"),
    q!(Js, "js", "components"),
    q!(Js, "js", "ui-actions"),
    q!(Rust, "rust", "axum"),
    q!(Rust, "rust", "actix"),
    q!(Rust, "rust", "http"),
    q!(Rust, "rust", "sdk"),
    q!(Rust, "rust", "data"),
    q!(Rust, "rust", "messaging"),
    q!(Rust, "rust", "auth"),
    q!(Go, "go", "gin"),
    q!(Go, "go", "echo"),
    q!(Go, "go", "chi"),
    q!(Go, "go", "fiber"),
    q!(Go, "go", "nethttp"),
    q!(Go, "go", "grpc"),
    q!(Go, "go", "http"),
    q!(Go, "go", "sdk"),
    q!(Go, "go", "data"),
    q!(Go, "go", "messaging"),
    q!(Go, "go", "auth"),
    q!(Java, "java", "spring"),
    q!(Java, "java", "http"),
    q!(Java, "java", "sdk"),
    q!(Java, "java", "data"),
    q!(Java, "java", "messaging"),
    q!(Java, "java", "auth"),
    q!(Kotlin, "kotlin", "spring"),
    q!(Kotlin, "kotlin", "http"),
    q!(Kotlin, "kotlin", "data"),
    q!(Kotlin, "kotlin", "messaging"),
    q!(Kotlin, "kotlin", "auth"),
];

/// Header directives of a query file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Header {
    pub framework: Option<String>,
    pub requires: Vec<String>,
    pub unit_framework: Option<String>,
    pub grammars: Vec<String>,
}

impl Header {
    pub fn parse(source: &str) -> Header {
        let mut h = Header::default();
        for line in source.lines() {
            let Some(rest) = line.trim().strip_prefix(";;") else {
                break;
            };
            let Some((key, value)) = rest.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "framework" => h.framework = Some(value.to_string()),
                "unit_framework" => h.unit_framework = Some(value.to_string()),
                "requires" => h.requires = split_list(value),
                "grammars" => h.grammars = split_list(value),
                _ => {}
            }
        }
        h
    }

    /// Whether the file is compiled for grammar `g`.
    pub fn applies_to(&self, g: Grammar) -> bool {
        self.grammars.is_empty() || self.grammars.iter().any(|x| x == g.name())
    }

    /// Whether the file's text passes the `requires` gate.
    pub fn accepts(&self, text: &str) -> bool {
        self.requires.is_empty() || self.requires.iter().any(|t| text.contains(t.as_str()))
    }
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split('|')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// A query file compiled for one grammar.
#[derive(Debug)]
pub struct Compiled {
    pub name: &'static str,
    pub header: Header,
    pub query: Query,
}

/// All query files, compiled once per grammar.
#[derive(Debug)]
pub struct QuerySet {
    by_grammar: BTreeMap<Grammar, Vec<Compiled>>,
    hash: String,
}

/// Hash of every query source: part of the fact cache key.
pub fn sources_hash() -> String {
    let mut hasher = blake3::Hasher::new();
    for q in QUERIES {
        hasher.update(q.name.as_bytes());
        hasher.update(&[0x1f]);
        hasher.update(q.source.as_bytes());
        hasher.update(&[0x1f]);
    }
    hasher.finalize().to_hex().to_string()
}

/// The query files that apply to grammar `g`, with their headers.
pub fn applicable(g: Grammar) -> impl Iterator<Item = (&'static QuerySource, Header)> {
    QUERIES
        .iter()
        .filter(move |q| q.family == g.family())
        .map(|q| (q, Header::parse(q.source)))
        .filter(move |(_, h)| h.applies_to(g))
}

fn compile_grammar(g: Grammar) -> Result<Vec<Compiled>, ExtractError> {
    applicable(g)
        .map(|(q, header)| {
            let query = Query::new(&g.language(), q.source).map_err(|e| ExtractError::Query {
                file: format!("{}/{}.scm", q.family.name(), q.name),
                grammar: g.name(),
                message: e.to_string(),
            })?;
            Ok(Compiled {
                name: q.name,
                header,
                query,
            })
        })
        .collect()
}

impl QuerySet {
    /// Compile every query file for every grammar.
    pub fn compile() -> Result<QuerySet, ExtractError> {
        QuerySet::compile_only(&Grammar::ALL)
    }

    /// Compile the query files for the given grammars only, one thread per
    /// grammar (query compilation dominates a small run).
    pub fn compile_only(grammars: &[Grammar]) -> Result<QuerySet, ExtractError> {
        let results: Vec<(Grammar, Result<Vec<Compiled>, ExtractError>)> =
            std::thread::scope(|s| {
                let handles: Vec<_> = grammars
                    .iter()
                    .map(|&g| (g, s.spawn(move || compile_grammar(g))))
                    .collect();
                handles
                    .into_iter()
                    .map(|(g, h)| {
                        let r = h.join().unwrap_or_else(|_| {
                            Err(ExtractError::Language(
                                g.name(),
                                "query compilation panicked".into(),
                            ))
                        });
                        (g, r)
                    })
                    .collect()
            });
        let mut by_grammar = BTreeMap::new();
        for (g, r) in results {
            by_grammar.insert(g, r?);
        }
        Ok(QuerySet {
            by_grammar,
            hash: sources_hash(),
        })
    }

    pub fn for_grammar(&self, g: Grammar) -> &[Compiled] {
        self.by_grammar.get(&g).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Hash of every query source: part of the fact cache key.
    pub fn hash(&self) -> &str {
        &self.hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_query_compiles_for_every_grammar_it_is_used_with() {
        // compile() fails with the file and grammar on the first error.
        let set = QuerySet::compile().unwrap();
        for g in Grammar::ALL {
            let n = QUERIES
                .iter()
                .filter(|q| q.family == g.family() && Header::parse(q.source).applies_to(g))
                .count();
            assert_eq!(set.for_grammar(g).len(), n, "{}", g.name());
        }
    }

    #[test]
    fn headers() {
        let h = Header::parse(";; framework: FastAPI\n;; requires: fastapi | starlette\n(x)");
        assert_eq!(h.framework.as_deref(), Some("FastAPI"));
        assert_eq!(h.requires, vec!["fastapi", "starlette"]);
        assert!(h.accepts("from fastapi import APIRouter"));
        assert!(!h.accepts("import flask"));
    }
}
