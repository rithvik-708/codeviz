//! Host mode: the host agent (Claude Code, Codex) writes the Graph IR itself
//! instead of a model called by codeviz. [`draft`] gives it what a model
//! would see; [`render`] checks its diagram as strictly as a model's, with no
//! repair turn and no fall back, and draws it.

use std::collections::BTreeMap;

use crate::clarify;
use crate::error::CoreError;
use crate::fallback::{self, FallbackOptions};
use crate::ir::{Answered, Diagram, DiagramKind};
use crate::pipeline::{self, Analysis, Finished, RunConfig, RunResult, Stages};
use crate::stack::StackProfile;
use crate::synth::{self, FlowContext, SynthContext};
use crate::workflow::{self, FlowSummary};

/// The facts-only draft of a diagram, and what a model would be told.
#[derive(Debug, Clone)]
pub struct HostDraft {
    pub analysis: Analysis,
    pub run_id: String,
    /// The deterministic diagram: ids the host should reuse.
    pub draft: Diagram,
    /// The same draft without `[names]`, to carry overrides by node id.
    detected: Diagram,
    /// Saved or defaulted answers to the stack questions.
    pub answered: Vec<Answered>,
    /// Workflow: the flow drafted, its steps, and every candidate flow.
    pub flow: Option<String>,
    pub steps: String,
    pub flows: Vec<FlowSummary>,
    pub notes: Vec<String>,
}

impl HostDraft {
    /// The synthesis context for this draft (no answers asked this run).
    pub fn context<'a>(&'a self, cfg: &'a RunConfig) -> SynthContext<'a> {
        SynthContext {
            kind: cfg.kind,
            repo_name: &self.analysis.index.name,
            root: &cfg.root,
            profile: &self.analysis.profile,
            facts: &self.analysis.facts,
            focus: match cfg.kind {
                DiagramKind::System => cfg.focus.as_deref(),
                DiagramKind::Workflow => None,
            },
            depth: cfg.depth,
            answered: &self.answered,
            draft: &self.draft,
            flow: self.flow.as_deref().map(|name| FlowContext {
                name,
                steps: &self.steps,
            }),
            final_pass: false,
        }
    }

    /// The profile used to check for missing stores (unfocused system only).
    fn check_profile(&self, cfg: &RunConfig) -> Option<&StackProfile> {
        (cfg.kind == DiagramKind::System && cfg.focus.is_none()).then_some(&self.analysis.profile)
    }
}

/// Analyze and draw the facts-only draft. Workflow without `cfg.flow`
/// drafts the best candidate flow.
pub fn draft(cfg: &RunConfig, stages: &Stages<'_>) -> Result<HostDraft, CoreError> {
    let analysis = pipeline::analyze(cfg, stages)?;
    let run_id = pipeline::run_id(cfg, &analysis.index)?;
    let questions = &analysis.profile.questions;
    let saved = clarify::normalize(&cfg.config.answers, questions);
    let opts = FallbackOptions {
        repo_name: &analysis.index.name,
        names: Some(&cfg.config.names),
        answers: Some(&saved),
    };
    let plain = FallbackOptions {
        names: None,
        ..opts.clone()
    };
    let (system, _) = fallback::system_diagram(&analysis.profile, &analysis.facts, &opts);
    let (system_plain, _) = fallback::system_diagram(&analysis.profile, &analysis.facts, &plain);
    let mut notes = Vec::new();

    let (draft, detected, answered, flow, steps, flows) = match cfg.kind {
        DiagramKind::System => {
            let mut draft = system;
            if let Some(focus) = &cfg.focus {
                draft =
                    fallback::apply_focus(&draft, &analysis.profile, focus).ok_or_else(|| {
                        let known: Vec<&str> = analysis
                            .profile
                            .units
                            .iter()
                            .map(|u| u.name.as_str())
                            .collect();
                        CoreError::Unsupported(format!(
                            "focus `{focus}` matched nothing; units: {}",
                            known.join(", ")
                        ))
                    })?;
            }
            let mut answered = clarify::answered(questions, &saved, &BTreeMap::new());
            answered.extend(clarify::earlier_model_answers(&saved, questions));
            (draft, system_plain, answered, None, String::new(), vec![])
        }
        DiagramKind::Workflow => {
            let app = workflow::App::new(&analysis.profile, &analysis.facts, &analysis.targets);
            let flows = app.candidates(cfg.focus.as_deref());
            if flows.is_empty() {
                return Err(pipeline::no_flows(cfg));
            }
            let flow = match &cfg.flow {
                Some(name) => workflow::find_flow(&flows, name).ok_or_else(|| {
                    let names: Vec<&str> = flows.iter().map(|f| f.name()).collect();
                    CoreError::Unsupported(format!(
                        "no flow named `{name}`; found: {}",
                        names.join(", ")
                    ))
                })?,
                None => {
                    if flows.len() > 1 {
                        notes.push(format!(
                            "{} flows were found; drafted `{}`, the first. Pass `flow` to pick another.",
                            flows.len(),
                            flows[0].name()
                        ));
                    }
                    &flows[0]
                }
            };
            let drawn = workflow::draw::diagram(&app, flow, &system, &analysis.index.name);
            let detected =
                workflow::draw::diagram(&app, flow, &system_plain, &analysis.index.name).diagram;
            let summaries = flows.iter().map(|f| f.summary.clone()).collect();
            (
                drawn.diagram,
                detected,
                vec![],
                Some(flow.name().to_string()),
                drawn.steps,
                summaries,
            )
        }
    };
    Ok(HostDraft {
        analysis,
        run_id,
        draft,
        detected,
        answered,
        flow,
        steps,
        flows,
        notes,
    })
}

/// What [`render`] made of the host's diagram.
#[derive(Debug, Clone)]
pub enum Rendered {
    Done(Box<RunResult>),
    /// Validation errors; nothing was written.
    Invalid(Vec<String>),
}

/// Check the host's diagram against the facts and, if it passes, lay it
/// out, render it and write the file. Unlike a model's output it gets no
/// repair turn and no fall back: the host fixes it and calls again.
pub fn render(
    cfg: &RunConfig,
    stages: &Stages<'_>,
    value: &serde_json::Value,
) -> Result<Rendered, CoreError> {
    let h = draft(cfg, stages)?;
    let check_profile = h.check_profile(cfg);
    let mut diagram = match synth::check(value, &h.context(cfg), check_profile) {
        Ok(d) => d,
        Err(errors) => return Ok(Rendered::Invalid(errors)),
    };
    let mut warnings = h.notes.clone();
    if !diagram.questions.is_empty() {
        warnings.push(format!(
            "dropped {} question(s) in the diagram: ask the user, then render again",
            diagram.questions.len()
        ));
        diagram.questions.clear();
    }
    pipeline::apply_names(&mut diagram, &h.detected, &cfg.config.names);
    if cfg.kind == DiagramKind::Workflow {
        workflow::assign_lanes(&mut diagram);
    }
    pipeline::add_default_notes(&mut diagram, &h.answered);
    let out = match &h.flow {
        Some(flow) => pipeline::workflow_output(cfg, stages, flow),
        None => cfg
            .out
            .clone()
            .unwrap_or_else(|| pipeline::default_output(cfg, stages.renderer.extension())),
    };
    let result = pipeline::finish(
        cfg,
        stages,
        &h.analysis,
        Finished {
            run_id: h.run_id.clone(),
            diagram,
            answered: h.answered.clone(),
            check_profile,
            out,
            given: BTreeMap::new(),
            synthesis: "host".into(),
            cached: false,
            warnings,
            flows: h.flows.clone(),
            flow: h.flow.clone(),
        },
    )?;
    Ok(Rendered::Done(Box::new(result)))
}
