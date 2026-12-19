//! `pyproject.toml` (PEP 621 and Poetry), `requirements*.txt`, `Pipfile`.

use std::collections::BTreeSet;

use codeviz_core::facts::Span;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::{Signal, SignalKind};

use super::node::dir_name;
use super::{Detector, dir_scope, language_signal, package_signals, unit_detail};
use crate::catalog::{Eco, normalize_pypi};
use crate::lines::{find_line, find_token_line};

pub struct PythonDetector;

/// Package name from a PEP 508 requirement, e.g. `fastapi[all]>=0.110 ; python_version>"3"`.
pub fn requirement_name(req: &str) -> Option<String> {
    let t = req.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with('-') {
        return None;
    }
    let name: String = t
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    if name.is_empty() { None } else { Some(name) }
}

const ENTRY_FILES: &[&str] = &[
    "main.py",
    "app.py",
    "manage.py",
    "wsgi.py",
    "asgi.py",
    "__main__.py",
    "server.py",
];

fn has_entrypoint(index: &RepoIndex, dir: &str) -> bool {
    let prefix = if dir.is_empty() {
        String::new()
    } else {
        format!("{dir}/")
    };
    index.files.iter().any(|f| {
        f.path.starts_with(&prefix)
            && ENTRY_FILES.contains(&f.name())
            && f.path[prefix.len()..].matches('/').count() <= 2
    })
}

impl Detector for PythonDetector {
    fn name(&self) -> &'static str {
        "python"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        let mut seen_dirs: BTreeSet<String> = BTreeSet::new();
        let manifests = index.files_where(|f| {
            let n = f.name();
            n == "pyproject.toml" || n == "Pipfile" || is_requirements(n)
        });
        for f in manifests {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            let dir = f.dir().to_string();
            let scope = dir_scope(&dir);
            let mut name: Option<String> = None;
            let mut deps: Vec<(String, u32)> = Vec::new();

            match f.name() {
                "pyproject.toml" => {
                    let Ok(doc) = text.parse::<toml::Table>() else {
                        continue;
                    };
                    let project = doc.get("project").and_then(|p| p.as_table());
                    let poetry = doc
                        .get("tool")
                        .and_then(|t| t.get("poetry"))
                        .and_then(|p| p.as_table());
                    name = project
                        .and_then(|p| p.get("name"))
                        .or_else(|| poetry.and_then(|p| p.get("name")))
                        .and_then(|n| n.as_str())
                        .map(str::to_string);
                    let section = find_line(&text, 1, |l| {
                        let t = l.trim();
                        t.starts_with("dependencies") || t == "[tool.poetry.dependencies]"
                    })
                    .unwrap_or(1);
                    let pep621 = project
                        .and_then(|p| p.get("dependencies"))
                        .and_then(|d| d.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v.as_str())
                        .filter_map(requirement_name);
                    let poetry_deps = poetry
                        .and_then(|p| p.get("dependencies"))
                        .and_then(|d| d.as_table())
                        .into_iter()
                        .flat_map(|t| t.keys().cloned())
                        .filter(|k| k != "python");
                    for d in pep621.chain(poetry_deps) {
                        let line = find_token_line(&text, &d, section).unwrap_or(section);
                        deps.push((d, line));
                    }
                }
                "Pipfile" => {
                    let Ok(doc) = text.parse::<toml::Table>() else {
                        continue;
                    };
                    let section = find_line(&text, 1, |l| l.trim() == "[packages]").unwrap_or(1);
                    for k in doc
                        .get("packages")
                        .and_then(|p| p.as_table())
                        .into_iter()
                        .flat_map(|t| t.keys())
                    {
                        let line = find_token_line(&text, k, section).unwrap_or(section);
                        deps.push((k.clone(), line));
                    }
                }
                _ => {
                    for (i, l) in text.lines().enumerate() {
                        if let Some(n) = requirement_name(l) {
                            deps.push((n, i as u32 + 1));
                        }
                    }
                }
            }

            if seen_dirs.insert(dir.clone()) {
                let detail = if has_entrypoint(index, &dir) {
                    unit_detail::APP
                } else {
                    unit_detail::PACKAGE
                };
                out.push(
                    Signal::new(
                        SignalKind::Unit,
                        name.clone().unwrap_or_else(|| dir_name(&dir, &index.name)),
                        Span::line(&f.path, 1),
                    )
                    .detail(detail)
                    .scope(&scope),
                );
                out.push(language_signal("Python", &f.path, &scope));
            } else if let Some(n) = name {
                // A later manifest in the same dir names the package better.
                if let Some(u) = out.iter_mut().find(|s| {
                    s.kind == SignalKind::Unit && s.scope.as_deref() == Some(scope.as_str())
                }) {
                    u.value = n;
                }
            }
            for (dep, line) in deps {
                out.extend(package_signals(
                    Eco::PyPi,
                    &normalize_pypi(&dep),
                    &f.path,
                    line,
                    &scope,
                ));
            }
        }
        out
    }
}

fn is_requirements(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".txt") else {
        return false;
    };
    let lower = stem.to_lowercase();
    (lower == "requirements"
        || lower.starts_with("requirements-")
        || lower.starts_with("requirements_"))
        && !lower.contains("dev")
        && !lower.contains("test")
        && !lower.contains("lint")
        && !lower.contains("doc")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::testutil::{brief, has, repo};

    #[test]
    fn pyproject_pep621() {
        let (_d, idx) = repo(&[
            (
                "pyproject.toml",
                "[project]\nname = \"fastapi-demo\"\ndescription = \"uses fastapi\"\ndependencies = [\n  \"fastapi>=0.110\",\n  \"SQLAlchemy[asyncio]\",\n  \"psycopg[binary]\",\n]\n",
            ),
            ("app/main.py", "import fastapi\n"),
        ]);
        let s = PythonDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit fastapi-demo [app] @pyproject.toml:1",
                "language Python @pyproject.toml:1",
                "framework FastAPI [fastapi] @pyproject.toml:5",
                "orm SQLAlchemy [sqlalchemy] @pyproject.toml:6",
                "datastore PostgreSQL [psycopg] @pyproject.toml:7",
            ]
        );
    }

    #[test]
    fn requirements_and_poetry() {
        let (_d, idx) = repo(&[
            (
                "worker/requirements.txt",
                "# comment\ncelery[redis]==5.4\nredis>=5\n-r base.txt\n",
            ),
            ("worker/requirements-dev.txt", "pytest\n"),
            (
                "svc/pyproject.toml",
                "[tool.poetry]\nname = \"svc\"\n\n[tool.poetry.dependencies]\npython = \"^3.12\"\nDjango = \"^5\"\n",
            ),
        ]);
        let s = PythonDetector.detect(&idx);
        assert!(has(&s, SignalKind::Framework, "Celery"));
        assert!(has(&s, SignalKind::Cache, "Redis"));
        assert!(has(&s, SignalKind::Framework, "Django"));
        let django = s.iter().find(|x| x.value == "Django").unwrap();
        assert_eq!(django.evidence[0].to_string(), "svc/pyproject.toml:6");
        assert_eq!(s.iter().filter(|x| x.kind == SignalKind::Unit).count(), 2);
    }

    #[test]
    fn requirement_names() {
        assert_eq!(
            requirement_name("fastapi[all]>=0.1 ; x").as_deref(),
            Some("fastapi")
        );
        assert_eq!(requirement_name("-e ."), None);
        assert_eq!(requirement_name("  # x"), None);
    }
}
