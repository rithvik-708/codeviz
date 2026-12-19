//! Context compression: everything the model sees, built from the stack
//! profile, the facts and the facts-only draft. Never raw files, except
//! short excerpts around calls the analysis could not resolve.
//!
//! The text is deterministic (same inputs, same bytes), since it is part of
//! the response cache key.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use codeviz_core::facts::{Fact, FactKind, MessageDirection};
use codeviz_core::fallback::unit_node_id;
use codeviz_core::synth::SynthContext;

/// Rough budget: about 30k tokens at 4 characters per token.
pub const MAX_CONTEXT_CHARS: usize = 120_000;
/// Per-unit, per-category fact caps tried in order until the text fits.
const CAPS: [usize; 5] = [60, 30, 15, 8, 4];
const MAX_EXCERPTS: usize = 5;
/// Lines shown on each side of an excerpt's fact (well under the 40-line cap).
const EXCERPT_RADIUS: u32 = 4;
const MAX_LINE_CHARS: usize = 160;

/// Build the user message for a synthesis call.
pub fn build(ctx: &SynthContext<'_>) -> String {
    let mut text = String::new();
    for cap in CAPS {
        text = render(ctx, cap);
        if text.len() <= MAX_CONTEXT_CHARS {
            break;
        }
    }
    text
}

fn loc(f: &Fact) -> String {
    format!("{}:{}", f.span.file, f.span.line_start)
}

fn ids(v: &[codeviz_core::facts::FactId]) -> String {
    v.iter().map(|i| i.as_str()).collect::<Vec<_>>().join(", ")
}

fn render(ctx: &SynthContext<'_>, cap: usize) -> String {
    let p = ctx.profile;
    let draft_nodes: BTreeSet<&str> = ctx.draft.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut s = String::new();
    let _ = writeln!(s, "# Repository: {}", ctx.repo_name);
    match ctx.flow {
        Some(flow) => {
            let _ = write!(s, "Diagram: workflow of the `{}` flow", flow.name);
        }
        None => {
            let _ = write!(s, "Diagram: {}, depth {}", ctx.kind.as_str(), ctx.depth);
        }
    }
    if let Some(f) = ctx.focus {
        let _ = write!(
            s,
            ", focused on `{f}` (draw only the focused units and what they connect to)"
        );
    }
    s.push_str("\n\n");

    // Units, keyed by the draft node id the model should reuse.
    let units: Vec<_> = p
        .units
        .iter()
        .filter(|u| ctx.focus.is_none() || draft_nodes.contains(unit_node_id(u).as_str()))
        .collect();
    s.push_str("## Deployable units\n");
    for u in &units {
        let mut parts = vec![format!("{:?}", u.kind).to_lowercase()];
        if !u.languages.is_empty() {
            parts.push(u.languages.join("/"));
        }
        if !u.frameworks.is_empty() {
            parts.push(u.frameworks.join(", "));
        }
        if let Some(path) = &u.path {
            parts.push(format!("path {path}/"));
        }
        if let Some(img) = &u.image {
            parts.push(format!("image {img}"));
        }
        if let Some(c) = &u.compose_file {
            parts.push(format!("compose {c}"));
        }
        let _ = writeln!(
            s,
            "- `{}` \"{}\": {} [evidence: {}]",
            unit_node_id(u),
            u.name,
            parts.join(" · "),
            ids(&u.evidence)
        );
    }

    s.push_str("\n## Infrastructure\n");
    if p.components.is_empty() {
        s.push_str("(none found)\n");
    }
    for c in &p.components {
        let node = ctx
            .draft
            .nodes
            .iter()
            .find(|n| n.evidence.iter().any(|e| c.evidence.contains(e)))
            .map(|n| n.id.as_str())
            .unwrap_or("-");
        let version = c
            .version
            .as_deref()
            .map(|v| format!(" {v}"))
            .unwrap_or_default();
        let _ = writeln!(
            s,
            "- `{node}` {:?} \"{}\": {}{version} [evidence: {}]",
            c.kind,
            c.name,
            c.tech,
            ids(&c.evidence)
        );
    }

    if let Some(flow) = ctx.flow {
        s.push_str(
            "\n## The flow, traced by static analysis\n\
             One step per line: `[fact id] what happens (file:line)`. Indentation shows what a step leads to.\n",
        );
        s.push_str(flow.steps);
        s.push('\n');
        answered_section(&mut s, ctx);
        draft_section(&mut s, ctx);
        return s;
    }

    if !p.links.is_empty() {
        s.push_str("\n## Links found by static analysis\n");
        for l in &p.links {
            let via: Vec<String> = l
                .via
                .iter()
                .map(|v| format!("{v:?}").to_lowercase())
                .collect();
            let label = l
                .label
                .as_deref()
                .map(|l| format!(" \"{l}\""))
                .unwrap_or_default();
            let _ = writeln!(
                s,
                "- {} -> {}{label} (via {}) [evidence: {}]",
                l.from,
                l.to,
                via.join(", "),
                ids(&l.evidence)
            );
        }
    }

    // Code facts per unit.
    let mut by_unit: BTreeMap<&str, Vec<&Fact>> = BTreeMap::new();
    for f in &ctx.facts.facts {
        if !f.kind.is_code() {
            continue;
        }
        let unit = f
            .scope
            .as_deref()
            .and_then(|sc| sc.strip_prefix("unit:"))
            .unwrap_or("(no unit)");
        by_unit.entry(unit).or_default().push(f);
    }
    let shown: BTreeSet<&str> = units.iter().map(|u| u.id.as_str()).collect();
    let mut any = false;
    for (unit, facts) in &by_unit {
        if ctx.focus.is_some() && !shown.contains(unit) {
            continue;
        }
        if !any {
            s.push_str("\n## Code facts by unit\n");
            any = true;
        }
        let _ = writeln!(s, "\n### {unit}");
        unit_facts(&mut s, facts, cap);
    }

    answered_section(&mut s, ctx);
    if !p.assumptions.is_empty() {
        s.push_str("\n## Assumptions the analysis made\n");
        for a in &p.assumptions {
            let _ = writeln!(s, "- {a}");
        }
    }

    excerpts(&mut s, ctx);
    draft_section(&mut s, ctx);
    s
}

fn answered_section(s: &mut String, ctx: &SynthContext<'_>) {
    if ctx.answered.is_empty() {
        return;
    }
    s.push_str("\n## Answered questions (do not ask these again)\n");
    for a in ctx.answered {
        let _ = writeln!(
            s,
            "- `{}` {} -> {} ({:?})",
            a.id, a.text, a.answer, a.source
        );
    }
}

fn draft_section(s: &mut String, ctx: &SynthContext<'_>) {
    s.push_str(if ctx.flow.is_some() {
        "\n## Facts-only draft (reuse its ids; improve labels and steps)\n"
    } else {
        "\n## Facts-only draft (reuse its ids; improve names, grouping and edges)\n"
    });
    let draft = serde_json::to_string(ctx.draft).unwrap_or_default();
    s.push_str(&draft);
    s.push('\n');
    if ctx.final_pass {
        s.push_str(
            "\nThe questions above have been answered. Draw the final diagram and leave `questions` empty.\n",
        );
    }
}

fn unit_facts(s: &mut String, facts: &[&Fact], cap: usize) {
    let mut sections: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for f in facts {
        let (section, line) = match &f.kind {
            FactKind::Route {
                method,
                path,
                handler,
                framework,
                ..
            } => (
                "Routes",
                format!(
                    "{method} {path}{} ({framework})",
                    handler
                        .as_deref()
                        .map(|h| format!(" -> {h}"))
                        .unwrap_or_default()
                ),
            ),
            FactKind::Mount { prefix, target, .. } => {
                ("Mounts", format!("{target} under {prefix}"))
            }
            FactKind::OutboundCall {
                protocol,
                target,
                method,
                client,
            } => (
                "Outbound calls",
                format!(
                    "{protocol} {}{target} via {client}",
                    method
                        .as_deref()
                        .map(|m| format!("{m} "))
                        .unwrap_or_default()
                ),
            ),
            FactKind::DataAccess { store, op, entity } => (
                "Data access",
                format!(
                    "{op} {store}{}",
                    entity
                        .as_deref()
                        .map(|e| format!(" {e}"))
                        .unwrap_or_default()
                ),
            ),
            FactKind::Message {
                system,
                topic,
                direction,
            } => (
                "Messaging",
                format!(
                    "{} {system} {topic}",
                    match direction {
                        MessageDirection::Produce => "produce",
                        MessageDirection::Consume => "consume",
                    }
                ),
            ),
            FactKind::Auth { mechanism, detail } => (
                "Auth",
                format!(
                    "{mechanism}{}",
                    detail
                        .as_deref()
                        .map(|d| format!(" ({d})"))
                        .unwrap_or_default()
                ),
            ),
            // UI structure belongs to workflow diagrams.
            FactKind::Stack { .. }
            | FactKind::Navigation { .. }
            | FactKind::UiAction { .. }
            | FactKind::Component { .. }
            | FactKind::Function { .. } => continue,
        };
        sections
            .entry(section)
            .or_default()
            .push(format!("- [{}] {line} ({})", f.id, loc(f)));
    }
    for (name, lines) in sections {
        let _ = writeln!(s, "{name} ({}):", lines.len());
        for l in lines.iter().take(cap) {
            let _ = writeln!(s, "{l}");
        }
        if lines.len() > cap {
            let _ = writeln!(s, "- (+{} more not shown)", lines.len() - cap);
        }
    }
}

/// Lines `from..=to` of one file and the facts they show.
type Window<'a> = (u32, u32, Vec<&'a str>);

/// Short excerpts around outbound calls that no draft edge accounts for.
/// Overlapping windows in one file are merged.
fn excerpts(s: &mut String, ctx: &SynthContext<'_>) {
    let cited: BTreeSet<&str> = ctx
        .draft
        .edges
        .iter()
        .flat_map(|e| e.evidence.iter().map(|i| i.as_str()))
        .collect();
    // file -> merged (from, to, fact ids) windows, in fact order.
    let mut windows: BTreeMap<&str, Vec<Window>> = BTreeMap::new();
    let unresolved = ctx
        .facts
        .facts
        .iter()
        .filter(|f| matches!(f.kind, FactKind::OutboundCall { .. }))
        .filter(|f| !cited.contains(f.id.as_str()))
        .take(MAX_EXCERPTS);
    for f in unresolved {
        let line = f.span.line_start.max(1);
        let (from, to) = (
            line.saturating_sub(EXCERPT_RADIUS).max(1),
            line + EXCERPT_RADIUS,
        );
        let list = windows.entry(f.span.file.as_str()).or_default();
        match list.iter_mut().find(|w| from <= w.1 + 1 && to + 1 >= w.0) {
            Some(w) => {
                w.0 = w.0.min(from);
                w.1 = w.1.max(to);
                w.2.push(f.id.as_str());
            }
            None => list.push((from, to, vec![f.id.as_str()])),
        }
    }
    let mut header = false;
    for (file, list) in windows {
        let Ok(text) = std::fs::read_to_string(ctx.root.join(file)) else {
            continue;
        };
        let lines: Vec<&str> = text.lines().collect();
        for (from, to, ids) in list {
            if !header {
                s.push_str("\n## Code around unresolved outbound calls\n");
                header = true;
            }
            let to = to.min(lines.len() as u32);
            let _ = writeln!(s, "\n[{}] {file}:{from}-{to}\n```", ids.join(", "));
            for n in from..=to {
                let l: String = lines
                    .get(n as usize - 1)
                    .copied()
                    .unwrap_or_default()
                    .chars()
                    .take(MAX_LINE_CHARS)
                    .collect();
                let _ = writeln!(s, "{n:>4} {l}");
            }
            s.push_str("```\n");
        }
    }
}
