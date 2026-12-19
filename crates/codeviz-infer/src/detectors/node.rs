//! `package.json` and `pnpm-workspace.yaml`.

use codeviz_core::facts::Span;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::{Signal, SignalKind};

use super::{Detector, dir_scope, language_signal, package_signals, unit_detail};
use crate::catalog::Eco;
use crate::lines::find_json_key_line;

pub struct NodeDetector;

impl Detector for NodeDetector {
    fn name(&self) -> &'static str {
        "node"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        for f in index.files_where(|f| f.name() == "package.json") {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            let dir = f.dir();
            let scope = dir_scope(dir);
            let has_pnpm_ws = index.file(&join(dir, "pnpm-workspace.yaml")).is_some();
            let is_workspace = json.get("workspaces").is_some() || has_pnpm_ws;

            let deps: Vec<&String> = json
                .get("dependencies")
                .and_then(|d| d.as_object())
                .map(|o| o.keys().collect())
                .unwrap_or_default();

            let name = json
                .get("name")
                .and_then(|n| n.as_str())
                .map(|n| n.rsplit('/').next().unwrap_or(n).to_string());
            let name_line = find_json_key_line(&text, "name", 1).unwrap_or(1);
            let has_entry = json.get("main").is_some()
                || json.get("bin").is_some()
                || json
                    .get("scripts")
                    .and_then(|s| s.as_object())
                    .is_some_and(|s| s.contains_key("start") || s.contains_key("dev"));
            let detail = if is_workspace && deps.is_empty() {
                unit_detail::WORKSPACE
            } else if has_entry {
                unit_detail::APP
            } else {
                unit_detail::PACKAGE
            };
            out.push(
                Signal::new(
                    SignalKind::Unit,
                    name.unwrap_or_else(|| dir_name(dir, &index.name)),
                    Span::line(&f.path, name_line),
                )
                .detail(detail)
                .scope(&scope),
            );

            let dev_ts = json
                .get("devDependencies")
                .and_then(|d| d.get("typescript"))
                .is_some();
            let lang = if dev_ts || index.file(&join(dir, "tsconfig.json")).is_some() {
                "TypeScript"
            } else {
                "JavaScript"
            };
            out.push(language_signal(lang, &f.path, &scope));

            let deps_line = find_json_key_line(&text, "dependencies", 1).unwrap_or(1);
            for dep in deps {
                let line = find_json_key_line(&text, dep, deps_line).unwrap_or(deps_line);
                out.extend(package_signals(Eco::Npm, dep, &f.path, line, &scope));
            }
        }
        out
    }
}

pub(crate) fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

pub(crate) fn dir_name(dir: &str, repo: &str) -> String {
    if dir.is_empty() {
        repo.to_string()
    } else {
        dir.rsplit('/').next().unwrap_or(dir).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::testutil::{brief, repo};

    #[test]
    fn express_app() {
        let (_d, idx) = repo(&[(
            "api/package.json",
            r#"{
  "name": "@acme/api",
  "scripts": { "start": "node index.js" },
  "dependencies": {
    "express": "^4.19.0",
    "express-session": "^1",
    "pg": "^8",
    "stripe": "^14"
  },
  "devDependencies": { "typescript": "^5" }
}
"#,
        )]);
        let s = NodeDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit api [app] @api/package.json:2",
                "language TypeScript @api/package.json:1",
                "framework Express [express] @api/package.json:5",
                "datastore PostgreSQL [pg] @api/package.json:7",
                "external_service Stripe [stripe] @api/package.json:8",
            ]
        );
    }

    #[test]
    fn workspace_root_and_bad_json() {
        let (_d, idx) = repo(&[
            (
                "package.json",
                r#"{"name":"mono","private":true,"workspaces":["apps/*"]}"#,
            ),
            ("apps/broken/package.json", "{ not json"),
        ]);
        let s = NodeDetector.detect(&idx);
        assert_eq!(brief(&s)[0], "unit mono [workspace] @package.json:1");
        assert_eq!(s.len(), 2);
    }
}
