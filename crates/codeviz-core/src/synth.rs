//! The synthesis stage: turn `StackProfile + Facts` into a Graph IR diagram.
//!
//! A [`Synthesizer`] (the LLM layer) proposes raw JSON. This module owns the
//! deterministic part around it: parse, normalize, validate, one repair turn,
//! and the fall back to the facts-only diagram when the model's output still
//! fails.

use std::collections::BTreeSet;
use std::path::Path;

use crate::error::StageError;
use crate::facts::Facts;
use crate::fallback;
use crate::ir::{AnswerValue, Answered, Diagram, DiagramKind, Question, QuestionKind, cap_label};
use crate::stack::StackProfile;
use crate::util::slug;
use crate::validate::{self, Severity};

/// Most validation errors quoted in a fallback warning.
const MAX_QUOTED_ERRORS: usize = 5;

/// Everything a synthesizer may look at. It never sees raw files except
/// through `root` for short excerpts around facts.
#[derive(Debug, Clone, Copy)]
pub struct SynthContext<'a> {
    pub kind: DiagramKind,
    pub repo_name: &'a str,
    pub root: &'a Path,
    pub profile: &'a StackProfile,
    pub facts: &'a Facts,
    pub focus: Option<&'a str>,
    pub depth: u8,
    /// Questions already answered (saved, given this run, or defaulted).
    pub answered: &'a [Answered],
    /// The deterministic facts-only diagram: ids the model should reuse.
    pub draft: &'a Diagram,
    /// Workflow: the flow to draw, and its steps as found in the code.
    pub flow: Option<FlowContext<'a>>,
    /// True on the second synthesis after model-raised questions were answered.
    pub final_pass: bool,
}

/// The flow a workflow diagram is about.
#[derive(Debug, Clone, Copy)]
pub struct FlowContext<'a> {
    pub name: &'a str,
    /// One line per step with fact ids (see `workflow::draw::Drawn::steps`).
    pub steps: &'a str,
}

/// Feedback for the one repair turn.
#[derive(Debug, Clone, Copy)]
pub struct Repair<'a> {
    /// The model's previous output.
    pub previous: &'a serde_json::Value,
    pub errors: &'a [String],
}

/// One model response.
#[derive(Debug, Clone, PartialEq)]
pub struct Proposal {
    pub value: serde_json::Value,
    /// Served from the response cache without a model call.
    pub cached: bool,
}

pub trait Synthesizer: Send + Sync {
    /// e.g. "anthropic:claude-opus-5-5".
    fn name(&self) -> String;
    fn propose(
        &self,
        ctx: &SynthContext<'_>,
        repair: Option<&Repair<'_>>,
    ) -> Result<Proposal, StageError>;
    /// Forget a cached response that was finally rejected, so the next run
    /// asks the model again instead of replaying the same failure.
    fn discard(&self, _ctx: &SynthContext<'_>, _repair: Option<&Repair<'_>>) {}
}

/// Result of [`synthesize`].
#[derive(Debug, Clone)]
pub struct Synthesized {
    pub diagram: Diagram,
    /// "facts-only", a synthesizer name, or "facts-only (fallback)".
    pub source: String,
    /// The model produced the diagram (after at most one repair).
    pub used_model: bool,
    /// Every model response came from the cache.
    pub cached: bool,
    /// Model-raised questions, already filtered (see [`usable_questions`]).
    pub questions: Vec<Question>,
    pub warnings: Vec<String>,
}

/// Run the model, validate, repair once, and fall back to `ctx.draft`.
///
/// `check_profile` is passed to validation (None for focused diagrams, which
/// leave out unrelated stores on purpose).
pub fn synthesize(
    synth: &dyn Synthesizer,
    ctx: &SynthContext<'_>,
    check_profile: Option<&StackProfile>,
) -> Synthesized {
    let name = synth.name();
    let fallback = |warning: String| Synthesized {
        diagram: ctx.draft.clone(),
        source: "facts-only (fallback)".into(),
        used_model: false,
        cached: false,
        questions: vec![],
        warnings: vec![warning],
    };

    let first = match synth.propose(ctx, None) {
        Ok(p) => p,
        Err(e) => {
            return fallback(format!(
                "{name} failed ({e}); drew the facts-only diagram instead"
            ));
        }
    };
    let mut cached = first.cached;
    let errors = match check(&first.value, ctx, check_profile) {
        Ok(d) => return accept(d, name, cached, ctx),
        Err(errors) => errors,
    };

    let repair = Repair {
        previous: &first.value,
        errors: &errors,
    };
    let second = match synth.propose(ctx, Some(&repair)) {
        Ok(p) => p,
        Err(e) => {
            synth.discard(ctx, None);
            return fallback(format!(
                "{name} output failed validation ({}), and the repair call failed ({e}); drew the facts-only diagram instead",
                quote(&errors)
            ));
        }
    };
    cached &= second.cached;
    match check(&second.value, ctx, check_profile) {
        Ok(d) => {
            let mut s = accept(d, name, cached, ctx);
            s.warnings.push(format!(
                "first model output failed validation ({}); the repair turn fixed it",
                quote(&errors)
            ));
            s
        }
        Err(again) => {
            synth.discard(ctx, Some(&repair));
            synth.discard(ctx, None);
            fallback(format!(
                "{name} output failed validation twice ({}); drew the facts-only diagram instead",
                quote(&again)
            ))
        }
    }
}

fn accept(mut d: Diagram, name: String, cached: bool, ctx: &SynthContext<'_>) -> Synthesized {
    let questions = usable_questions(std::mem::take(&mut d.questions), ctx.answered);
    Synthesized {
        diagram: d,
        source: name,
        used_model: true,
        cached,
        questions,
        warnings: vec![],
    }
}

fn quote(errors: &[String]) -> String {
    let mut s = errors
        .iter()
        .take(MAX_QUOTED_ERRORS)
        .cloned()
        .collect::<Vec<_>>()
        .join("; ");
    if errors.len() > MAX_QUOTED_ERRORS {
        s.push_str(&format!("; +{} more", errors.len() - MAX_QUOTED_ERRORS));
    }
    s
}

/// Parse, normalize and validate one model response (or a host agent's
/// diagram), with the draft's focus applied.
pub fn check(
    value: &serde_json::Value,
    ctx: &SynthContext<'_>,
    profile: Option<&StackProfile>,
) -> Result<Diagram, Vec<String>> {
    let mut d: Diagram = serde_json::from_value(value.clone())
        .map_err(|e| vec![format!("output does not match the Diagram schema: {e}")])?;
    normalize(&mut d, ctx.kind);
    if d.nodes.is_empty() && !ctx.draft.nodes.is_empty() {
        return Err(vec!["the diagram has no nodes".into()]);
    }
    if let Some(focus) = ctx.focus {
        // Model output gets the same narrowing as the draft.
        d = fallback::apply_focus(&d, ctx.profile, focus).ok_or_else(|| {
            vec![format!(
                "no node matches the focus `{focus}`; reuse the draft's node ids"
            )]
        })?;
    }
    let errors: Vec<String> = validate::validate(&d, ctx.facts, profile)
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| i.message)
        .collect();
    if errors.is_empty() {
        Ok(d)
    } else {
        Err(errors)
    }
}

/// Fix what needs no model judgment, so it does not cost the repair turn:
/// the diagram kind, id spelling (`Svc_Orders` becomes `svc-orders`
/// everywhere), label length, whitespace and duplicate evidence. Workflow
/// lanes follow node kinds, so they are assigned here, not by the model.
pub fn normalize(d: &mut Diagram, kind: DiagramKind) {
    d.kind = kind;
    d.title = d.title.trim().to_string();
    let fix = |id: &str| {
        if validate::is_valid_id(id) {
            id.to_string()
        } else {
            slug(id)
        }
    };
    for g in &mut d.groups {
        g.id = fix(&g.id);
    }
    for n in &mut d.nodes {
        n.id = fix(&n.id);
        n.group = n.group.as_deref().map(fix);
    }
    for e in &mut d.edges {
        e.id = fix(&e.id);
        e.from = fix(&e.from);
        e.to = fix(&e.to);
    }
    for g in &mut d.groups {
        g.label = cap_label(g.label.trim());
    }
    for n in &mut d.nodes {
        n.label = cap_label(n.label.trim());
        n.tech = n
            .tech
            .take()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        n.group = n.group.take().filter(|g| !g.trim().is_empty());
        dedupe(&mut n.evidence);
    }
    for e in &mut d.edges {
        e.label = e
            .label
            .take()
            .map(|l| cap_label(l.trim()))
            .filter(|l| !l.is_empty());
        dedupe(&mut e.evidence);
    }
    d.notes.retain(|n| !n.trim().is_empty());
    if kind == DiagramKind::Workflow {
        crate::workflow::assign_lanes(d);
    }
}

fn dedupe<T: Ord + Clone>(v: &mut Vec<T>) {
    let mut seen = BTreeSet::new();
    v.retain(|x| seen.insert(x.clone()));
}

/// Keep only well-formed model questions whose id is not answered yet.
pub fn usable_questions(questions: Vec<Question>, answered: &[Answered]) -> Vec<Question> {
    let mut seen: BTreeSet<String> = answered.iter().map(|a| a.id.clone()).collect();
    questions
        .into_iter()
        .filter(|q| !q.id.trim().is_empty() && !q.text.trim().is_empty())
        .filter(well_formed)
        .filter(|q| seen.insert(q.id.clone()))
        .collect()
}

fn well_formed(q: &Question) -> bool {
    let n = q.options.len() as u32;
    match (q.kind, &q.default) {
        (QuestionKind::SingleChoice, AnswerValue::Index(i)) => n >= 2 && *i < n,
        (QuestionKind::MultiChoice, AnswerValue::Indices(is)) => {
            n >= 2 && is.iter().all(|i| *i < n)
        }
        (QuestionKind::Text, AnswerValue::Text(_)) => true,
        (QuestionKind::Confirm, AnswerValue::Bool(_)) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::facts::{Fact, FactId, FactKind, Span};
    use crate::ir::{Edge, EdgeKind, Node, NodeKind};
    use std::sync::Mutex;

    fn facts() -> Facts {
        Facts::new(vec![Fact {
            id: FactId::derive(&["call"]),
            span: Span::line("src/a.py", 3),
            scope: None,
            kind: FactKind::OutboundCall {
                protocol: "http".into(),
                target: "http://b".into(),
                method: None,
                client: "requests".into(),
            },
        }])
    }

    fn diagram(evidence: Vec<FactId>) -> Diagram {
        Diagram {
            kind: DiagramKind::System,
            title: "t".into(),
            groups: vec![],
            nodes: vec![
                Node {
                    id: "a".into(),
                    label: "A".into(),
                    kind: NodeKind::Service,
                    tech: None,
                    group: None,
                    description: None,
                    evidence: vec![],
                },
                Node {
                    id: "b".into(),
                    label: "B".into(),
                    kind: NodeKind::Service,
                    tech: None,
                    group: None,
                    description: None,
                    evidence: vec![],
                },
            ],
            edges: vec![Edge {
                id: "e1".into(),
                from: "a".into(),
                to: "b".into(),
                label: None,
                kind: EdgeKind::Sync,
                evidence,
            }],
            notes: vec![],
            questions: vec![],
        }
    }

    /// Replays responses in order and records repair errors.
    struct Scripted {
        responses: Mutex<Vec<Result<serde_json::Value, String>>>,
        repairs: Mutex<Vec<Vec<String>>>,
    }

    impl Scripted {
        fn new(r: Vec<Result<serde_json::Value, String>>) -> Self {
            Scripted {
                responses: Mutex::new(r.into_iter().rev().collect()),
                repairs: Mutex::new(vec![]),
            }
        }
    }

    impl Synthesizer for Scripted {
        fn name(&self) -> String {
            "fake:model".into()
        }
        fn propose(
            &self,
            _: &SynthContext<'_>,
            repair: Option<&Repair<'_>>,
        ) -> Result<Proposal, StageError> {
            if let Some(r) = repair {
                self.repairs.lock().unwrap().push(r.errors.to_vec());
            }
            match self.responses.lock().unwrap().pop() {
                Some(Ok(value)) => Ok(Proposal {
                    value,
                    cached: false,
                }),
                Some(Err(e)) => Err(StageError::new("synthesize", e)),
                None => panic!("unexpected call"),
            }
        }
    }

    fn run(s: &Scripted, facts: &Facts) -> Synthesized {
        let profile = StackProfile::default();
        let draft = diagram(vec![]);
        let ctx = SynthContext {
            kind: DiagramKind::System,
            repo_name: "r",
            root: Path::new("."),
            profile: &profile,
            facts,
            focus: None,
            depth: 1,
            answered: &[],
            draft: &draft,
            flow: None,
            final_pass: false,
        };
        synthesize(s, &ctx, None)
    }

    #[test]
    fn valid_output_is_used() {
        let f = facts();
        let id = f.facts[0].id.clone();
        let s = Scripted::new(vec![Ok(serde_json::to_value(diagram(vec![id])).unwrap())]);
        let out = run(&s, &f);
        assert!(out.used_model);
        assert_eq!(out.source, "fake:model");
        assert!(out.warnings.is_empty());
        assert!(!out.diagram.edges[0].is_inferred());
    }

    #[test]
    fn one_repair_turn_gets_the_errors() {
        let f = facts();
        let id = f.facts[0].id.clone();
        let bad = diagram(vec![FactId("fdeadbeef000".into())]);
        let good = diagram(vec![id]);
        let s = Scripted::new(vec![
            Ok(serde_json::to_value(bad).unwrap()),
            Ok(serde_json::to_value(good).unwrap()),
        ]);
        let out = run(&s, &f);
        assert!(out.used_model);
        let repairs = s.repairs.lock().unwrap();
        assert_eq!(repairs.len(), 1);
        assert!(repairs[0][0].contains("unknown fact"), "{repairs:?}");
        assert!(out.warnings[0].contains("repair turn fixed it"));
    }

    #[test]
    fn two_failures_fall_back_and_say_why() {
        let f = facts();
        let s = Scripted::new(vec![
            Ok(serde_json::json!({"nope": 1})),
            Ok(serde_json::json!({"still": "wrong"})),
        ]);
        let out = run(&s, &f);
        assert!(!out.used_model);
        assert_eq!(out.source, "facts-only (fallback)");
        assert!(out.warnings[0].contains("failed validation twice"));
        assert!(out.warnings[0].contains("Diagram schema"));
    }

    #[test]
    fn provider_errors_fall_back_without_repair() {
        let f = facts();
        let s = Scripted::new(vec![Err("HTTP 529 overloaded".into())]);
        let out = run(&s, &f);
        assert!(!out.used_model);
        assert!(out.warnings[0].contains("HTTP 529"));
        assert!(s.repairs.lock().unwrap().is_empty());
    }

    #[test]
    fn long_labels_are_capped_not_repaired() {
        let f = facts();
        let mut d = diagram(vec![]);
        d.nodes[0].label = "x".repeat(60);
        d.kind = DiagramKind::Workflow; // corrected to the requested kind
        let s = Scripted::new(vec![Ok(serde_json::to_value(d).unwrap())]);
        let out = run(&s, &f);
        assert!(out.used_model, "{:?}", out.warnings);
        assert_eq!(out.diagram.kind, DiagramKind::System);
        assert_eq!(out.diagram.nodes[0].label.chars().count(), 40);
    }

    #[test]
    fn ids_are_slugged_consistently_and_empty_output_is_repaired() {
        let f = facts();
        let mut d = diagram(vec![]);
        d.nodes[0].id = "Svc_A".into();
        d.edges[0].from = "Svc_A".into();
        let mut empty = diagram(vec![]);
        empty.nodes.clear();
        empty.edges.clear();
        let s = Scripted::new(vec![
            Ok(serde_json::to_value(empty).unwrap()),
            Ok(serde_json::to_value(d).unwrap()),
        ]);
        let out = run(&s, &f);
        assert!(out.used_model, "{:?}", out.warnings);
        assert_eq!(out.diagram.nodes[0].id, "svc-a");
        assert_eq!(out.diagram.edges[0].from, "svc-a");
        assert!(s.repairs.lock().unwrap()[0][0].contains("no nodes"));
    }

    #[test]
    fn malformed_and_answered_questions_are_dropped() {
        let q = |id: &str, kind, options: &[&str], default| Question {
            id: id.into(),
            text: "?".into(),
            kind,
            options: options.iter().map(|s| s.to_string()).collect(),
            default,
            evidence: vec![],
        };
        let answered = vec![Answered {
            id: "done".into(),
            text: "?".into(),
            answer: "x".into(),
            source: crate::ir::AnswerSource::Saved,
        }];
        let qs = vec![
            q(
                "ok",
                QuestionKind::SingleChoice,
                &["a", "b"],
                AnswerValue::Index(1),
            ),
            q(
                "range",
                QuestionKind::SingleChoice,
                &["a", "b"],
                AnswerValue::Index(2),
            ),
            q("kind", QuestionKind::Confirm, &[], AnswerValue::Index(0)),
            q("done", QuestionKind::Confirm, &[], AnswerValue::Bool(true)),
            q("ok", QuestionKind::Confirm, &[], AnswerValue::Bool(true)),
            q(
                "txt",
                QuestionKind::Text,
                &[],
                AnswerValue::Text("x".into()),
            ),
        ];
        let ids: Vec<String> = usable_questions(qs, &answered)
            .into_iter()
            .map(|q| q.id)
            .collect();
        assert_eq!(ids, ["ok", "txt"]);
    }
}
