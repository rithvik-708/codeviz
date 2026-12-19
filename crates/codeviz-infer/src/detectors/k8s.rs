//! Kubernetes manifests: workloads (Deployment, StatefulSet, DaemonSet, Job,
//! CronJob, Pod), their images, container ports and env.
//!
//! A workload becomes a signal scoped `k8s:<name>`; the profile merges it
//! into the unit or component of the same name (a compose service, a
//! package), so a service deployed both ways is drawn once. Helm templates
//! (`{{ ... }}`) are not rendered: files that contain them are skipped.

use codeviz_core::facts::Span;
use codeviz_core::repo::RepoIndex;
use codeviz_core::stack::{Signal, SignalKind};
use serde_norway::Value;

use super::compose::is_compose_file;
use super::{Detector, env, unit_detail};
use crate::lines::{contains_token, find_line};

pub struct K8sDetector;

const WORKLOADS: &[&str] = &[
    "Deployment",
    "StatefulSet",
    "DaemonSet",
    "Job",
    "CronJob",
    "Pod",
    "ReplicaSet",
];

/// Scope key of a Kubernetes workload.
pub fn k8s_scope(name: &str) -> String {
    format!("k8s:{name}")
}

fn is_yaml(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".yaml") || n.ends_with(".yml")
}

/// Whether a YAML file looks like Kubernetes manifests.
fn looks_like_k8s(path: &str, text: &str) -> bool {
    !path.starts_with(".github/")
        && text.lines().any(|l| l.starts_with("apiVersion:"))
        && text.lines().any(|l| l.starts_with("kind:"))
}

/// The documents of a multi-document YAML file, with the line each starts on.
fn documents(text: &str) -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let mut start = 1u32;
    let mut cur = String::new();
    for (i, line) in text.lines().enumerate() {
        if line.trim_end() == "---" || line.starts_with("--- ") {
            if !cur.trim().is_empty() {
                out.push((start, std::mem::take(&mut cur)));
            }
            cur.clear();
            start = i as u32 + 2;
            continue;
        }
        cur.push_str(line);
        cur.push('\n');
    }
    if !cur.trim().is_empty() {
        out.push((start, cur));
    }
    out
}

fn str_at<'v>(v: &'v Value, path: &[&str]) -> Option<&'v str> {
    let mut cur = v;
    for k in path {
        cur = cur.get(*k)?;
    }
    cur.as_str()
}

/// The pod spec of a workload.
fn pod_spec<'v>(doc: &'v Value, kind: &str) -> Option<&'v Value> {
    let spec = doc.get("spec")?;
    match kind {
        "Pod" => Some(spec),
        "CronJob" => spec
            .get("jobTemplate")?
            .get("spec")?
            .get("template")?
            .get("spec"),
        _ => spec.get("template")?.get("spec"),
    }
}

impl Detector for K8sDetector {
    fn name(&self) -> &'static str {
        "k8s"
    }

    fn detect(&self, index: &RepoIndex) -> Vec<Signal> {
        let mut out = Vec::new();
        for f in index.files_where(|f| is_yaml(f.name()) && !is_compose_file(f.name())) {
            let Ok(text) = index.read_to_string(&f.path) else {
                continue;
            };
            if text.contains("{{") || !looks_like_k8s(&f.path, &text) {
                continue;
            }
            for (start, doc_text) in documents(&text) {
                let Ok(doc) = serde_norway::from_str::<Value>(&doc_text) else {
                    continue;
                };
                let Some(kind) = doc.get("kind").and_then(Value::as_str) else {
                    continue;
                };
                if !WORKLOADS.contains(&kind) {
                    continue;
                }
                let Some(name) = str_at(&doc, &["metadata", "name"]) else {
                    continue;
                };
                // Lines are found in the document's text, then offset.
                let at = |from: u32, pred: &dyn Fn(&str) -> bool| -> u32 {
                    find_line(&doc_text, from, pred).unwrap_or(from) + start - 1
                };
                let name_line = find_line(&doc_text, 1, |l| {
                    l.trim_start().starts_with("name:") && contains_token(l, name)
                })
                .unwrap_or(1);
                let span = |line: u32| Span::line(&f.path, line);
                let scope = k8s_scope(name);
                let containers = pod_spec(&doc, kind)
                    .and_then(|p| p.get("containers"))
                    .and_then(Value::as_sequence)
                    .cloned()
                    .unwrap_or_default();
                let image = containers
                    .first()
                    .and_then(|c| c.get("image"))
                    .and_then(Value::as_str);
                let detail = match image {
                    Some(img) => format!("{}{img}", unit_detail::IMAGE_PREFIX),
                    None => unit_detail::PACKAGE.to_string(),
                };
                out.push(
                    Signal::new(SignalKind::Unit, name, span(name_line + start - 1))
                        .detail(detail)
                        .scope(&scope),
                );
                if let Some(img) = image {
                    let line = at(name_line, &|l: &str| {
                        l.trim_start()
                            .trim_start_matches("- ")
                            .starts_with("image:")
                            && l.contains(img)
                    });
                    out.push(Signal::new(SignalKind::Image, img, span(line)).scope(&scope));
                }
                for c in &containers {
                    let ports = c.get("ports").and_then(Value::as_sequence);
                    for p in ports.into_iter().flatten() {
                        let Some(port) = p.get("containerPort").and_then(|v| match v {
                            Value::Number(n) => Some(n.to_string()),
                            Value::String(s) => Some(s.clone()),
                            _ => None,
                        }) else {
                            continue;
                        };
                        let line = at(name_line, &|l: &str| {
                            l.contains("containerPort") && contains_token(l, &port)
                        });
                        out.push(Signal::new(SignalKind::Port, port, span(line)).scope(&scope));
                    }
                    let vars = c.get("env").and_then(Value::as_sequence);
                    for v in vars.into_iter().flatten() {
                        let Some(key) = v.get("name").and_then(Value::as_str) else {
                            continue;
                        };
                        // `valueFrom` (a secret or config map) has no value here;
                        // the name alone can still say which vendor it is for.
                        let value = v.get("value").and_then(Value::as_str).unwrap_or("");
                        let line = at(name_line, &|l: &str| {
                            l.trim_start().trim_start_matches("- ").starts_with("name:")
                                && contains_token(l, key)
                        });
                        out.extend(env::interpret(key, value, span(line), &scope));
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

    const MANIFESTS: &str = "apiVersion: v1
kind: Service
metadata:
  name: api
spec:
  ports:
    - port: 80
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: api
spec:
  template:
    spec:
      containers:
        - name: api
          image: ghcr.io/acme/api:1.4.0
          ports:
            - containerPort: 8080
          env:
            - name: DATABASE_URL
              value: postgres://app@postgres:5432/app
            - name: STRIPE_SECRET_KEY
              valueFrom:
                secretKeyRef: {name: stripe, key: key}
---
apiVersion: apps/v1
kind: StatefulSet
metadata:
  name: postgres
spec:
  template:
    spec:
      containers:
        - name: postgres
          image: postgres:16
";

    #[test]
    fn workloads_images_ports_and_env() {
        let (_d, idx) = repo(&[("k8s/app.yaml", MANIFESTS)]);
        let s = K8sDetector.detect(&idx);
        assert_eq!(
            brief(&s),
            vec![
                "unit api [image:ghcr.io/acme/api:1.4.0] @k8s/app.yaml:12",
                "image ghcr.io/acme/api:1.4.0 @k8s/app.yaml:18",
                "port 8080 @k8s/app.yaml:20",
                "env_host postgres://postgres [DATABASE_URL] @k8s/app.yaml:22",
                "external_service Stripe [STRIPE_SECRET_KEY] @k8s/app.yaml:24",
                "unit postgres [image:postgres:16] @k8s/app.yaml:31",
                "image postgres:16 @k8s/app.yaml:37",
            ]
        );
        assert_eq!(s[0].scope.as_deref(), Some("k8s:api"));
    }

    #[test]
    fn cronjobs_and_helm_templates() {
        let cron = "apiVersion: batch/v1
kind: CronJob
metadata:
  name: nightly-report
spec:
  jobTemplate:
    spec:
      template:
        spec:
          containers:
            - name: report
              image: acme/report:2
";
        let helm = "apiVersion: apps/v1
kind: Deployment
metadata:
  name: {{ .Release.Name }}-web
";
        let (_d, idx) = repo(&[
            ("deploy/cron.yml", cron),
            ("charts/web/templates/deployment.yaml", helm),
            ("config/settings.yaml", "kind: settings\nname: x\n"),
            (
                ".github/workflows/ci.yml",
                "apiVersion: x\nkind: Deployment\n",
            ),
        ]);
        assert_eq!(
            brief(&K8sDetector.detect(&idx)),
            vec![
                "unit nightly-report [image:acme/report:2] @deploy/cron.yml:4",
                "image acme/report:2 @deploy/cron.yml:12",
            ]
        );
    }
}
