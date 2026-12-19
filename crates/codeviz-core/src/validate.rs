//! Deterministic validation of a Graph IR diagram, run after every synthesis.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde::{Deserialize, Serialize};

use crate::facts::Facts;
use crate::ir::{Diagram, DiagramKind, MAX_LABEL_LEN, NodeKind};
use crate::stack::StackProfile;

/// Most nodes allowed in a depth-1 diagram before `--focus` is suggested.
pub const MAX_NODES_DEPTH1: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Issue {
    pub severity: Severity,
    pub code: String,
    pub message: String,
}

impl Issue {
    fn error(code: &str, message: String) -> Self {
        Issue {
            severity: Severity::Error,
            code: code.to_string(),
            message,
        }
    }

    fn warning(code: &str, message: String) -> Self {
        Issue {
            severity: Severity::Warning,
            code: code.to_string(),
            message,
        }
    }
}

/// Ids become draw.io cell ids: they start with a lowercase letter, use only
/// `a-z 0-9 - _ .`, and never take the renderer's reserved `legend` prefix.
pub fn is_valid_id(id: &str) -> bool {
    id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
        && !id.starts_with("legend")
}

/// True when no issue is an error.
pub fn is_valid(issues: &[Issue]) -> bool {
    issues.iter().all(|i| i.severity != Severity::Error)
}

/// Check a diagram against the facts (and, for system diagrams, the stack profile).
pub fn validate(d: &Diagram, facts: &Facts, profile: Option<&StackProfile>) -> Vec<Issue> {
    let mut issues = Vec::new();

    // Ids.
    let mut ids = BTreeSet::new();
    for id in d
        .groups
        .iter()
        .map(|g| &g.id)
        .chain(d.nodes.iter().map(|n| &n.id))
    {
        if !ids.insert(id.as_str()) {
            issues.push(Issue::error(
                "duplicate_id",
                format!("id `{id}` is used more than once"),
            ));
        }
    }
    for id in d
        .groups
        .iter()
        .map(|g| &g.id)
        .chain(d.nodes.iter().map(|n| &n.id))
        .chain(d.edges.iter().map(|e| &e.id))
    {
        if !is_valid_id(id) {
            issues.push(Issue::error(
                "invalid_id",
                format!("id `{id}` must be a lowercase slug such as `svc-orders`"),
            ));
        }
    }
    let mut edge_ids = BTreeSet::new();
    for e in &d.edges {
        if !edge_ids.insert(e.id.as_str()) || ids.contains(e.id.as_str()) {
            issues.push(Issue::error(
                "duplicate_id",
                format!("edge id `{}` is not unique", e.id),
            ));
        }
    }

    let group_ids: BTreeSet<&str> = d.groups.iter().map(|g| g.id.as_str()).collect();
    let node_ids: BTreeSet<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();

    for g in &d.groups {
        check_label(&mut issues, &g.id, &g.label);
    }
    for n in &d.nodes {
        check_label(&mut issues, &n.id, &n.label);
        if let Some(g) = &n.group
            && !group_ids.contains(g.as_str())
        {
            issues.push(Issue::error(
                "unknown_group",
                format!("node `{}` is in unknown group `{g}`", n.id),
            ));
        }
        for f in &n.evidence {
            if !facts.contains(f) {
                issues.push(Issue::error(
                    "unknown_fact",
                    format!("node `{}` cites unknown fact `{f}`", n.id),
                ));
            }
        }
    }
    for e in &d.edges {
        for (end, id) in [("from", &e.from), ("to", &e.to)] {
            if !node_ids.contains(id.as_str()) {
                issues.push(Issue::error(
                    "unknown_node",
                    format!("edge `{}` {end} unknown node `{id}`", e.id),
                ));
            }
        }
        if let Some(l) = &e.label {
            check_label(&mut issues, &e.id, l);
        }
        for f in &e.evidence {
            if !facts.contains(f) {
                issues.push(Issue::error(
                    "unknown_fact",
                    format!("edge `{}` cites unknown fact `{f}`", e.id),
                ));
            }
        }
    }

    match d.kind {
        DiagramKind::System => {
            if d.nodes.len() > MAX_NODES_DEPTH1 {
                issues.push(Issue::warning(
                    "too_many_nodes",
                    format!(
                        "{} nodes (limit {MAX_NODES_DEPTH1}); try --focus <subsystem>",
                        d.nodes.len()
                    ),
                ));
            }
            if let Some(p) = profile {
                check_components_present(d, p, &mut issues);
            }
        }
        DiagramKind::Workflow => check_workflow(d, &mut issues),
    }
    issues
}

fn check_label(issues: &mut Vec<Issue>, id: &str, label: &str) {
    if label.chars().count() > MAX_LABEL_LEN {
        issues.push(Issue::error(
            "label_too_long",
            format!("label of `{id}` is longer than {MAX_LABEL_LEN} characters"),
        ));
    }
}

/// Every data store and external API in the profile must be drawn or noted.
fn check_components_present(d: &Diagram, p: &StackProfile, issues: &mut Vec<Issue>) {
    let notes = d.notes.join("\n").to_lowercase();
    for c in &p.components {
        // Citing the component's evidence counts whatever the node kind: an
        // external answered as "internal service" is drawn as a service.
        let drawn = d.nodes.iter().any(|n| {
            n.evidence.iter().any(|f| c.evidence.contains(f))
                || (n.kind.is_store_or_external()
                    && (n.label.eq_ignore_ascii_case(&c.name)
                        || n.tech
                            .as_deref()
                            .is_some_and(|t| t.to_lowercase().contains(&c.tech.to_lowercase()))))
        });
        let noted = notes.contains(&c.name.to_lowercase());
        if !drawn && !noted {
            issues.push(Issue::error(
                "missing_component",
                format!(
                    "{} `{}` ({}) is neither drawn nor listed in notes",
                    c.tech, c.name, c.id
                ),
            ));
        }
    }
}

fn check_workflow(d: &Diagram, issues: &mut Vec<Issue>) {
    let starts: Vec<&str> = d
        .nodes
        .iter()
        .filter(|n| n.kind == NodeKind::Start)
        .map(|n| n.id.as_str())
        .collect();
    if starts.len() != 1 {
        issues.push(Issue::error(
            "start_count",
            format!(
                "workflow needs exactly one Start node, found {}",
                starts.len()
            ),
        ));
    }
    if !d.nodes.iter().any(|n| n.kind == NodeKind::End) {
        issues.push(Issue::error(
            "no_end",
            "workflow needs at least one End node".into(),
        ));
    }
    let Some(start) = starts.first() else {
        return;
    };
    let mut adj: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for e in &d.edges {
        adj.entry(e.from.as_str()).or_default().push(e.to.as_str());
    }
    let mut seen = BTreeSet::from([*start]);
    let mut queue = VecDeque::from([*start]);
    while let Some(n) = queue.pop_front() {
        for next in adj.get(n).into_iter().flatten() {
            if seen.insert(next) {
                queue.push_back(next);
            }
        }
    }
    for n in &d.nodes {
        if !seen.contains(n.id.as_str()) {
            issues.push(Issue::error(
                "unreachable",
                format!("node `{}` is not reachable from Start", n.id),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::{Fact, FactId, FactKind, Span};
    use crate::ir::{Edge, EdgeKind, Node};
    use crate::stack::SignalKind;

    fn node(id: &str, kind: NodeKind) -> Node {
        Node {
            id: id.into(),
            label: id.into(),
            kind,
            tech: None,
            group: None,
            description: None,
            evidence: vec![],
        }
    }

    fn edge(id: &str, from: &str, to: &str, ev: Vec<FactId>) -> Edge {
        Edge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            label: None,
            kind: EdgeKind::Sync,
            evidence: ev,
        }
    }

    fn facts() -> Facts {
        Facts::new(vec![Fact {
            id: FactId("f1".into()),
            span: Span::line("a.yml", 1),
            scope: None,
            kind: FactKind::Stack {
                signal: SignalKind::DependsOn,
                value: "db".into(),
                detail: None,
            },
        }])
    }

    fn diagram(kind: DiagramKind, nodes: Vec<Node>, edges: Vec<Edge>) -> Diagram {
        Diagram {
            kind,
            title: "t".into(),
            groups: vec![],
            nodes,
            edges,
            notes: vec![],
            questions: vec![],
        }
    }

    #[test]
    fn valid_system_diagram() {
        let d = diagram(
            DiagramKind::System,
            vec![node("a", NodeKind::Service), node("b", NodeKind::Database)],
            vec![edge("e1", "a", "b", vec![FactId("f1".into())])],
        );
        let issues = validate(&d, &facts(), None);
        assert!(issues.is_empty(), "{issues:?}");
    }

    #[test]
    fn catches_bad_references() {
        let mut n = node("a", NodeKind::Service);
        n.group = Some("nope".into());
        n.label = "x".repeat(41);
        let d = diagram(
            DiagramKind::System,
            vec![n, node("a", NodeKind::Service)],
            vec![edge("e1", "a", "zzz", vec![FactId("missing".into())])],
        );
        let codes: BTreeSet<String> = validate(&d, &facts(), None)
            .into_iter()
            .map(|i| i.code)
            .collect();
        for c in [
            "duplicate_id",
            "unknown_group",
            "label_too_long",
            "unknown_node",
            "unknown_fact",
        ] {
            assert!(codes.contains(c), "missing {c}: {codes:?}");
        }
    }

    #[test]
    fn workflow_rules() {
        let d = diagram(
            DiagramKind::Workflow,
            vec![
                node("s", NodeKind::Start),
                node("x", NodeKind::Screen),
                node("lost", NodeKind::Action),
                node("e", NodeKind::End),
            ],
            vec![edge("e1", "s", "x", vec![]), edge("e2", "x", "e", vec![])],
        );
        let issues = validate(&d, &facts(), None);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, "unreachable");
        let empty = diagram(DiagramKind::Workflow, vec![], vec![]);
        let codes: Vec<String> = validate(&empty, &facts(), None)
            .into_iter()
            .map(|i| i.code)
            .collect();
        assert_eq!(codes, vec!["start_count", "no_end"]);
    }
}
