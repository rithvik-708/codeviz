//! `Cargo.toml`: packages, workspaces, and dependencies (with `sqlx`-style features).

use codeviz_core::facts::Span;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::{Signal, SignalKind};

use super::node::join;
use super::{Detector, dir_scope, language_signal, package_signals, unit_detail};
use crate::catalog::Eco;
use crate::lines::find_line;

pub struct CargoDetector;

/// Line of a dependency key: `name = ...`, `name.workspace = ...`, or `[dependencies.name]`.
fn dep_line(text: &str, name: &str, from: u32) -> Option<u32> {
    let header = format!("dependencies.{name}]");
    find_line(text, from, |l| {
        let t = l.trim_start();
        if t.starts_with('[') {
            return t.ends_with(&header);
        }
        t.strip_prefix(name)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| c == ' ' || c == '=' || c == '.')
    })
}

/// Features enabled on a dependency, also looking at `[workspace.dependencies]`.
fn features(dep: &toml::Value, workspace: Option<&toml::Table>, name: &str) -> Vec<String> {
    let mut out: Vec<String> = dep
        .get("features")
        .and_then(|f| f.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    if dep.get("workspace").and_then(|w| w.as_bool()) == Some(true)
        && let Some(ws) = workspace.and_then(|w| w.get(name))
    {
        out.extend(features(ws, None, name));
    }
    out
}

impl Detector for CargoDetector {
    fn name(&self) -> &'static str {
        "cargo"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        let ws_deps: Option<toml::Table> = index
            .read_to_string("Cargo.toml")
            .ok()
            .and_then(|t| t.parse::<toml::Table>().ok())
            .and_then(|t| t.get("workspace")?.get("dependencies")?.as_table().cloned());

        for f in index.files_where(|f| f.name() == "Cargo.toml") {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            let Ok(doc) = text.parse::<toml::Table>() else {
                continue;
            };
            let dir = f.dir();
            let scope = dir_scope(dir);
            let package = doc.get("package").and_then(|p| p.as_table());
            let Some(package) = package else {
                if doc.contains_key("workspace") {
                    out.push(
                        Signal::new(SignalKind::Unit, index.name.clone(), Span::line(&f.path, 1))
                            .detail(unit_detail::WORKSPACE)
                            .scope(&scope),
                    );
                }
                continue;
            };
            let name = package
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("crate")
                .to_string();
            let name_line =
                find_line(&text, 1, |l| l.trim_start().starts_with("name")).unwrap_or(1);
            let is_bin = doc.contains_key("bin") || index.file(&join(dir, "src/main.rs")).is_some();
            out.push(
                Signal::new(SignalKind::Unit, name, Span::line(&f.path, name_line))
                    .detail(if is_bin {
                        unit_detail::APP
                    } else {
                        unit_detail::PACKAGE
                    })
                    .scope(&scope),
            );
            out.push(language_signal("Rust", &f.path, &scope));

            let Some(deps) = doc.get("dependencies").and_then(|d| d.as_table()) else {
                continue;
            };
            let section =
                find_line(&text, 1, |l| l.trim().starts_with("[dependencies")).unwrap_or(1);
            for (dep, val) in deps {
                // `package = "..."` renames: look up the real crate name.
                let real = val.get("package").and_then(|p| p.as_str()).unwrap_or(dep);
                let line = dep_line(&text, dep, section).unwrap_or(section);
                out.extend(package_signals(Eco::Cargo, real, &f.path, line, &scope));
                if matches!(real, "sqlx" | "diesel" | "sea-orm") {
                    for feat in features(val, ws_deps.as_ref(), dep) {
                        let db = match feat.as_str() {
                            f if f.contains("postgres") => Some("PostgreSQL"),
                            f if f.contains("mysql") => Some("MySQL"),
                            f if f.contains("sqlite") => Some("SQLite"),
                            _ => None,
                        };
                        if let Some(db) = db {
                            out.push(
                                Signal::new(SignalKind::Datastore, db, Span::line(&f.path, line))
                                    .detail(format!("{real}/{feat}"))
                                    .scope(&scope),
                            );
                        }
                    }
                }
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
    fn axum_with_workspace_sqlx() {
        let (_d, idx) = repo(&[
            (
                "Cargo.toml",
                "[workspace]\nmembers = [\"api\"]\n\n[workspace.dependencies]\nsqlx = { version = \"0.8\", features = [\"runtime-tokio\", \"postgres\"] }\n",
            ),
            (
                "api/Cargo.toml",
                "[package]\nname = \"api\"\nversion = \"0.1.0\"\n\n[dependencies]\naxum = \"0.8\"\nsqlx.workspace = true\nredis = { version = \"0.27\" }\n",
            ),
            ("api/src/main.rs", "fn main() {}\n"),
        ]);
        let s = CargoDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                format!("unit {} [workspace] @Cargo.toml:1", idx.name),
                "unit api [app] @api/Cargo.toml:2".to_string(),
                "language Rust @api/Cargo.toml:1".to_string(),
                "framework Axum [axum] @api/Cargo.toml:6".to_string(),
                "cache Redis [redis] @api/Cargo.toml:8".to_string(),
                "orm SQLx [sqlx] @api/Cargo.toml:7".to_string(),
                "datastore PostgreSQL [sqlx/postgres] @api/Cargo.toml:7".to_string(),
            ]
        );
    }

    #[test]
    fn lib_crate() {
        let (_d, idx) = repo(&[("Cargo.toml", "[package]\nname = \"util\"\n")]);
        let s = CargoDetector.detect(&idx);
        assert_eq!(brief(&s)[0], "unit util [package] @Cargo.toml:2");
    }
}
