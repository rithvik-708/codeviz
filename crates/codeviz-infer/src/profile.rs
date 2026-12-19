//! Merge detector signals into a `StackProfile` plus the facts they cite.

use std::collections::{BTreeMap, BTreeSet};

use codeviz_core::facts::{Fact, FactId, FactKind, Facts, Span};
use codeviz_core::fallback::EXTERNAL_QUESTION_PREFIX;
use codeviz_core::ir::{AnswerValue, Question, QuestionKind};
use codeviz_core::stack::{
    Component, ComponentKind, Link, LinkVia, QUESTION_THRESHOLD, Signal, SignalKind, StackProfile,
    Unit, UnitKind,
};
use codeviz_core::util::{IdAllocator, push_unique, slug};

use crate::catalog::{
    FRONTEND_FRAMEWORKS, ImageClass, WORKER_FRAMEWORKS, classify_image, host_service, scheme_tech,
    split_image, tag_version, var_tech,
};
use crate::detectors::compose::compose_scope;
use crate::detectors::env::HostRef;
use crate::detectors::k8s::k8s_scope;
use crate::detectors::terraform::TF_SCOPE;
use crate::detectors::unit_detail;

/// At most this many questions are asked per run.
pub const MAX_QUESTIONS: usize = 5;

#[derive(Debug, Default)]
struct UnitB {
    id: String,
    name: String,
    path: Option<String>,
    compose_file: Option<String>,
    compose_dir: Option<String>,
    image: Option<String>,
    base_image: Option<String>,
    gateway: Option<String>,
    details: BTreeSet<String>,
    from_compose: bool,
    languages: Vec<String>,
    frameworks: Vec<(Span, String)>,
    orms: Vec<(Span, String)>,
    ports: Vec<String>,
    evidence: Vec<FactId>,
    kind: Option<UnitKind>,
}

#[derive(Debug)]
struct CompB {
    id: String,
    name: String,
    kind: ComponentKind,
    tech: String,
    version: Option<String>,
    compose_file: Option<String>,
    evidence: Vec<FactId>,
    max_confidence: f32,
    origins: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Unit(usize),
    Comp(usize),
}

fn compose_parts(scope: &str) -> Option<(&str, &str)> {
    let rest = scope.strip_prefix("compose:")?;
    Some(rest.rsplit_once(':').unwrap_or(("", rest)))
}

fn fact_id(s: &Signal, span: &Span) -> FactId {
    FactId::derive(&[
        s.kind.as_str(),
        &s.value,
        s.detail.as_deref().unwrap_or(""),
        s.scope.as_deref().unwrap_or(""),
        &span.to_string(),
    ])
}

fn component_kind(kind: SignalKind) -> Option<ComponentKind> {
    Some(match kind {
        SignalKind::Datastore => ComponentKind::Database,
        SignalKind::Cache => ComponentKind::Cache,
        SignalKind::Queue => ComponentKind::Queue,
        SignalKind::ExternalService => ComponentKind::ExternalApi,
        _ => return None,
    })
}

struct Builder<'a> {
    signals: &'a [Signal],
    fact_ids: Vec<Vec<FactId>>,
    units: Vec<UnitB>,
    comps: Vec<CompB>,
    scope_targets: BTreeMap<String, Vec<Target>>,
    ids: IdAllocator,
    links: BTreeMap<(String, String), (Vec<LinkVia>, Vec<FactId>)>,
    assumptions: Vec<String>,
    helpers: Vec<String>,
}

impl<'a> Builder<'a> {
    fn new(signals: &'a [Signal]) -> Self {
        let fact_ids = signals
            .iter()
            .map(|s| s.evidence.iter().map(|sp| fact_id(s, sp)).collect())
            .collect();
        Builder {
            signals,
            fact_ids,
            units: Vec::new(),
            comps: Vec::new(),
            scope_targets: BTreeMap::new(),
            ids: IdAllocator::default(),
            links: BTreeMap::new(),
            assumptions: Vec::new(),
            helpers: Vec::new(),
        }
    }

    fn facts(&self) -> Facts {
        let mut out = Vec::new();
        for (s, ids) in self.signals.iter().zip(&self.fact_ids) {
            for (span, id) in s.evidence.iter().zip(ids) {
                out.push(Fact {
                    id: id.clone(),
                    span: span.clone(),
                    scope: s.scope.clone(),
                    kind: FactKind::Stack {
                        signal: s.kind,
                        value: s.value.clone(),
                        detail: s.detail.clone(),
                    },
                });
            }
        }
        Facts::new(out)
    }

    fn unit_signals(&self) -> impl Iterator<Item = (usize, &'a Signal)> + 'a {
        self.signals
            .iter()
            .enumerate()
            .filter(|(_, s)| s.kind == SignalKind::Unit)
    }

    /// Create units and compose-image components.
    fn collect_units(&mut self) {
        // Directory units from manifests and Dockerfiles.
        let mut dirs: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, s) in self.unit_signals() {
            if let Some(d) = s.scope.as_deref().and_then(|x| x.strip_prefix("dir:")) {
                dirs.entry(d.to_string()).or_default().push(i);
            }
        }
        let mut dir_units: BTreeMap<String, UnitB> = BTreeMap::new();
        for (dir, idxs) in &dirs {
            let details: BTreeSet<String> = idxs
                .iter()
                .filter_map(|i| self.signals[*i].detail.clone())
                .collect();
            if details.iter().all(|d| d == unit_detail::WORKSPACE) {
                continue;
            }
            let named = idxs
                .iter()
                .map(|i| &self.signals[*i])
                .find(|s| {
                    s.detail.as_deref() != Some(unit_detail::DOCKERFILE)
                        && s.detail.as_deref() != Some(unit_detail::WORKSPACE)
                })
                .or_else(|| idxs.first().map(|i| &self.signals[*i]));
            let mut u = UnitB {
                name: named.map(|s| s.value.clone()).unwrap_or_default(),
                path: Some(dir.clone()),
                details,
                ..UnitB::default()
            };
            for i in idxs {
                u.evidence.extend(self.fact_ids[*i].iter().cloned());
            }
            dir_units.insert(dir.clone(), u);
        }

        // Compose services, sorted by scope.
        let mut compose: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, s) in self.unit_signals() {
            if let Some(sc) = s.scope.as_deref().filter(|x| x.starts_with("compose:")) {
                compose.entry(sc.to_string()).or_default().push(i);
            }
        }
        let mut claimed: BTreeSet<String> = BTreeSet::new();
        for (scope, idxs) in &compose {
            let Some((cdir, service)) = compose_parts(scope) else {
                continue;
            };
            // Override files may repeat a service with only ports or env:
            // prefer the signal that says how it is built, then which image it runs.
            let chosen = idxs
                .iter()
                .copied()
                .find(|i| {
                    self.signals[*i]
                        .detail
                        .as_deref()
                        .is_some_and(|d| d.starts_with(unit_detail::BUILD_PREFIX))
                })
                .or_else(|| {
                    idxs.iter().copied().find(|i| {
                        self.signals[*i]
                            .detail
                            .as_deref()
                            .is_some_and(|d| d.starts_with(unit_detail::IMAGE_PREFIX))
                    })
                })
                .unwrap_or(idxs[0]);
            let file = self.signals[chosen]
                .evidence
                .first()
                .map(|e| e.file.clone());
            let ev: Vec<FactId> = idxs
                .iter()
                .flat_map(|i| self.fact_ids[*i].clone())
                .collect();
            let detail = self.signals[chosen].detail.as_deref().unwrap_or("");

            if let Some(path) = detail.strip_prefix(unit_detail::BUILD_PREFIX) {
                let mut u = match dir_units.get(path) {
                    Some(du) if !claimed.contains(path) => {
                        claimed.insert(path.to_string());
                        let mut u = UnitB {
                            path: du.path.clone(),
                            details: du.details.clone(),
                            ..UnitB::default()
                        };
                        u.evidence = du.evidence.clone();
                        u
                    }
                    _ => UnitB {
                        path: Some(path.to_string()),
                        ..UnitB::default()
                    },
                };
                u.name = service.to_string();
                u.from_compose = true;
                u.compose_file = file;
                u.compose_dir = Some(cdir.to_string());
                u.evidence.extend(ev);
                let idx = self.push_unit(u);
                self.scope_targets
                    .entry(scope.clone())
                    .or_default()
                    .push(Target::Unit(idx));
                continue;
            }

            let image = detail.strip_prefix(unit_detail::IMAGE_PREFIX).unwrap_or("");
            match classify_image(image) {
                ImageClass::Component(kind, tech) => {
                    let (_, tag) = split_image(image);
                    let id = self.ids.alloc(&slug(service));
                    self.comps.push(CompB {
                        id,
                        name: service.to_string(),
                        kind,
                        tech: tech.to_string(),
                        version: tag.as_deref().and_then(tag_version),
                        compose_file: file,
                        evidence: ev,
                        max_confidence: 1.0,
                        origins: vec![],
                    });
                    let idx = self.comps.len() - 1;
                    self.scope_targets
                        .entry(scope.clone())
                        .or_default()
                        .push(Target::Comp(idx));
                }
                ImageClass::Helper => self.helpers.push(service.to_string()),
                class => {
                    let u = UnitB {
                        name: service.to_string(),
                        image: (!image.is_empty()).then(|| image.to_string()),
                        gateway: match class {
                            ImageClass::Gateway(t) => Some(t.to_string()),
                            _ => None,
                        },
                        from_compose: true,
                        compose_file: file,
                        compose_dir: Some(cdir.to_string()),
                        evidence: ev,
                        ..UnitB::default()
                    };
                    let idx = self.push_unit(u);
                    self.scope_targets
                        .entry(scope.clone())
                        .or_default()
                        .push(Target::Unit(idx));
                }
            }
        }

        for (dir, u) in dir_units {
            if claimed.contains(&dir) {
                continue;
            }
            self.push_unit(u);
        }
        self.collect_k8s();
    }

    /// Kubernetes workloads: the unit or component of the same name (or
    /// running the same image) when there is one, so a service deployed with
    /// compose and Kubernetes is one node; else a new unit or component.
    fn collect_k8s(&mut self) {
        let mut workloads: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, s) in self.unit_signals() {
            if let Some(name) = s.scope.as_deref().and_then(|x| x.strip_prefix("k8s:")) {
                workloads.entry(name.to_string()).or_default().push(i);
            }
        }
        for (name, idxs) in workloads {
            let scope = k8s_scope(&name);
            let first = idxs[0];
            let ev: Vec<FactId> = idxs
                .iter()
                .flat_map(|i| self.fact_ids[*i].clone())
                .collect();
            let image = self.signals[first]
                .detail
                .as_deref()
                .and_then(|d| d.strip_prefix(unit_detail::IMAGE_PREFIX))
                .unwrap_or("")
                .to_string();
            // By name only: two workloads may run one image with different
            // arguments (an api and its worker), and stay two units.
            let same = |n: &str| n.eq_ignore_ascii_case(&name) || slug(n) == slug(&name);
            let unit = self.units.iter().position(|u| same(&u.name));
            if let Some(u) = unit {
                self.units[u].evidence.extend(ev);
                self.scope_targets
                    .entry(scope)
                    .or_default()
                    .push(Target::Unit(u));
                continue;
            }
            if let Some(c) = self.comps.iter().position(|c| same(&c.name)) {
                self.comps[c].evidence.extend(ev);
                self.scope_targets
                    .entry(scope)
                    .or_default()
                    .push(Target::Comp(c));
                continue;
            }
            match classify_image(&image) {
                ImageClass::Component(kind, tech) => {
                    let (_, tag) = split_image(&image);
                    let id = self.ids.alloc(&slug(&name));
                    self.comps.push(CompB {
                        id,
                        name: name.clone(),
                        kind,
                        tech: tech.to_string(),
                        version: tag.as_deref().and_then(tag_version),
                        compose_file: None,
                        evidence: ev,
                        max_confidence: 1.0,
                        origins: vec![],
                    });
                    let idx = self.comps.len() - 1;
                    self.scope_targets
                        .entry(scope)
                        .or_default()
                        .push(Target::Comp(idx));
                }
                ImageClass::Helper => self.helpers.push(name),
                class => {
                    let u = UnitB {
                        name: name.clone(),
                        image: (!image.is_empty()).then(|| image.clone()),
                        gateway: match class {
                            ImageClass::Gateway(t) => Some(t.to_string()),
                            _ => None,
                        },
                        evidence: ev,
                        ..UnitB::default()
                    };
                    let idx = self.push_unit(u);
                    self.scope_targets
                        .entry(scope)
                        .or_default()
                        .push(Target::Unit(idx));
                }
            }
        }
    }

    fn push_unit(&mut self, mut u: UnitB) -> usize {
        u.id = self.ids.alloc(&slug(&u.name));
        self.units.push(u);
        self.units.len() - 1
    }

    /// Units a scope belongs to. Directory scopes use the deepest unit path that contains them.
    fn units_for(&self, scope: Option<&str>, allow_single: bool) -> Vec<usize> {
        let Some(scope) = scope else {
            return vec![];
        };
        // Infrastructure declares components, not who uses them.
        if scope == TF_SCOPE {
            return vec![];
        }
        if let Some(ts) = self.scope_targets.get(scope) {
            return ts
                .iter()
                .filter_map(|t| match t {
                    Target::Unit(i) => Some(*i),
                    Target::Comp(_) => None,
                })
                .collect();
        }
        if let Some(dir) = scope.strip_prefix("dir:") {
            let mut best: Option<&str> = None;
            for u in &self.units {
                let Some(p) = u.path.as_deref() else {
                    continue;
                };
                let contains = p.is_empty() || dir == p || dir.starts_with(&format!("{p}/"));
                if contains && best.is_none_or(|b| p.len() > b.len()) {
                    best = Some(p);
                }
            }
            if let Some(b) = best {
                return (0..self.units.len())
                    .filter(|i| self.units[*i].path.as_deref() == Some(b))
                    .collect();
            }
        }
        if allow_single {
            let deployable: Vec<usize> = (0..self.units.len())
                .filter(|i| self.units[*i].kind != Some(UnitKind::Library))
                .collect();
            if deployable.len() == 1 {
                return deployable;
            }
        }
        vec![]
    }

    /// Attach languages, frameworks, ports and images to units.
    fn attach_tech(&mut self) {
        let signals = self.signals;
        for (i, s) in signals.iter().enumerate() {
            let span = s
                .evidence
                .first()
                .cloned()
                .unwrap_or_else(|| Span::line("", 0));
            for u in self.units_for(s.scope.as_deref(), false) {
                let ub = &mut self.units[u];
                match s.kind {
                    SignalKind::Language => push_unique(&mut ub.languages, s.value.clone()),
                    SignalKind::Framework => {
                        if !ub.frameworks.iter().any(|(_, f)| f == &s.value) {
                            ub.frameworks.push((span.clone(), s.value.clone()));
                            ub.evidence.extend(self.fact_ids[i].iter().cloned());
                        }
                    }
                    SignalKind::Orm => {
                        if !ub.orms.iter().any(|(_, f)| f == &s.value) {
                            ub.orms.push((span.clone(), s.value.clone()));
                        }
                    }
                    SignalKind::Port => {
                        push_unique(&mut ub.ports, s.value.clone());
                        ub.evidence.extend(self.fact_ids[i].iter().cloned());
                    }
                    SignalKind::Image if s.detail.as_deref() == Some("base") => {
                        ub.base_image.get_or_insert_with(|| s.value.clone());
                        ub.evidence.extend(self.fact_ids[i].iter().cloned());
                    }
                    SignalKind::Image => {
                        ub.image.get_or_insert_with(|| s.value.clone());
                        ub.evidence.extend(self.fact_ids[i].iter().cloned());
                    }
                    _ => {}
                }
            }
        }
    }

    fn classify_units(&mut self) {
        let candidates = self
            .units
            .iter()
            .filter(|u| !u.details.iter().all(|d| d == unit_detail::WORKSPACE) || u.from_compose)
            .count();
        for u in &mut self.units {
            u.frameworks.sort();
            u.orms.sort();
            let fws: Vec<&str> = u.frameworks.iter().map(|(_, f)| f.as_str()).collect();
            let backend = fws
                .iter()
                .any(|f| !FRONTEND_FRAMEWORKS.contains(f) && !WORKER_FRAMEWORKS.contains(f));
            let frontend = fws.iter().any(|f| FRONTEND_FRAMEWORKS.contains(f));
            let worker = fws.iter().any(|f| WORKER_FRAMEWORKS.contains(f));
            // A Dockerfile-only directory built from a proxy image is a gateway.
            if u.gateway.is_none()
                && fws.is_empty()
                && u.languages.is_empty()
                && let Some(ImageClass::Gateway(t)) = u.base_image.as_deref().map(classify_image)
            {
                u.gateway = Some(t.to_string());
            }
            let deployable = u.from_compose
                || u.details.contains(unit_detail::DOCKERFILE)
                || u.details.contains(unit_detail::APP);
            u.kind = Some(if u.gateway.is_some() {
                UnitKind::Gateway
            } else if backend {
                UnitKind::Service
            } else if frontend {
                UnitKind::Frontend
            } else if worker {
                UnitKind::Worker
            } else if deployable || candidates == 1 {
                UnitKind::Service
            } else {
                UnitKind::Library
            });
        }
    }

    fn link(&mut self, from: usize, to: Target, via: LinkVia, evidence: &[FactId]) {
        let from_id = self.units[from].id.clone();
        let to_id = match to {
            Target::Unit(i) => self.units[i].id.clone(),
            Target::Comp(i) => self.comps[i].id.clone(),
        };
        if from_id == to_id {
            return;
        }
        let entry = self.links.entry((from_id, to_id)).or_default();
        push_unique(&mut entry.0, via);
        for f in evidence {
            if !entry.1.contains(f) {
                entry.1.push(f.clone());
            }
        }
    }

    /// True when `name` is one of this repo's own units (`Routy`, `Routy Admin` for unit `routy`).
    fn is_own_name(&self, name: &str) -> bool {
        let s = slug(name);
        self.units.iter().any(|u| {
            let own = slug(&u.name);
            s == own || s.starts_with(&format!("{own}-"))
        })
    }

    fn ensure_component(&mut self, kind: ComponentKind, tech: &str, name: &str) -> usize {
        if let Some(i) = self.comps.iter().position(|c| {
            c.kind == kind
                && (c.tech.eq_ignore_ascii_case(tech) || c.name.eq_ignore_ascii_case(name))
        }) {
            return i;
        }
        let id = self.ids.alloc(&slug(name));
        self.comps.push(CompB {
            id,
            name: name.to_string(),
            kind,
            tech: tech.to_string(),
            version: None,
            compose_file: None,
            evidence: vec![],
            max_confidence: 0.0,
            origins: vec![],
        });
        self.comps.len() - 1
    }

    fn note_component(&mut self, c: usize, sig: usize, confidence: f32) {
        let signals = self.signals;
        let s = &signals[sig];
        let cb = &mut self.comps[c];
        for f in &self.fact_ids[sig] {
            if !cb.evidence.contains(f) {
                cb.evidence.push(f.clone());
            }
        }
        cb.max_confidence = cb.max_confidence.max(confidence);
        if let (Some(d), Some(sp)) = (&s.detail, s.evidence.first()) {
            push_unique(&mut cb.origins, format!("{d} at {sp}"));
        }
    }

    /// Find a compose service by name, preferring the same compose directory.
    fn compose_target(&self, dir: Option<&str>, service: &str) -> Option<Target> {
        if let Some(d) = dir
            && let Some(t) = self.scope_targets.get(&compose_scope(d, service))
        {
            return t.first().copied();
        }
        self.scope_targets
            .iter()
            .filter(|(k, _)| compose_parts(k).is_some_and(|(_, s)| s == service))
            .find_map(|(_, t)| t.first().copied())
            // A Kubernetes workload of that name (its Service usually shares it).
            .or_else(|| {
                self.scope_targets
                    .get(&k8s_scope(service))
                    .and_then(|t| t.first().copied())
            })
    }

    fn resolve_links(&mut self) {
        let signals = self.signals;
        // depends_on, then env hosts, then package-level technology.
        for i in 0..signals.len() {
            let s = &signals[i];
            if s.kind != SignalKind::DependsOn {
                continue;
            }
            let dir = s.scope.as_deref().and_then(compose_parts).map(|(d, _)| d);
            let Some(target) = self.compose_target(dir, &s.value) else {
                continue;
            };
            let ev = self.fact_ids[i].clone();
            for from in self.units_for(s.scope.as_deref(), false) {
                self.link(from, target, LinkVia::DependsOn, &ev);
            }
        }

        for i in 0..signals.len() {
            let s = &signals[i];
            if s.kind != SignalKind::EnvHost {
                continue;
            }
            let host = HostRef::decode(&s.value);
            let var = s.detail.clone().unwrap_or_default();
            let dir = s.scope.as_deref().and_then(compose_parts).map(|(d, _)| d);
            let froms = self.units_for(s.scope.as_deref(), true);
            let ev = self.fact_ids[i].clone();
            let target = if let Some(t) = self.compose_target(dir, &host.host) {
                Some(t)
            } else if let Some(u) = self
                .units
                .iter()
                .position(|u| u.id == host.host || u.name == host.host)
            {
                Some(Target::Unit(u))
            } else if let Some((kind, tech)) = host
                .scheme
                .as_deref()
                .and_then(scheme_tech)
                .or_else(|| var_tech(&var))
            {
                let c = self.ensure_component(kind, tech, tech);
                self.note_component(c, i, s.confidence);
                Some(Target::Comp(c))
            } else if host.host.contains('.') && !is_local(&host.host) {
                // Unknown hosts are low confidence and become questions.
                let (c, conf) = match host_service(&host.host) {
                    Some(name) => (
                        self.ensure_component(ComponentKind::ExternalApi, name, name),
                        s.confidence,
                    ),
                    // Name it after the variable (`NVIDIA_NIM_BASE_URL` -> "Nvidia Nim"), so a
                    // matching `NVIDIA_NIM_API_KEY` lands on the same box.
                    None => {
                        let name = var_service_name(&var).unwrap_or_else(|| host.host.clone());
                        (
                            self.ensure_component(ComponentKind::ExternalApi, &host.host, &name),
                            0.5,
                        )
                    }
                };
                self.note_component(c, i, conf);
                Some(Target::Comp(c))
            } else {
                None
            };
            if let Some(t) = target {
                for from in froms {
                    self.link(from, t, LinkVia::Env, &ev);
                }
            }
        }

        for i in 0..signals.len() {
            let s = &signals[i];
            let Some(kind) = component_kind(s.kind) else {
                continue;
            };
            let tech = s.value.clone();
            if s.confidence < QUESTION_THRESHOLD && self.is_own_name(&tech) {
                // `ROUTY_API_KEY` in the Routy repo is its own key, not a vendor.
                continue;
            }
            let froms = self.units_for(s.scope.as_deref(), true);
            let ev = self.fact_ids[i].clone();
            let candidates: Vec<usize> = (0..self.comps.len())
                .filter(|c| {
                    let cb = &self.comps[*c];
                    cb.kind == kind
                        && (cb.tech.eq_ignore_ascii_case(&tech)
                            || cb.name.eq_ignore_ascii_case(&tech))
                })
                .collect();
            if candidates.is_empty() {
                let c = self.ensure_component(kind, &tech, &tech);
                self.note_component(c, i, s.confidence);
                for from in &froms {
                    self.link(*from, Target::Comp(c), LinkVia::Package, &ev);
                }
                continue;
            }
            for c in &candidates {
                self.note_component(*c, i, s.confidence);
            }
            for from in froms {
                let uid = self.units[from].id.clone();
                let linked: Vec<usize> = candidates
                    .iter()
                    .copied()
                    .filter(|c| {
                        self.links
                            .contains_key(&(uid.clone(), self.comps[*c].id.clone()))
                    })
                    .collect();
                let chosen = if !linked.is_empty() {
                    linked
                } else {
                    if candidates.len() > 1 {
                        let names: Vec<&str> = candidates
                            .iter()
                            .map(|c| self.comps[*c].name.as_str())
                            .collect();
                        self.assumptions.push(format!(
                            "{} uses {tech}; assumed `{}` among {}.",
                            self.units[from].name,
                            names[0],
                            names.join(", ")
                        ));
                    }
                    vec![candidates[0]]
                };
                for c in chosen {
                    self.link(from, Target::Comp(c), LinkVia::Package, &ev);
                }
            }
        }
    }

    fn finish(mut self) -> (StackProfile, Facts) {
        let facts = self.facts();
        // Declarations first (the compose service or manifest), then by source location.
        let key_of: BTreeMap<FactId, (u8, Span)> = facts
            .facts
            .iter()
            .map(|f| {
                let rank = match &f.kind {
                    FactKind::Stack {
                        signal: SignalKind::Unit,
                        ..
                    } => 0,
                    FactKind::Stack {
                        signal: SignalKind::Image,
                        ..
                    } => 1,
                    _ => 2,
                };
                (f.id.clone(), (rank, f.span.clone()))
            })
            .collect();
        let sort_ev = |ev: &mut Vec<FactId>| {
            ev.sort_by(|a, b| key_of.get(a).cmp(&key_of.get(b)).then_with(|| a.cmp(b)));
            ev.dedup();
        };
        let mut questions = Vec::new();
        for c in &self.comps {
            if c.kind != ComponentKind::ExternalApi || c.max_confidence >= QUESTION_THRESHOLD {
                continue;
            }
            let id = format!("{EXTERNAL_QUESTION_PREFIX}{}", c.id);
            let evidence: Vec<String> = facts.spans_of(&c.evidence);
            if questions.len() >= MAX_QUESTIONS {
                self.assumptions
                    .push(format!("Assumed `{}` is a third-party API.", c.name));
                continue;
            }
            let found = c
                .origins
                .first()
                .cloned()
                .unwrap_or_else(|| "configuration".into());
            questions.push(Question {
                id,
                text: format!("What is `{}` (found via {found})?", c.name),
                kind: QuestionKind::SingleChoice,
                options: vec![
                    "Third-party API".into(),
                    "Internal service".into(),
                    "Ignore it".into(),
                ],
                default: AnswerValue::Index(0),
                evidence,
            });
        }
        if !self.helpers.is_empty() {
            self.helpers.sort();
            self.assumptions.push(format!(
                "Left out dev/ops helper containers: {}.",
                self.helpers.join(", ")
            ));
        }

        let mut units: Vec<Unit> = self
            .units
            .into_iter()
            .map(|u| {
                let mut evidence = u.evidence;
                sort_ev(&mut evidence);
                Unit {
                    id: u.id,
                    name: u.name,
                    kind: u.kind.unwrap_or(UnitKind::Library),
                    path: u.path,
                    languages: u.languages,
                    frameworks: u
                        .frameworks
                        .into_iter()
                        .chain(u.orms)
                        .map(|(_, f)| f)
                        .collect(),
                    image: u.image,
                    ports: u.ports,
                    compose_file: u.compose_file,
                    evidence,
                }
            })
            .collect();
        units.sort_by(|a, b| a.id.cmp(&b.id));

        let mut components: Vec<Component> = self
            .comps
            .into_iter()
            .map(|c| {
                let mut evidence = c.evidence;
                sort_ev(&mut evidence);
                Component {
                    id: c.id,
                    name: c.name,
                    kind: c.kind,
                    tech: c.tech,
                    version: c.version,
                    compose_file: c.compose_file,
                    evidence,
                }
            })
            .collect();
        components.sort_by(|a, b| a.id.cmp(&b.id));

        let links = self
            .links
            .into_iter()
            .map(|((from, to), (via, mut evidence))| {
                sort_ev(&mut evidence);
                Link {
                    from,
                    to,
                    via,
                    evidence,
                    label: None,
                }
            })
            .collect();

        questions.sort_by(|a, b| a.id.cmp(&b.id));
        (
            StackProfile {
                units,
                components,
                links,
                assumptions: self.assumptions,
                questions,
                signals: self.signals.to_vec(),
            },
            facts,
        )
    }
}

/// Service name from a URL variable, e.g. `NVIDIA_NIM_BASE_URL` -> "Nvidia Nim".
fn var_service_name(var: &str) -> Option<String> {
    let v = var.to_uppercase();
    let prefix = [
        "_BASE_URL",
        "_API_URL",
        "_URL",
        "_ENDPOINT",
        "_HOST",
        "_URI",
    ]
    .iter()
    .find_map(|s| v.strip_suffix(s))?;
    const GENERIC: &[&str] = &[
        "",
        "API",
        "BASE",
        "APP",
        "PUBLIC",
        "SERVER",
        "BACKEND",
        "SERVICE",
        "NEXT_PUBLIC_API",
    ];
    if GENERIC.contains(&prefix) {
        return None;
    }
    let pretty = prefix
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let mut c = p.chars();
            c.next()
                .map(|f| f.to_string() + &c.as_str().to_lowercase())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ");
    Some(pretty)
}

fn is_local(host: &str) -> bool {
    matches!(
        host,
        "localhost" | "127.0.0.1" | "0.0.0.0" | "host.docker.internal"
    ) || host.ends_with(".local")
}

/// Merge signals from every detector into a profile and its facts.
pub fn build_profile(mut signals: Vec<Signal>) -> (StackProfile, Facts) {
    signals.sort_by(|a, b| {
        a.scope
            .cmp(&b.scope)
            .then_with(|| a.evidence.cmp(&b.evidence))
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.value.cmp(&b.value))
            .then_with(|| a.detail.cmp(&b.detail))
    });
    signals.dedup_by(|a, b| {
        a.kind == b.kind
            && a.value == b.value
            && a.scope == b.scope
            && a.evidence == b.evidence
            && a.detail == b.detail
    });
    let mut b = Builder::new(&signals);
    b.collect_units();
    b.attach_tech();
    b.classify_units();
    // Gateways keep their proxy name as the tech badge.
    for u in &mut b.units {
        if let (Some(g), true) = (&u.gateway, u.frameworks.is_empty()) {
            u.frameworks.push((Span::line("", 0), g.clone()));
        }
    }
    b.resolve_links();
    b.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detectors::default_detectors;
    use crate::detectors::testutil::repo;

    fn profile(files: &[(&str, &str)]) -> StackProfile {
        let (_d, idx) = repo(files);
        let signals = default_detectors()
            .iter()
            .flat_map(|d| d.detect(&idx))
            .collect();
        build_profile(signals).0
    }

    #[test]
    fn compose_override_keeps_store_classification() {
        let p = profile(&[
            (
                "docker-compose.yml",
                "services:\n  api:\n    build: ./api\n    depends_on: [db]\n  db:\n    image: postgres:16\n",
            ),
            (
                "docker-compose.override.yml",
                "services:\n  db:\n    ports:\n      - \"5432:5432\"\n",
            ),
            (
                "api/package.json",
                "{\"name\":\"api\",\"dependencies\":{\"express\":\"4\",\"pg\":\"8\"}}",
            ),
        ]);
        let units: Vec<&str> = p.units.iter().map(|u| u.id.as_str()).collect();
        assert_eq!(units, vec!["api"]);
        let comps: Vec<(&str, &str)> = p
            .components
            .iter()
            .map(|c| (c.id.as_str(), c.tech.as_str()))
            .collect();
        assert_eq!(comps, vec![("db", "PostgreSQL")]);
        assert_eq!(p.components[0].version.as_deref(), Some("16"));
        assert_eq!(p.links.len(), 1);
        assert_eq!(p.links[0].via, vec![LinkVia::DependsOn, LinkVia::Package]);
    }

    #[test]
    fn k8s_workloads_on_one_image_stay_two_units() {
        let deploy = |name: &str, args: &str| {
            format!(
                "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: {name}\nspec:\n  template:\n    spec:\n      containers:\n        - name: {name}\n          image: ghcr.io/acme/shop:1.4\n          args: [{args}]\n"
            )
        };
        let p = profile(&[
            (
                "docker-compose.yml",
                "services:\n  api:\n    image: ghcr.io/acme/shop:1.4\n",
            ),
            ("k8s/api.yaml", &deploy("api", "serve")),
            ("k8s/worker.yaml", &deploy("worker", "work")),
        ]);
        let units: Vec<&str> = p.units.iter().map(|u| u.name.as_str()).collect();
        assert_eq!(units, vec!["api", "worker"]);
    }

    #[test]
    fn package_store_links_to_the_compose_store_it_depends_on() {
        let p = profile(&[
            (
                "docker-compose.yml",
                "services:\n  api:\n    build: ./api\n    depends_on: [orders-db]\n  orders-db:\n    image: postgres:16\n  users-db:\n    image: postgres:15\n",
            ),
            (
                "api/package.json",
                "{\"name\":\"api\",\"dependencies\":{\"express\":\"4\",\"pg\":\"8\"}}",
            ),
        ]);
        let targets: Vec<&str> = p.links.iter().map(|l| l.to.as_str()).collect();
        assert_eq!(targets, vec!["orders-db"]);
        assert!(p.assumptions.is_empty(), "{:?}", p.assumptions);
    }

    #[test]
    fn url_and_key_of_one_vendor_merge_and_own_keys_are_skipped() {
        let p = profile(&[
            (
                "package.json",
                "{\"name\":\"routy\",\"main\":\"x.js\",\"dependencies\":{\"fastify\":\"5\"}}",
            ),
            (
                ".env.example",
                "NVIDIA_NIM_API_KEY=\nNVIDIA_NIM_BASE_URL=https://integrate.api.nvidia.com/v1\nROUTY_API_KEY=\nROUTY_ADMIN_API_KEY=\n",
            ),
        ]);
        let comps: Vec<(&str, &str)> = p
            .components
            .iter()
            .map(|c| (c.name.as_str(), c.tech.as_str()))
            .collect();
        assert_eq!(comps, vec![("Nvidia Nim", "integrate.api.nvidia.com")]);
        assert_eq!(p.questions.len(), 1);
        assert_eq!(p.components[0].evidence.len(), 2);
    }

    #[test]
    fn unknown_api_key_becomes_a_question() {
        let p = profile(&[("main.py", "x\n"), (".env.example", "ACME_API_KEY=\n")]);
        assert_eq!(p.questions.len(), 1);
        assert_eq!(p.questions[0].id, "what-is-acme");
        assert_eq!(p.units.len(), 1);
        assert_eq!(p.units[0].kind, UnitKind::Service);
    }
}
