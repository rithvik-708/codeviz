//! Fold code facts into the stack profile: SDK calls, absolute-URL calls, data
//! access and messages add evidence (and, when needed, components) to the
//! unit's links. Deterministic: the same facts always give the same profile.
//!
//! Matching relative frontend calls to backend routes is a separate step (workflow).

use std::collections::{BTreeMap, BTreeSet};

use crate::facts::{Fact, FactId, FactKind, Facts, MessageDirection};
use crate::ir::cap_label;
use crate::stack::{Component, ComponentKind, Link, LinkVia, StackProfile, UnitKind};
use crate::util::{IdAllocator, slug};

/// Code facts kept as evidence on one link.
pub const MAX_CODE_EVIDENCE: usize = 8;

/// Messaging systems that ride on another broker (their queue is whatever the unit uses).
const TASK_SYSTEMS: &[&str] = &["Celery", "BullMQ", "Sidekiq", "RQ"];

/// The unit id of a code fact (`unit:<id>` scope).
pub fn fact_unit(f: &Fact) -> Option<&str> {
    f.scope.as_deref()?.strip_prefix("unit:")
}

#[derive(Default)]
struct LinkAdd {
    evidence: Vec<FactId>,
    produces: BTreeSet<String>,
    consumes: BTreeSet<String>,
    entities: BTreeSet<String>,
}

struct Enricher<'a> {
    profile: &'a mut StackProfile,
    ids: IdAllocator,
    adds: BTreeMap<(String, String), LinkAdd>,
    targets: Targets,
}

/// What each code fact points at: a component id (store, queue, external
/// API) or another unit's id.
pub type Targets = BTreeMap<FactId, String>;

fn is_local_host(h: &str) -> bool {
    matches!(
        h,
        "localhost" | "127.0.0.1" | "0.0.0.0" | "host.docker.internal"
    ) || h.ends_with(".local")
        || h.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// Host of an absolute http(s)/grpc URL.
pub fn url_host(target: &str) -> Option<String> {
    let (scheme, rest) = target.split_once("://")?;
    if !matches!(scheme, "http" | "https" | "grpc" | "ws" | "wss") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority
        .rsplit('@')
        .next()?
        .split(':')
        .next()?
        .to_lowercase();
    let valid = !host.is_empty()
        && !host.contains(['{', '}', '$', '<'])
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
    valid.then_some(host)
}

/// The host a call goes to. gRPC targets are often bare `host:port`, or
/// `dns:///host:port`, with no scheme.
pub fn call_host(protocol: &str, target: &str) -> Option<String> {
    if protocol == "grpc" && !target.contains("://") {
        return url_host(&format!("grpc://{target}"));
    }
    match target.strip_prefix("dns:///") {
        Some(rest) => url_host(&format!("grpc://{rest}")),
        None => url_host(target),
    }
}

impl Enricher<'_> {
    fn component_by(&self, pred: impl Fn(&Component) -> bool) -> Option<String> {
        self.profile
            .components
            .iter()
            .find(|c| pred(c))
            .map(|c| c.id.clone())
    }

    fn create(&mut self, kind: ComponentKind, name: &str, tech: &str) -> String {
        let id = self.ids.alloc(&slug(name));
        self.profile.components.push(Component {
            id: id.clone(),
            name: name.to_string(),
            kind,
            tech: tech.to_string(),
            version: None,
            compose_file: None,
            evidence: vec![],
        });
        id
    }

    fn add_evidence_to_component(&mut self, id: &str, f: &FactId) {
        if let Some(c) = self.profile.components.iter_mut().find(|c| c.id == id)
            && !c.evidence.contains(f)
        {
            c.evidence.push(f.clone());
        }
    }

    fn linked_from(&self, unit: &str, kinds: &[ComponentKind]) -> Vec<String> {
        self.profile
            .links
            .iter()
            .filter(|l| l.from == unit)
            .filter_map(|l| self.profile.component(&l.to))
            .filter(|c| kinds.contains(&c.kind))
            .map(|c| c.id.clone())
            .collect()
    }

    fn add(&mut self, from: &str, to: &str) -> &mut LinkAdd {
        self.adds
            .entry((from.to_string(), to.to_string()))
            .or_default()
    }

    fn call(&mut self, unit: &str, f: &Fact, protocol: &str, target: &str) {
        let comp = if protocol == "sdk" {
            let found = self.component_by(|c| {
                c.kind == ComponentKind::ExternalApi
                    && (c.name.eq_ignore_ascii_case(target) || c.tech.eq_ignore_ascii_case(target))
            });
            Some(found.unwrap_or_else(|| self.create(ComponentKind::ExternalApi, target, target)))
        } else {
            let Some(host) = call_host(protocol, target) else {
                return;
            };
            if is_local_host(&host) {
                return;
            }
            // Another unit, by compose service name or unit name.
            if let Some(u) = self
                .profile
                .units
                .iter()
                .find(|u| u.id == host || u.name.eq_ignore_ascii_case(&host))
                .map(|u| u.id.clone())
            {
                if u != unit {
                    self.add(unit, &u).evidence.push(f.id.clone());
                    self.targets.insert(f.id.clone(), u);
                }
                return;
            }
            if !host.contains('.') {
                return;
            }
            let found = self.component_by(|c| {
                c.kind == ComponentKind::ExternalApi
                    && (c.tech.eq_ignore_ascii_case(&host) || c.name.eq_ignore_ascii_case(&host))
            });
            Some(found.unwrap_or_else(|| self.create(ComponentKind::ExternalApi, &host, &host)))
        };
        if let Some(c) = comp {
            self.add_evidence_to_component(&c, &f.id);
            self.add(unit, &c).evidence.push(f.id.clone());
            self.targets.insert(f.id.clone(), c);
        }
    }

    fn data(&mut self, unit: &str, f: &Fact, store: &str, entity: Option<&str>) {
        let stores = [ComponentKind::Database, ComponentKind::Cache];
        let linked = self.linked_from(unit, &stores);
        let by_tech =
            |c: &Component| stores.contains(&c.kind) && c.tech.eq_ignore_ascii_case(store);
        let target = linked
            .iter()
            .find(|id| self.profile.component(id).is_some_and(by_tech))
            .cloned()
            .or_else(|| self.component_by(by_tech))
            .or_else(|| {
                // A generic store (SQL, an ORM): the unit's only database.
                let dbs = self.linked_from(unit, &[ComponentKind::Database]);
                (dbs.len() == 1).then(|| dbs[0].clone())
            })
            .or_else(|| {
                // ...or the repo's only database.
                let dbs: Vec<&Component> = self
                    .profile
                    .components
                    .iter()
                    .filter(|c| c.kind == ComponentKind::Database)
                    .collect();
                (dbs.len() == 1 && !is_specific_store(store)).then(|| dbs[0].id.clone())
            });
        let Some(c) = target.or_else(|| self.create_store(unit, f, store)) else {
            return;
        };
        self.targets.insert(f.id.clone(), c.clone());
        let add = self.add(unit, &c);
        add.evidence.push(f.id.clone());
        if let Some(e) = entity {
            add.entities.insert(e.to_string());
        }
    }

    /// Code reads or writes a store that no config file mentions: draw it,
    /// and say so on the legend page.
    /// `ORM` (a model class call) is too weak a signal to draw a store from.
    fn create_store(&mut self, unit: &str, f: &Fact, store: &str) -> Option<String> {
        let (kind, name, tech) = match store {
            "ORM" => return None,
            "Redis" => (ComponentKind::Cache, "Redis", "Redis"),
            "MongoDB" => (ComponentKind::Database, "MongoDB", "MongoDB"),
            other => (ComponentKind::Database, "Database", other),
        };
        if let Some(id) = self.component_by(|c| c.kind == kind && c.name == name) {
            return Some(id);
        }
        let id = self.create(kind, name, tech);
        self.add_evidence_to_component(&id, &f.id);
        self.profile.assumptions.push(format!(
            "Drew {name} for {unit}: code at {} uses {store}, but no config file names the store.",
            f.span
        ));
        Some(id)
    }

    fn message(&mut self, unit: &str, f: &Fact, system: &str, topic: &str, dir: MessageDirection) {
        let q = self
            .component_by(|c| {
                c.kind == ComponentKind::Queue
                    && (c.tech.eq_ignore_ascii_case(system) || c.name.eq_ignore_ascii_case(system))
            })
            .or_else(|| {
                if TASK_SYSTEMS.contains(&system) {
                    self.linked_from(unit, &[ComponentKind::Queue])
                        .into_iter()
                        .next()
                } else {
                    None
                }
            })
            .unwrap_or_else(|| self.create(ComponentKind::Queue, system, system));
        self.add_evidence_to_component(&q, &f.id);
        self.targets.insert(f.id.clone(), q.clone());
        match dir {
            MessageDirection::Produce => {
                let a = self.add(unit, &q);
                a.evidence.push(f.id.clone());
                a.produces.insert(topic.to_string());
            }
            MessageDirection::Consume => {
                let a = self.add(&q, unit);
                a.evidence.push(f.id.clone());
                a.consumes.insert(topic.to_string());
            }
        }
    }

    fn finish(self) -> Targets {
        let Enricher {
            profile,
            adds,
            targets,
            ..
        } = self;
        for ((from, to), mut add) in adds {
            // Facts arrive in span order; a link keeps the first few as evidence
            // (the rest stay in the fact list) so edges stay readable.
            add.evidence.dedup();
            add.evidence.truncate(MAX_CODE_EVIDENCE);
            let mut parts = Vec::new();
            if !add.produces.is_empty() {
                parts.push(format!("publishes {}", list(&add.produces)));
            }
            if !add.consumes.is_empty() {
                parts.push(format!("consumes {}", list(&add.consumes)));
            }
            if !add.entities.is_empty() {
                parts.push(list(&add.entities));
            }
            let label = (!parts.is_empty()).then(|| cap_label(&parts.join("; ")));
            match profile
                .links
                .iter_mut()
                .find(|l| l.from == from && l.to == to)
            {
                Some(l) => {
                    if !l.via.contains(&LinkVia::Code) {
                        l.via.push(LinkVia::Code);
                    }
                    for e in add.evidence {
                        if !l.evidence.contains(&e) {
                            l.evidence.push(e);
                        }
                    }
                    if label.is_some() {
                        l.label = label;
                    }
                }
                None => {
                    let mut evidence = add.evidence;
                    evidence.dedup();
                    profile.links.push(Link {
                        from,
                        to,
                        via: vec![LinkVia::Code],
                        evidence,
                        label,
                    });
                }
            }
        }
        flow_from_queues(profile);
        profile
            .links
            .sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
        profile.components.sort_by(|a, b| a.id.cmp(&b.id));
        targets
    }
}

/// When code shows a unit consuming from a queue, a config-only link from the
/// unit to that queue (`depends_on`, a broker URL) is the same relationship
/// drawn backwards: fold it into the queue → unit link so arrows follow the data.
fn flow_from_queues(profile: &mut StackProfile) {
    let consumes: Vec<(String, String)> = profile
        .links
        .iter()
        .filter(|l| l.via.contains(&LinkVia::Code))
        .filter(|l| {
            profile
                .component(&l.from)
                .is_some_and(|c| c.kind == ComponentKind::Queue)
        })
        .map(|l| (l.from.clone(), l.to.clone()))
        .collect();
    for (queue, unit) in consumes {
        let Some(i) = profile
            .links
            .iter()
            .position(|l| l.from == unit && l.to == queue && !l.via.contains(&LinkVia::Code))
        else {
            continue;
        };
        let back = profile.links.remove(i);
        if let Some(l) = profile
            .links
            .iter_mut()
            .find(|l| l.from == queue && l.to == unit)
        {
            for v in back.via {
                if !l.via.contains(&v) {
                    l.via.push(v);
                }
            }
            let mut evidence = back.evidence;
            for e in std::mem::take(&mut l.evidence) {
                if !evidence.contains(&e) {
                    evidence.push(e);
                }
            }
            l.evidence = evidence;
        }
    }
}

/// Stores that name a technology (as opposed to SQL or an ORM).
fn is_specific_store(store: &str) -> bool {
    matches!(store, "Redis" | "MongoDB")
}

/// Up to three items, then "+N".
fn list(items: &BTreeSet<String>) -> String {
    let shown: Vec<&str> = items.iter().take(3).map(String::as_str).collect();
    let mut s = shown.join(", ");
    if items.len() > 3 {
        s.push_str(&format!(" +{}", items.len() - 3));
    }
    s
}

/// Add code-fact evidence to the profile's links and components. Returns
/// what each fact was linked to.
pub fn enrich(profile: &mut StackProfile, facts: &Facts) -> Targets {
    let mut ids = IdAllocator::default();
    for u in &profile.units {
        ids.reserve(&u.id);
    }
    for c in &profile.components {
        ids.reserve(&c.id);
    }
    // Only deployable units get edges; library facts stay in the fact list.
    let deployable: BTreeSet<String> = profile
        .units
        .iter()
        .filter(|u| u.kind != UnitKind::Library)
        .map(|u| u.id.clone())
        .collect();
    let mut e = Enricher {
        profile,
        ids,
        adds: BTreeMap::new(),
        targets: Targets::new(),
    };
    for f in &facts.facts {
        let Some(unit) = fact_unit(f).filter(|u| deployable.contains(*u)) else {
            continue;
        };
        let unit = unit.to_string();
        match &f.kind {
            FactKind::OutboundCall {
                protocol, target, ..
            } => e.call(&unit, f, protocol, target),
            FactKind::DataAccess { store, entity, .. } => {
                e.data(&unit, f, store, entity.as_deref())
            }
            FactKind::Message {
                system,
                topic,
                direction,
            } => e.message(&unit, f, system, topic, *direction),
            _ => {}
        }
    }
    e.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::Span;
    use crate::stack::Unit;

    fn unit(id: &str) -> Unit {
        Unit {
            id: id.into(),
            name: id.into(),
            kind: UnitKind::Service,
            path: Some(id.into()),
            languages: vec![],
            frameworks: vec![],
            image: None,
            ports: vec![],
            compose_file: None,
            evidence: vec![],
        }
    }

    fn fact(id: &str, unit: &str, line: u32, kind: FactKind) -> Fact {
        Fact {
            id: FactId(id.into()),
            span: Span::line(format!("{unit}/main.py"), line),
            scope: Some(format!("unit:{unit}")),
            kind,
        }
    }

    #[test]
    fn messages_sdk_calls_and_data_become_links() {
        let mut p = StackProfile {
            units: vec![unit("api"), unit("worker")],
            components: vec![Component {
                id: "db".into(),
                name: "db".into(),
                kind: ComponentKind::Database,
                tech: "PostgreSQL".into(),
                version: None,
                compose_file: None,
                evidence: vec![],
            }],
            links: vec![Link {
                from: "api".into(),
                to: "db".into(),
                via: vec![LinkVia::Package],
                evidence: vec![FactId("pkg".into())],
                label: None,
            }],
            ..StackProfile::default()
        };
        let facts = Facts::new(vec![
            fact(
                "f1",
                "api",
                1,
                FactKind::Message {
                    system: "Kafka".into(),
                    topic: "order.created".into(),
                    direction: MessageDirection::Produce,
                },
            ),
            fact(
                "f2",
                "worker",
                2,
                FactKind::Message {
                    system: "Kafka".into(),
                    topic: "order.created".into(),
                    direction: MessageDirection::Consume,
                },
            ),
            fact(
                "f3",
                "api",
                3,
                FactKind::OutboundCall {
                    protocol: "sdk".into(),
                    target: "Stripe".into(),
                    method: None,
                    client: "stripe".into(),
                },
            ),
            fact(
                "f4",
                "api",
                4,
                FactKind::DataAccess {
                    store: "SQL".into(),
                    op: "read".into(),
                    entity: Some("orders".into()),
                },
            ),
            fact(
                "f5",
                "api",
                5,
                FactKind::OutboundCall {
                    protocol: "http".into(),
                    target: "http://worker:8000/jobs".into(),
                    method: Some("POST".into()),
                    client: "fetch".into(),
                },
            ),
            fact(
                "f6",
                "api",
                6,
                FactKind::OutboundCall {
                    protocol: "http".into(),
                    target: "/api/local".into(),
                    method: None,
                    client: "fetch".into(),
                },
            ),
            fact(
                "f7",
                "api",
                7,
                FactKind::OutboundCall {
                    protocol: "grpc".into(),
                    target: "worker:50051".into(),
                    method: None,
                    client: "grpc-go".into(),
                },
            ),
        ]);
        enrich(&mut p, &facts);
        let links: Vec<(String, String, Option<String>)> = p
            .links
            .iter()
            .map(|l| (l.from.clone(), l.to.clone(), l.label.clone()))
            .collect();
        assert_eq!(
            links,
            vec![
                ("api".into(), "db".into(), Some("orders".into())),
                (
                    "api".into(),
                    "kafka".into(),
                    Some("publishes order.created".into())
                ),
                ("api".into(), "stripe".into(), None),
                ("api".into(), "worker".into(), None),
                (
                    "kafka".into(),
                    "worker".into(),
                    Some("consumes order.created".into())
                ),
            ]
        );
        let db = p.links.iter().find(|l| l.to == "db").unwrap();
        assert_eq!(db.via, vec![LinkVia::Package, LinkVia::Code]);
        assert_eq!(db.evidence, vec![FactId("pkg".into()), FactId("f4".into())]);
        let ids: Vec<&str> = p.components.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["db", "kafka", "stripe"]);
        // The HTTP call and the bare gRPC target both back api -> worker.
        let worker = p.links.iter().find(|l| l.to == "worker" && l.from == "api");
        let ev: Vec<&str> = worker
            .unwrap()
            .evidence
            .iter()
            .map(|f| f.0.as_str())
            .collect();
        assert_eq!(ev, vec!["f5", "f7"]);
    }

    #[test]
    fn url_hosts() {
        assert_eq!(
            url_host("https://api.stripe.com/v1/x").as_deref(),
            Some("api.stripe.com")
        );
        assert_eq!(url_host("http://worker:8000").as_deref(), Some("worker"));
        assert_eq!(url_host("/api/x"), None);
        assert_eq!(url_host("https://${HOST}/x"), None);
        assert_eq!(
            call_host("grpc", "inventory:50051").as_deref(),
            Some("inventory")
        );
        assert_eq!(
            call_host("grpc", "dns:///inventory:50051").as_deref(),
            Some("inventory")
        );
        assert_eq!(call_host("http", "inventory:50051"), None);
    }
}

#[cfg(test)]
mod more_tests {
    use super::*;
    use crate::facts::Span;
    use crate::stack::Unit;

    fn profile_with_worker_and_queue() -> StackProfile {
        StackProfile {
            units: vec![Unit {
                id: "worker".into(),
                name: "worker".into(),
                kind: UnitKind::Worker,
                path: Some("worker".into()),
                languages: vec![],
                frameworks: vec![],
                image: None,
                ports: vec![],
                compose_file: None,
                evidence: vec![],
            }],
            components: vec![Component {
                id: "mq".into(),
                name: "mq".into(),
                kind: ComponentKind::Queue,
                tech: "RabbitMQ".into(),
                version: None,
                compose_file: None,
                evidence: vec![],
            }],
            links: vec![Link {
                from: "worker".into(),
                to: "mq".into(),
                via: vec![LinkVia::DependsOn],
                evidence: vec![FactId("dep".into())],
                label: None,
            }],
            ..StackProfile::default()
        }
    }

    fn fact(id: &str, line: u32, kind: FactKind) -> Fact {
        Fact {
            id: FactId(id.into()),
            span: Span::line("worker/tasks.py", line),
            scope: Some("unit:worker".into()),
            kind,
        }
    }

    #[test]
    fn consuming_turns_a_config_link_around() {
        let mut p = profile_with_worker_and_queue();
        let facts = Facts::new(vec![fact(
            "f1",
            3,
            FactKind::Message {
                system: "Celery".into(),
                topic: "send_receipt".into(),
                direction: MessageDirection::Consume,
            },
        )]);
        enrich(&mut p, &facts);
        assert_eq!(p.links.len(), 1);
        let l = &p.links[0];
        assert_eq!((l.from.as_str(), l.to.as_str()), ("mq", "worker"));
        assert_eq!(l.via, vec![LinkVia::Code, LinkVia::DependsOn]);
        assert_eq!(l.evidence, vec![FactId("dep".into()), FactId("f1".into())]);
        assert_eq!(l.label.as_deref(), Some("consumes send_receipt"));
    }

    #[test]
    fn data_access_without_a_configured_store_draws_one_and_says_so() {
        let mut p = profile_with_worker_and_queue();
        let facts = Facts::new(vec![fact(
            "f1",
            7,
            FactKind::DataAccess {
                store: "SQL".into(),
                op: "read".into(),
                entity: Some("orders".into()),
            },
        )]);
        enrich(&mut p, &facts);
        let db = p.component("database").unwrap();
        assert_eq!(
            (db.kind, db.tech.as_str()),
            (ComponentKind::Database, "SQL")
        );
        assert!(
            p.links
                .iter()
                .any(|l| l.from == "worker" && l.to == "database")
        );
        assert_eq!(
            p.assumptions,
            vec![
                "Drew Database for worker: code at worker/tasks.py:7 uses SQL, but no config file names the store."
            ]
        );
    }
}
