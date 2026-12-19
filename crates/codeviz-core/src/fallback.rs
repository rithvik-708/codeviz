//! The facts-only (`--no-llm`) synthesizer: a deterministic mapping from the
//! `StackProfile` to a system diagram. It is also the fallback when the model's
//! output fails validation twice.

use std::collections::{BTreeMap, BTreeSet};

use crate::facts::{FactKind, Facts};
use crate::ir::{
    AnswerSource, AnswerValue, Answered, Diagram, DiagramKind, Edge, EdgeKind, Group, GroupKind,
    Node, NodeKind, cap_label,
};
use crate::repo::parent_dir;
use crate::stack::{ComponentKind, SignalKind, StackProfile, Unit, UnitKind};
use crate::util::slug;

/// Option index answers for the "what is this external?" question.
pub const EXTERNAL_THIRD_PARTY: u32 = 0;
pub const EXTERNAL_INTERNAL: u32 = 1;
pub const EXTERNAL_IGNORE: u32 = 2;

/// Prefix of questions that ask whether an external dependency is third-party.
pub const EXTERNAL_QUESTION_PREFIX: &str = "what-is-";

#[derive(Debug, Clone, Default)]
pub struct FallbackOptions<'a> {
    pub repo_name: &'a str,
    pub names: Option<&'a BTreeMap<String, String>>,
    pub answers: Option<&'a BTreeMap<String, AnswerValue>>,
}

/// The node id used for a unit.
pub fn unit_node_id(u: &Unit) -> String {
    let prefix = match u.kind {
        UnitKind::Service | UnitKind::Library => "svc",
        UnitKind::Frontend => "web",
        UnitKind::Worker => "job",
        UnitKind::Gateway => "gw",
    };
    format!("{prefix}-{}", u.id)
}

fn component_prefix(kind: ComponentKind) -> &'static str {
    match kind {
        ComponentKind::Database => "db",
        ComponentKind::Cache => "cache",
        ComponentKind::Queue => "queue",
        ComponentKind::ExternalApi => "ext",
    }
}

/// Build a depth-1 system diagram from the stack profile alone.
pub fn system_diagram(
    profile: &StackProfile,
    facts: &Facts,
    opts: &FallbackOptions<'_>,
) -> (Diagram, Vec<Answered>) {
    let mut notes: Vec<String> = profile.assumptions.clone();
    let mut answered = Vec::new();

    // Resolve clarifying questions: saved answer, else default.
    let mut external_choice: BTreeMap<&str, u32> = BTreeMap::new();
    for q in &profile.questions {
        let (value, source) = match opts.answers.and_then(|a| a.get(&q.id)) {
            Some(v) => (v.clone(), AnswerSource::Saved),
            None => (q.default.clone(), AnswerSource::Default),
        };
        let answer = q.describe_answer(&value);
        if source == AnswerSource::Default {
            notes.push(format!("{} Assumed: {answer}. [{}]", q.text, q.id));
        }
        if let (Some(cid), AnswerValue::Index(i)) =
            (q.id.strip_prefix(EXTERNAL_QUESTION_PREFIX), &value)
        {
            external_choice.insert(cid, *i);
        }
        answered.push(Answered {
            id: q.id.clone(),
            text: q.text.clone(),
            answer,
            source,
        });
    }

    let rename = |id: &str, name: &str, default: String| -> String {
        let names = opts.names;
        let label = names
            .and_then(|n| n.get(id).or_else(|| n.get(name)))
            .cloned()
            .unwrap_or(default);
        cap_label(&label)
    };

    // Compose files become deployment groups.
    let mut group_of_file: BTreeMap<&str, String> = BTreeMap::new();
    let mut groups: Vec<Group> = Vec::new();
    let compose_files: BTreeSet<&str> = profile
        .units
        .iter()
        .filter(|u| u.kind != UnitKind::Library)
        .filter_map(|u| u.compose_file.as_deref())
        .chain(
            profile
                .components
                .iter()
                .filter_map(|c| c.compose_file.as_deref()),
        )
        .collect();
    for file in compose_files {
        let dir = parent_dir(file);
        let (id, name) = if dir.is_empty() {
            ("grp-compose".to_string(), opts.repo_name.to_string())
        } else {
            (format!("grp-{}", slug(dir)), dir.to_string())
        };
        if groups.iter().any(|g| g.id == id) {
            group_of_file.insert(file, id);
            continue;
        }
        groups.push(Group {
            id: id.clone(),
            label: cap_label(&format!("{name} (docker-compose)")),
            kind: GroupKind::Deployment,
        });
        group_of_file.insert(file, id);
    }

    let mut nodes: Vec<Node> = Vec::new();
    let mut node_of: BTreeMap<&str, String> = BTreeMap::new();
    let mut omitted_libs: Vec<&str> = Vec::new();

    for u in &profile.units {
        if u.kind == UnitKind::Library {
            omitted_libs.push(&u.name);
            continue;
        }
        let id = unit_node_id(u);
        let kind = match u.kind {
            UnitKind::Frontend => NodeKind::Frontend,
            UnitKind::Worker => NodeKind::Job,
            _ => NodeKind::Service,
        };
        let tech = unit_tech(u);
        let spans = facts.spans_of(&u.evidence);
        nodes.push(Node {
            label: rename(&id, &u.name, u.name.clone()),
            kind,
            tech: tech.clone(),
            group: u
                .compose_file
                .as_deref()
                .and_then(|f| group_of_file.get(f))
                .cloned(),
            description: Some(with_code_summary(
                describe(tech.as_deref(), u.path.as_deref(), &spans),
                &u.id,
                facts,
            )),
            evidence: u.evidence.clone(),
            id: id.clone(),
        });
        node_of.insert(&u.id, id);
    }

    for c in &profile.components {
        let choice = external_choice.get(c.id.as_str()).copied();
        if choice == Some(EXTERNAL_IGNORE) {
            notes.push(format!("Omitted {} (answered: ignore).", c.name));
            continue;
        }
        let kind = if choice == Some(EXTERNAL_INTERNAL) {
            NodeKind::Service
        } else {
            c.kind.node_kind()
        };
        let prefix = if kind == NodeKind::Service {
            "svc"
        } else {
            component_prefix(c.kind)
        };
        let id = format!("{prefix}-{}", c.id);
        let tech = match &c.version {
            Some(v) => Some(format!("{} {v}", c.tech)),
            // A badge that repeats the label adds nothing.
            None if c.tech.eq_ignore_ascii_case(&c.name) => None,
            None => Some(c.tech.clone()),
        };
        let spans = facts.spans_of(&c.evidence);
        nodes.push(Node {
            label: rename(&id, &c.name, c.name.clone()),
            kind,
            tech: tech.clone(),
            group: c
                .compose_file
                .as_deref()
                .and_then(|f| group_of_file.get(f))
                .cloned(),
            description: Some(describe(tech.as_deref(), None, &spans)),
            evidence: c.evidence.clone(),
            id: id.clone(),
        });
        node_of.insert(&c.id, id);
    }

    let mut edges: Vec<Edge> = Vec::new();
    for l in &profile.links {
        let (Some(from), Some(to)) = (node_of.get(l.from.as_str()), node_of.get(l.to.as_str()))
        else {
            continue;
        };
        if from == to {
            continue;
        }
        let kind_of = |id: &String| nodes.iter().find(|n| &n.id == id).map(|n| n.kind);
        let kind = match (kind_of(from), kind_of(to)) {
            (Some(NodeKind::Queue), _) | (_, Some(NodeKind::Queue)) => EdgeKind::Async,
            (_, Some(NodeKind::Database | NodeKind::Cache)) => EdgeKind::Data,
            _ => EdgeKind::Sync,
        };
        edges.push(Edge {
            id: format!("e-{from}-{to}"),
            from: from.clone(),
            to: to.clone(),
            label: l.label.clone(),
            kind,
            evidence: l.evidence.clone(),
        });
    }

    // Clients: a user reaches the gateways, or the frontends when there is no gateway.
    let entry_kind = if profile.units.iter().any(|u| u.kind == UnitKind::Gateway) {
        UnitKind::Gateway
    } else {
        UnitKind::Frontend
    };
    let entries: Vec<&Unit> = profile
        .units
        .iter()
        .filter(|u| u.kind == entry_kind)
        .collect();
    if !entries.is_empty() {
        let actor = "actor-user".to_string();
        nodes.push(Node {
            id: actor.clone(),
            label: rename(&actor, "User", "User".into()),
            kind: NodeKind::Actor,
            tech: None,
            group: None,
            description: None,
            evidence: vec![],
        });
        for u in entries {
            let to = unit_node_id(u);
            // A published port is evidence that the unit is reachable from outside.
            let ports: Vec<_> = u
                .evidence
                .iter()
                .filter(|f| {
                    facts.get(f).is_some_and(|fact| {
                        matches!(
                            &fact.kind,
                            FactKind::Stack {
                                signal: SignalKind::Port,
                                ..
                            }
                        )
                    })
                })
                .cloned()
                .collect();
            edges.push(Edge {
                id: format!("e-{actor}-{to}"),
                from: actor.clone(),
                to,
                label: Some("HTTPS".into()),
                kind: EdgeKind::Sync,
                evidence: ports,
            });
        }
    }

    if !omitted_libs.is_empty() {
        const SHOWN: usize = 8;
        let mut list = omitted_libs
            .iter()
            .take(SHOWN)
            .copied()
            .collect::<Vec<_>>()
            .join(", ");
        if omitted_libs.len() > SHOWN {
            list.push_str(&format!(" and {} more", omitted_libs.len() - SHOWN));
        }
        notes.push(format!("Library packages omitted at depth 1: {list}."));
    }

    groups.sort_by(|a, b| a.id.cmp(&b.id));
    // Drop groups that ended up with fewer than two members.
    let mut members: BTreeMap<String, usize> = BTreeMap::new();
    for n in &nodes {
        if let Some(g) = &n.group {
            *members.entry(g.clone()).or_insert(0) += 1;
        }
    }
    groups.retain(|g| members.get(&g.id).copied().unwrap_or(0) >= 2);
    for n in &mut nodes {
        if n.group
            .as_ref()
            .is_some_and(|g| !groups.iter().any(|x| &x.id == g))
        {
            n.group = None;
        }
    }
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    edges.sort_by(|a, b| a.id.cmp(&b.id));
    edges.dedup_by(|a, b| a.id == b.id);

    let diagram = Diagram {
        kind: DiagramKind::System,
        title: format!("{} — system", opts.repo_name),
        groups,
        nodes,
        edges,
        notes,
        questions: vec![],
    };
    (diagram, answered)
}

fn unit_tech(u: &Unit) -> Option<String> {
    if !u.frameworks.is_empty() {
        return Some(
            u.frameworks
                .iter()
                .take(2)
                .cloned()
                .collect::<Vec<_>>()
                .join(" · "),
        );
    }
    if let Some(l) = u.languages.first() {
        return Some(l.clone());
    }
    u.image.clone()
}

fn describe(tech: Option<&str>, path: Option<&str>, spans: &[String]) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(t) = tech {
        parts.push(t.to_string());
    }
    if let Some(p) = path {
        parts.push(if p.is_empty() {
            "./".to_string()
        } else {
            format!("{p}/")
        });
    }
    if let Some(s) = spans.first() {
        parts.push(s.clone());
    }
    parts.join(" · ")
}

/// Append a short summary of the unit's code facts: route count and auth.
fn with_code_summary(base: String, unit: &str, facts: &Facts) -> String {
    let scope = format!("unit:{unit}");
    let mut routes = 0usize;
    let mut pages = 0usize;
    let mut auth: BTreeSet<&str> = BTreeSet::new();
    for f in facts
        .facts
        .iter()
        .filter(|f| f.scope.as_deref() == Some(scope.as_str()))
    {
        match &f.kind {
            FactKind::Route { method, .. } if method == "PAGE" => pages += 1,
            FactKind::Route { .. } => routes += 1,
            FactKind::Auth { mechanism, .. } => {
                auth.insert(mechanism.as_str());
            }
            _ => {}
        }
    }
    let mut parts = vec![base];
    if routes > 0 {
        parts.push(format!(
            "{routes} route{}",
            if routes == 1 { "" } else { "s" }
        ));
    }
    if pages > 0 {
        parts.push(format!("{pages} page{}", if pages == 1 { "" } else { "s" }));
    }
    if !auth.is_empty() {
        parts.push(format!(
            "auth: {}",
            auth.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }
    parts.join(" · ")
}

/// Keep only the part of a diagram that matches `focus` (a path glob or a name),
/// plus direct neighbours. Returns `None` when nothing matches.
pub fn apply_focus(d: &Diagram, profile: &StackProfile, focus: &str) -> Option<Diagram> {
    let f = focus
        .trim_end_matches("/**")
        .trim_end_matches("/*")
        .trim_end_matches('/')
        .trim_start_matches("./");
    let fl = f.to_lowercase();
    let mut keep: BTreeSet<String> = BTreeSet::new();
    for u in &profile.units {
        let path_hit = u
            .path
            .as_deref()
            .is_some_and(|p| !f.is_empty() && (p == f || p.starts_with(&format!("{f}/"))));
        let name_hit = u.name.to_lowercase().contains(&fl) || u.id == slug(f);
        if path_hit || name_hit {
            keep.insert(unit_node_id(u));
        }
    }
    for n in &d.nodes {
        if n.label.to_lowercase().contains(&fl) || n.id == f {
            keep.insert(n.id.clone());
        }
    }
    if keep.is_empty() {
        return None;
    }
    let core = keep.clone();
    for e in &d.edges {
        if core.contains(&e.from) {
            keep.insert(e.to.clone());
        }
        if core.contains(&e.to) {
            keep.insert(e.from.clone());
        }
    }
    let mut out = d.clone();
    out.nodes.retain(|n| keep.contains(&n.id));
    out.edges
        .retain(|e| keep.contains(&e.from) && keep.contains(&e.to));
    let used: BTreeSet<&str> = out
        .nodes
        .iter()
        .filter_map(|n| n.group.as_deref())
        .collect();
    out.groups.retain(|g| used.contains(g.id.as_str()));
    out.title = format!("{} (focus: {focus})", d.title);
    out.notes
        .push(format!("Focused on `{focus}` and its direct neighbours."));
    Some(out)
}
