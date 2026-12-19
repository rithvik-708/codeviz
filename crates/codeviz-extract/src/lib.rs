//! codeviz-extract: tree-sitter fact extractors.
//!
//! Each language family has `.scm` query files (one per framework or concern)
//! under `queries/`. A generic interpreter (`engine`) turns matches into facts:
//! routes, router mounts, outbound calls, data access, messaging and auth. Every
//! fact has a `file:line` span. Static parsing only: nothing from the analyzed
//! repo is ever executed.
//!
//! Facts are cached per file in `.codeviz/facts/`, keyed by a blake3 hash of the
//! extractor version, the query sources, the grammar, the file path and content,
//! and the set of queries enabled for the file.

pub mod engine;
pub mod grammar;
pub mod nextjs;
pub mod queries;
pub mod structure;
pub mod text;

#[cfg(test)]
mod query_tests;

use codeviz_core::cache::Cache;
use codeviz_core::error::StageError;
use codeviz_core::facts::{Fact, Facts};
use codeviz_core::pipeline::FactExtractor;
use codeviz_core::repo::{FileEntry, RepoIndex};
use codeviz_core::stack::{StackProfile, Unit};
use thiserror::Error;
use tree_sitter::Parser;

use crate::grammar::Grammar;
use crate::queries::{Compiled, QuerySet};

/// Bump when the interpreter's output changes for the same queries.
pub const EXTRACTOR_VERSION: &str = "3";

/// Cache namespace for per-file facts.
pub const CACHE_NAMESPACE: &str = "facts";

#[derive(Debug, Error)]
pub enum ExtractError {
    #[error("query file {file} does not compile for {grammar}: {message}")]
    Query {
        file: String,
        grammar: &'static str,
        message: String,
    },
    #[error("cannot load the {0} grammar: {1}")]
    Language(&'static str, String),
}

/// The tree-sitter fact extractor.
#[derive(Debug, Clone)]
pub struct CodeExtractor {
    cache: Option<Cache>,
    sources_hash: String,
}

/// One file to extract.
struct Job<'a> {
    file: &'a FileEntry,
    grammar: Grammar,
    scope: Option<String>,
    names: Vec<&'static str>,
    key: String,
}

/// Tests, benchmarks, examples and scripts: code that is not part of the
/// running system, so its routes and calls would only add noise.
pub fn is_test_path(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    let dir_hit = path.split('/').rev().skip(1).any(|s| {
        matches!(
            s,
            "test"
                | "tests"
                | "__tests__"
                | "e2e"
                | "cypress"
                | "playwright"
                | "spec"
                | "specs"
                | "benchmarks"
                | "bench"
                | "examples"
                | "example"
                | "scripts"
        )
    });
    dir_hit
        || file.contains(".test.")
        || file.contains(".spec.")
        || file.contains(".stories.")
        || (file.starts_with("test_") && file.ends_with(".py"))
        || file.ends_with("_test.py")
        || file.ends_with("_tests.py")
        || file == "conftest.py"
        || file == "tests.py"
        || file.ends_with("_test.go")
}

/// The deepest unit whose directory contains `path`.
pub fn unit_for<'p>(profile: &'p StackProfile, path: &str) -> Option<&'p Unit> {
    profile
        .units
        .iter()
        .filter(|u| match u.path.as_deref() {
            Some("") => true,
            Some(p) => path.starts_with(p) && path[p.len()..].starts_with('/'),
            None => false,
        })
        .max_by(|a, b| {
            let la = a.path.as_deref().map(str::len);
            let lb = b.path.as_deref().map(str::len);
            // Longest path wins; ties go to the smaller id, for determinism.
            la.cmp(&lb).then_with(|| b.id.cmp(&a.id))
        })
}

impl CodeExtractor {
    /// `cache` is the `.codeviz/` cache, or `None` to always parse.
    pub fn new(cache: Option<Cache>) -> CodeExtractor {
        CodeExtractor {
            cache,
            sources_hash: queries::sources_hash(),
        }
    }

    /// Extract facts from every source file in the index. Cached files are
    /// not parsed, and queries are compiled only for grammars with a miss.
    pub fn extract_all(
        &self,
        index: &RepoIndex,
        profile: &StackProfile,
    ) -> Result<Facts, ExtractError> {
        let jobs: Vec<Job<'_>> = index
            .files
            .iter()
            .filter(|f| !is_test_path(&f.path))
            .filter_map(|f| Some((f, Grammar::for_path(&f.path)?)))
            .map(|(f, g)| self.job(f, g, profile))
            .collect();

        let looked_up: Vec<Result<Vec<Fact>, &Job<'_>>> = par_map(&jobs, |job| {
            self.cache
                .as_ref()
                .and_then(|c| c.get::<Vec<Fact>>(CACHE_NAMESPACE, &job.key))
                .map(|facts| stamp(facts, job))
                .ok_or(job)
        });
        let mut all = Vec::new();
        let mut misses: Vec<&Job<'_>> = Vec::new();
        for r in looked_up {
            match r {
                Ok(facts) => all.extend(facts),
                Err(job) => misses.push(job),
            }
        }

        if !misses.is_empty() {
            let mut grammars: Vec<Grammar> = misses.iter().map(|j| j.grammar).collect();
            grammars.sort();
            grammars.dedup();
            let set = QuerySet::compile_only(&grammars)?;
            let parsed: Vec<Result<Vec<Fact>, ExtractError>> =
                par_chunks(&misses, |part| self.parse_files(index, &set, part));
            for r in parsed {
                all.extend(r?);
            }
        }
        Ok(Facts::new(all))
    }

    fn job<'a>(&self, file: &'a FileEntry, grammar: Grammar, profile: &StackProfile) -> Job<'a> {
        let unit = unit_for(profile, &file.path);
        let names: Vec<&'static str> = queries::applicable(grammar)
            .filter(|(_, h)| match &h.unit_framework {
                None => true,
                Some(fw) => unit.is_some_and(|u| u.frameworks.iter().any(|x| x == fw)),
            })
            .map(|(q, _)| q.name)
            .collect();
        let key = Cache::key(&[
            CACHE_NAMESPACE,
            EXTRACTOR_VERSION,
            grammar.name(),
            &file.path,
            &file.hash,
            &self.sources_hash,
            &names.join(","),
        ]);
        Job {
            file,
            grammar,
            scope: unit.map(|u| format!("unit:{}", u.id)),
            names,
            key,
        }
    }

    fn parse_files(
        &self,
        index: &RepoIndex,
        set: &QuerySet,
        jobs: &[&Job<'_>],
    ) -> Result<Vec<Fact>, ExtractError> {
        let mut parsers: Vec<(Grammar, Parser)> = Vec::new();
        let mut out = Vec::new();
        for job in jobs {
            // A file that vanished or is not UTF-8 since the scan is skipped.
            let Ok(src) = index.read_to_string(&job.file.path) else {
                continue;
            };
            let enabled: Vec<&Compiled> = set
                .for_grammar(job.grammar)
                .iter()
                .filter(|c| job.names.contains(&c.name))
                .collect();
            let parser = parser_for(&mut parsers, job.grammar)?;
            let facts = extract_source(parser, &job.file.path, &src, &enabled);
            if let Some(c) = &self.cache {
                // A cache that cannot be written only costs time.
                let _ = c.put(CACHE_NAMESPACE, &job.key, &facts);
            }
            out.extend(stamp(facts, job));
        }
        Ok(out)
    }
}

/// Facts are cached without a scope (units can change without the file changing).
fn stamp(facts: Vec<Fact>, job: &Job<'_>) -> Vec<Fact> {
    facts
        .into_iter()
        .map(|mut f| {
            f.scope.clone_from(&job.scope);
            f
        })
        .collect()
}

fn threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .clamp(1, 8)
}

/// Run `f` over contiguous chunks of `items` on scoped threads; results in order.
fn par_chunks<'i, T: Sync, R: Send>(items: &'i [T], f: impl Fn(&'i [T]) -> R + Sync) -> Vec<R> {
    let chunk = items.len().div_ceil(threads()).max(1);
    let f = &f;
    std::thread::scope(|s| {
        let handles: Vec<_> = items
            .chunks(chunk)
            .map(|part| s.spawn(move || f(part)))
            .collect();
        handles
            .into_iter()
            // A panic in a worker is a bug: re-raise it rather than lose facts.
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

/// Map `f` over `items` in parallel, keeping order.
fn par_map<'i, T: Sync, R: Send>(items: &'i [T], f: impl Fn(&'i T) -> R + Sync) -> Vec<R> {
    par_chunks(items, |part| part.iter().map(&f).collect::<Vec<R>>())
        .into_iter()
        .flatten()
        .collect()
}

fn parser_for(
    parsers: &mut Vec<(Grammar, Parser)>,
    g: Grammar,
) -> Result<&mut Parser, ExtractError> {
    let i = match parsers.iter().position(|(pg, _)| *pg == g) {
        Some(i) => i,
        None => {
            let mut p = Parser::new();
            p.set_language(&g.language())
                .map_err(|e| ExtractError::Language(g.name(), e.to_string()))?;
            parsers.push((g, p));
            parsers.len() - 1
        }
    };
    Ok(&mut parsers[i].1)
}

/// Run the enabled queries whose `requires` gate the source passes.
pub fn extract_source(
    parser: &mut Parser,
    path: &str,
    src: &str,
    enabled: &[&Compiled],
) -> Vec<Fact> {
    let active: Vec<&Compiled> = enabled
        .iter()
        .copied()
        .filter(|c| c.header.accepts(src))
        .collect();
    if active.is_empty() {
        return vec![];
    }
    let Some(tree) = parser.parse(src, None) else {
        return vec![];
    };
    let mut facts = engine::run(path, src.as_bytes(), &tree, &active);
    facts.sort_by(|a, b| (&a.span, &a.id).cmp(&(&b.span, &b.id)));
    facts.dedup_by(|a, b| a.id == b.id);
    facts
}

impl FactExtractor for CodeExtractor {
    fn extract(&self, index: &RepoIndex, profile: &StackProfile) -> Result<Facts, StageError> {
        self.extract_all(index, profile)
            .map_err(|e| StageError::new("extract", e.to_string()))
    }
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;

    /// Facts from one in-memory source file, with every query enabled.
    pub fn facts(path: &str, src: &str) -> Vec<Fact> {
        static SET: std::sync::OnceLock<QuerySet> = std::sync::OnceLock::new();
        let set = SET.get_or_init(|| QuerySet::compile().unwrap());
        let g = Grammar::for_path(path).unwrap();
        let enabled: Vec<&Compiled> = set.for_grammar(g).iter().collect();
        let mut p = Parser::new();
        p.set_language(&g.language()).unwrap();
        extract_source(&mut p, path, src, &enabled)
    }

    /// [`brief`] without `function` facts, for tests about other kinds.
    pub fn brief_plain(path: &str, src: &str) -> Vec<String> {
        brief(path, src)
            .into_iter()
            .filter(|l| !l.split(' ').nth(1).is_some_and(|k| k == "fn"))
            .collect()
    }

    /// One compact line per fact, for assertions.
    pub fn brief(path: &str, src: &str) -> Vec<String> {
        use codeviz_core::facts::{Callee, FactId, FactKind as K, MessageDirection};
        let all = facts(path, src);
        let line_of = |ids: &[FactId]| -> String {
            let lines: Vec<String> = ids
                .iter()
                .map(|id| {
                    all.iter()
                        .find(|f| &f.id == id)
                        .map(|f| f.span.line_start.to_string())
                        .unwrap_or_else(|| "?".into())
                })
                .collect();
            format!("[{}]", lines.join(","))
        };
        let callees = |cs: &[Callee]| -> String {
            let v: Vec<String> = cs
                .iter()
                .map(|c| match &c.module {
                    Some(m) => format!("{}@{m}", c.name),
                    None => c.name.clone(),
                })
                .collect();
            format!("[{}]", v.join(","))
        };
        all.iter()
            .map(|f| {
                let o = |x: &Option<String>| x.clone().unwrap_or_else(|| "-".into());
                let body = match &f.kind {
                    K::Route {
                        method,
                        path,
                        handler,
                        framework,
                        ..
                    } => {
                        format!("route {method} {path} {} {framework}", o(handler))
                    }
                    K::Mount { prefix, target, .. } => format!("mount {prefix} -> {target}"),
                    K::OutboundCall {
                        protocol,
                        target,
                        method,
                        ..
                    } => {
                        format!("call {protocol} {target} {}", o(method))
                    }
                    K::DataAccess { store, op, entity } => {
                        format!("data {store} {op} {}", o(entity))
                    }
                    K::Message {
                        system,
                        topic,
                        direction,
                    } => {
                        let d = match direction {
                            MessageDirection::Produce => "produce",
                            MessageDirection::Consume => "consume",
                        };
                        format!("msg {system} {d} {topic}")
                    }
                    K::Auth { mechanism, detail } => format!("auth {mechanism} {}", o(detail)),
                    K::Stack { .. } => "stack".into(),
                    K::Navigation { target, via } => format!("nav {target} via {via}"),
                    K::UiAction {
                        event,
                        label,
                        component,
                        handler,
                        effects,
                        calls,
                    } => format!(
                        "action {event} '{}' in {} handler {} effects={} calls={}",
                        o(label),
                        o(component),
                        o(handler),
                        line_of(effects),
                        callees(calls)
                    ),
                    K::Component {
                        name,
                        renders,
                        effects,
                        calls,
                    } => format!(
                        "component {name} renders={} effects={} calls={}",
                        callees(renders),
                        line_of(effects),
                        callees(calls)
                    ),
                    K::Function {
                        name,
                        route,
                        effects,
                        calls,
                    } => format!(
                        "fn {} effects={} calls={}",
                        match (name, route) {
                            (Some(n), _) => n.clone(),
                            (None, Some(r)) => format!("route{}", line_of(std::slice::from_ref(r))),
                            (None, None) => "-".into(),
                        },
                        line_of(effects),
                        callees(calls)
                    ),
                };
                format!("{} {body}", f.span.line_start)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_paths() {
        assert!(is_test_path("api/tests/test_orders.py"));
        assert!(is_test_path("web/src/App.test.tsx"));
        assert!(is_test_path("api/conftest.py"));
        assert!(is_test_path("e2e/login.ts"));
        assert!(!is_test_path("api/app/main.py"));
        assert!(!is_test_path("src/contest.ts"));
        assert!(is_test_path("benchmarks/run.ts"));
        assert!(is_test_path("scripts/smoke-test.ts"));
    }
}
