//! `docker-compose*.yml` / `compose*.yaml`: services, images, ports, `depends_on`, env.

use codeviz_core::facts::Span;
use codeviz_core::repo::{RepoIndex, join_rel};
use codeviz_core::stack::{Signal, SignalKind};
use serde_norway::Value;

use super::{Detector, env, unit_detail};
use crate::lines::{yaml_child_line, yaml_token_in_block};

pub struct ComposeDetector;

pub fn is_compose_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    (lower.starts_with("docker-compose") || lower.starts_with("compose"))
        && (lower.ends_with(".yml") || lower.ends_with(".yaml"))
}

/// Scope key of a compose service. Services with the same name in compose
/// files of the same directory (e.g. an override file) are the same service.
pub fn compose_scope(dir: &str, service: &str) -> String {
    if dir.is_empty() {
        format!("compose:{service}")
    } else {
        format!("compose:{dir}:{service}")
    }
}

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

impl Detector for ComposeDetector {
    fn name(&self) -> &'static str {
        "compose"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        for f in index.files_where(|f| is_compose_file(f.name())) {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            let Ok(doc) = serde_norway::from_str::<Value>(&text) else {
                continue;
            };
            let Some(services) = doc.get("services").and_then(|s| s.as_mapping()) else {
                continue;
            };
            let dir = f.dir();
            let services_line = yaml_child_line(&text, None, "services");
            let mut names: Vec<(String, &Value)> = services
                .iter()
                .filter_map(|(k, v)| scalar(k).map(|k| (k, v)))
                .collect();
            names.sort_by(|a, b| a.0.cmp(&b.0));

            for (name, svc) in names {
                let scope = compose_scope(dir, &name);
                let svc_line = services_line
                    .and_then(|p| yaml_child_line(&text, Some(p), &name))
                    .unwrap_or(1);
                let span_at = |line: u32| Span::line(&f.path, line);
                let key_line = |key: &str| yaml_child_line(&text, Some(svc_line), key);

                let build = svc.get("build").and_then(|b| match b {
                    Value::String(s) => Some(s.clone()),
                    Value::Mapping(_) => b
                        .get("context")
                        .and_then(scalar)
                        .or_else(|| Some(".".into())),
                    _ => None,
                });
                let image = svc.get("image").and_then(scalar);
                let detail = match (&build, &image) {
                    (Some(ctx), _) => match join_rel(dir, ctx) {
                        Some(p) => format!("{}{p}", unit_detail::BUILD_PREFIX),
                        None => format!("{}{ctx}", unit_detail::BUILD_PREFIX),
                    },
                    (None, Some(img)) => format!("{}{img}", unit_detail::IMAGE_PREFIX),
                    (None, None) => unit_detail::PACKAGE.to_string(),
                };
                out.push(
                    Signal::new(SignalKind::Unit, &name, span_at(svc_line))
                        .detail(detail)
                        .scope(&scope),
                );
                if let Some(img) = image {
                    let line = key_line("image").unwrap_or(svc_line);
                    out.push(Signal::new(SignalKind::Image, img, span_at(line)).scope(&scope));
                }

                if let Some(ports) = svc.get("ports").and_then(|p| p.as_sequence()) {
                    let ports_line = key_line("ports").unwrap_or(svc_line);
                    for p in ports {
                        let port = scalar(p).or_else(|| p.get("published").and_then(scalar));
                        if let Some(port) = port {
                            let line =
                                yaml_token_in_block(&text, ports_line, &port).unwrap_or(ports_line);
                            out.push(
                                Signal::new(SignalKind::Port, port, span_at(line)).scope(&scope),
                            );
                        }
                    }
                }

                let deps: Vec<String> = match svc.get("depends_on") {
                    Some(Value::Sequence(s)) => s.iter().filter_map(scalar).collect(),
                    Some(Value::Mapping(m)) => m.keys().filter_map(scalar).collect(),
                    _ => vec![],
                };
                if !deps.is_empty() {
                    let dep_line = key_line("depends_on").unwrap_or(svc_line);
                    for d in deps {
                        let line = yaml_token_in_block(&text, dep_line, &d).unwrap_or(dep_line);
                        out.push(
                            Signal::new(SignalKind::DependsOn, d, span_at(line)).scope(&scope),
                        );
                    }
                }

                let vars: Vec<(String, String)> = match svc.get("environment") {
                    Some(Value::Sequence(s)) => s
                        .iter()
                        .filter_map(scalar)
                        .filter_map(|kv| {
                            kv.split_once('=')
                                .map(|(k, v)| (k.to_string(), v.to_string()))
                        })
                        .collect(),
                    Some(Value::Mapping(m)) => m
                        .iter()
                        .filter_map(|(k, v)| Some((scalar(k)?, scalar(v).unwrap_or_default())))
                        .collect(),
                    _ => vec![],
                };
                if !vars.is_empty() {
                    let env_line = key_line("environment").unwrap_or(svc_line);
                    for (k, v) in vars {
                        let line = yaml_token_in_block(&text, env_line, &k).unwrap_or(env_line);
                        out.extend(env::interpret(&k, &v, span_at(line), &scope));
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

    const COMPOSE: &str = "services:
  api:
    build: ./api
    ports:
      - \"8080:8080\"
    environment:
      DATABASE_URL: postgres://app:pw@db:5432/app
      STRIPE_SECRET_KEY: ${STRIPE_SECRET_KEY}
    depends_on:
      db:
        condition: service_healthy
  db:
    image: postgres:16-alpine
";

    #[test]
    fn services_ports_env_and_deps() {
        let (_d, idx) = repo(&[("docker-compose.yml", COMPOSE)]);
        let s = ComposeDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit api [build:api] @docker-compose.yml:2",
                "port 8080:8080 @docker-compose.yml:5",
                "depends_on db @docker-compose.yml:10",
                "env_host postgres://db [DATABASE_URL] @docker-compose.yml:7",
                "external_service Stripe [STRIPE_SECRET_KEY] @docker-compose.yml:8",
                "unit db [image:postgres:16-alpine] @docker-compose.yml:12",
                "image postgres:16-alpine @docker-compose.yml:13",
            ]
        );
        assert_eq!(s[0].scope.as_deref(), Some("compose:api"));
    }

    #[test]
    fn nested_compose_and_list_env() {
        let (_d, idx) = repo(&[(
            "deploy/compose.yaml",
            "services:\n  web:\n    build:\n      context: ../web\n    environment:\n      - API_URL=http://api:8080\n",
        )]);
        let s = ComposeDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit web [build:web] @deploy/compose.yaml:2",
                "env_host http://api [API_URL] @deploy/compose.yaml:6",
            ]
        );
        assert_eq!(s[0].scope.as_deref(), Some("compose:deploy:web"));
    }

    #[test]
    fn non_compose_yaml_ignored() {
        assert!(is_compose_file("docker-compose.override.yml"));
        assert!(is_compose_file("compose.yaml"));
        assert!(!is_compose_file("config.yml"));
        let (_d, idx) = repo(&[("docker-compose.yml", "not: [valid")]);
        assert!(ComposeDetector.detect(&idx).is_empty());
    }
}
