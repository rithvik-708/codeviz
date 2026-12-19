//! Pipeline orchestration over injected stages:
//! scan → infer → extract → clarify → synthesize → validate → layout → render.
//!
//! Stage implementations live in their own crates and are passed in through
//! [`Stages`], which keeps `codeviz-core` free of dependencies on them.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cache::Cache;
use crate::clarify::{self, Clarifier, MAX_QUESTIONS, RUNS_NAMESPACE, RunRecord};
use crate::config::Config;
use crate::error::{CoreError, StageError};
use crate::facts::Facts;
use crate::fallback::{self, FallbackOptions};
use crate::ir::{AnswerSource, AnswerValue, Answered, Diagram, DiagramKind, Question};
use crate::layout::{Layout, Layouter, Previous};
use crate::repo::RepoIndex;
use crate::stack::StackProfile;
use crate::synth::{self, FlowContext, SynthContext, Synthesizer};
use crate::validate::{self, Severity};
use crate::workflow;

pub trait Scanner: Send + Sync {
    /// Walk `root` and index every relevant file. `ignore` holds extra globs.
    fn scan(&self, root: &Path, ignore: &[String]) -> Result<RepoIndex, StageError>;
}

pub trait StackInferrer: Send + Sync {
    fn infer(&self, index: &RepoIndex) -> Result<(StackProfile, Facts), StageError>;
}

pub trait FactExtractor: Send + Sync {
    fn extract(&self, index: &RepoIndex, profile: &StackProfile) -> Result<Facts, StageError>;
}

/// Extractor that finds nothing. Used until code-level extractors are wired in.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoExtractor;

impl FactExtractor for NoExtractor {
    fn extract(&self, _: &RepoIndex, _: &StackProfile) -> Result<Facts, StageError> {
        Ok(Facts::default())
    }
}

/// Everything a renderer needs to write one diagram file.
#[derive(Debug, Clone, Copy)]
pub struct RenderInput<'a> {
    pub diagram: &'a Diagram,
    pub layout: &'a Layout,
    /// Where codeviz itself placed each box; equal to `layout` unless the
    /// user moved some.
    pub placed: &'a Layout,
    pub facts: &'a Facts,
    pub answered: &'a [Answered],
    /// The file being replaced, as read by [`Renderer::read_previous`].
    pub previous: &'a Previous,
}

pub trait Renderer: Send + Sync {
    /// File extension of the output, without the dot.
    fn extension(&self) -> &str;
    fn render(&self, input: &RenderInput<'_>) -> Result<String, StageError>;
    /// Read the file a re-run replaces. The default keeps nothing.
    fn read_previous(&self, _text: &str) -> Result<Previous, StageError> {
        Ok(Previous::default())
    }
}

/// The concrete stage implementations used by a run.
#[derive(Clone, Copy)]
pub struct Stages<'a> {
    pub scanner: &'a dyn Scanner,
    pub inferrer: &'a dyn StackInferrer,
    pub extractor: &'a dyn FactExtractor,
    pub layouter: &'a dyn Layouter,
    pub renderer: &'a dyn Renderer,
    /// The model. None draws the facts-only diagram.
    pub synthesizer: Option<&'a dyn Synthesizer>,
    /// Asks clarifying questions. None uses the defaults.
    pub clarifier: Option<&'a dyn Clarifier>,
}

#[derive(Debug, Clone)]
pub struct RunConfig {
    /// Repo root to analyze.
    pub root: PathBuf,
    pub kind: DiagramKind,
    pub focus: Option<String>,
    /// 1 = deployable units, 2 = + modules, 3 = + key classes.
    pub depth: u8,
    /// Output file. Defaults to `<root>/<output_dir>/<kind>.drawio`.
    pub out: Option<PathBuf>,
    pub no_llm: bool,
    pub non_interactive: bool,
    pub config: Config,
    /// Where paused runs are recorded for `codeviz answer`. None records nothing.
    pub cache_dir: Option<PathBuf>,
    /// Workflow: the flow to draw (`--flow`). None lists the flows and asks.
    pub flow: Option<String>,
}

impl RunConfig {
    pub fn new(root: impl Into<PathBuf>, kind: DiagramKind) -> Self {
        RunConfig {
            root: root.into(),
            kind,
            focus: None,
            depth: 1,
            out: None,
            no_llm: true,
            non_interactive: true,
            config: Config::default(),
            cache_dir: None,
            flow: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Done,
    /// Paused at the clarify step; resume with the `run_id` and answers.
    NeedsInput,
}

/// Outcome of a run. The same shape is returned by the CLI (`--json`) and MCP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunResult {
    pub status: RunStatus,
    /// Content-derived id of this run; the key for pause/resume.
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    pub title: String,
    /// "facts-only", the provider:model that synthesized the graph, or
    /// "facts-only (fallback)" when the model's output was rejected.
    pub synthesis: String,
    /// Every model response came from the response cache.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cached: bool,
    pub nodes: usize,
    pub edges: usize,
    pub inferred_edges: usize,
    /// Assumptions and notes, as shown on the legend page.
    pub assumptions: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answered: Vec<Answered>,
    /// Pending questions when `status` is `needs_input`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
    /// `codeviz.toml`, when answers given during this run were saved to it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_answers: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// Workflow: the flow drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<String>,
    /// Workflow: every candidate flow, best first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flows: Vec<workflow::FlowSummary>,
    /// Images exported with `--format` (svg, png), next to the output.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exports: Vec<String>,
    /// An SVG preview for agents (MCP), in the cache directory.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Output of the analysis stages (no model call).
#[derive(Debug, Clone)]
pub struct Analysis {
    pub index: RepoIndex,
    pub profile: StackProfile,
    pub facts: Facts,
    /// What each code fact was linked to (a component or another unit).
    pub targets: crate::enrich::Targets,
}

/// Run scan, infer and extract.
pub fn analyze(cfg: &RunConfig, stages: &Stages<'_>) -> Result<Analysis, CoreError> {
    let index = stages.scanner.scan(&cfg.root, &cfg.config.ignore)?;
    let (mut profile, mut facts) = stages.inferrer.infer(&index)?;
    let code = stages.extractor.extract(&index, &profile)?;
    let targets = crate::enrich::enrich(&mut profile, &code);
    facts.extend(code);
    Ok(Analysis {
        index,
        profile,
        facts,
        targets,
    })
}

/// Content-derived run id: same repo content and options give the same id.
pub fn run_id(cfg: &RunConfig, index: &RepoIndex) -> Result<String, CoreError> {
    let config = cfg.config.to_toml()?;
    let fingerprint = index.fingerprint();
    let depth = cfg.depth.to_string();
    let mut parts = vec![
        "run",
        cfg.kind.as_str(),
        &fingerprint,
        cfg.focus.as_deref().unwrap_or(""),
        &depth,
        &config,
    ];
    // Two flows of one repo are two runs.
    if cfg.kind == DiagramKind::Workflow {
        parts.push(cfg.flow.as_deref().unwrap_or(""));
    }
    let key = Cache::key(&parts);
    Ok(key[..16].to_string())
}

/// Default output path for a run.
pub fn default_output(cfg: &RunConfig, extension: &str) -> PathBuf {
    let name = match cfg.kind {
        DiagramKind::System => "system".to_string(),
        DiagramKind::Workflow => "workflow".to_string(),
    };
    cfg.root
        .join(cfg.config.output_dir())
        .join(format!("{name}.{extension}"))
}

/// Run the whole pipeline and write the diagram file.
pub fn run(cfg: &RunConfig, stages: &Stages<'_>) -> Result<RunResult, CoreError> {
    match cfg.kind {
        DiagramKind::System => run_system(cfg, stages),
        DiagramKind::Workflow => run_workflow(cfg, stages),
    }
}

fn run_system(cfg: &RunConfig, stages: &Stages<'_>) -> Result<RunResult, CoreError> {
    let analysis = analyze(cfg, stages)?;
    let run_id = run_id(cfg, &analysis.index)?;
    let mut warnings = Vec::new();
    if cfg.depth > 1 {
        warnings.push(format!(
            "--depth {} needs code-level facts; drew depth 1",
            cfg.depth
        ));
    }

    // Clarify: questions from the stack profile first.
    let profile_questions = &analysis.profile.questions;
    let saved = clarify::normalize(&cfg.config.answers, profile_questions);
    let asked = clarify::ask(
        profile_questions,
        &saved,
        stages.clarifier,
        cfg.non_interactive,
        MAX_QUESTIONS,
    )?;
    if asked.paused {
        return pause(cfg, &run_id, asked.defaulted, &[], warnings, vec![]);
    }
    let mut given = asked.given.clone();
    let mut answers = saved.clone();
    answers.extend(given.clone());
    let mut answered = clarify::answered(profile_questions, &saved, &given);
    answered.extend(clarify::earlier_model_answers(&saved, profile_questions));
    let budget = MAX_QUESTIONS.saturating_sub(asked_count(profile_questions, &saved));

    let opts = FallbackOptions {
        repo_name: &analysis.index.name,
        names: Some(&cfg.config.names),
        answers: Some(&answers),
    };
    let (mut draft, _) = fallback::system_diagram(&analysis.profile, &analysis.facts, &opts);
    let mut check_profile = Some(&analysis.profile);
    if let Some(focus) = &cfg.focus {
        draft = fallback::apply_focus(&draft, &analysis.profile, focus).ok_or_else(|| {
            let known: Vec<&str> = analysis
                .profile
                .units
                .iter()
                .map(|u| u.name.as_str())
                .collect();
            CoreError::Unsupported(format!(
                "--focus `{focus}` matched nothing; units: {}",
                known.join(", ")
            ))
        })?;
        // Focused diagrams deliberately leave out unrelated stores.
        check_profile = None;
    }

    let base = SynthContext {
        kind: cfg.kind,
        repo_name: &analysis.index.name,
        root: &cfg.root,
        profile: &analysis.profile,
        facts: &analysis.facts,
        focus: cfg.focus.as_deref(),
        depth: cfg.depth,
        answered: &[],
        draft: &draft,
        flow: None,
        final_pass: false,
    };
    let round = match model_round(
        cfg,
        stages,
        &base,
        check_profile,
        &answers,
        budget,
        &mut answered,
        &mut given,
        &mut warnings,
    )? {
        Round::Paused(questions, model) => {
            return pause(cfg, &run_id, questions, &model, warnings, vec![]);
        }
        Round::Done(r) => r,
    };
    let mut diagram = round.diagram;
    if round.used_model {
        // Overrides keyed by detected name match the draft's labels
        // before renaming; carry them over by node id.
        let plain = FallbackOptions {
            names: None,
            ..opts.clone()
        };
        let (detected, _) = fallback::system_diagram(&analysis.profile, &analysis.facts, &plain);
        apply_names(&mut diagram, &detected, &cfg.config.names);
    }

    let defaulted: Vec<Question> = profile_questions
        .iter()
        .chain(&round.questions)
        .filter(|q| {
            answered
                .iter()
                .any(|a| a.id == q.id && a.source == AnswerSource::Default)
        })
        .cloned()
        .collect();
    if !defaulted.is_empty()
        && let Err(e) = record(cfg, &run_id, &defaulted, &round.questions, &[], false)
    {
        warnings.push(format!(
            "could not record the run for `codeviz answer`: {e}"
        ));
    }

    if diagram.nodes.is_empty() {
        let msg =
            "nothing to draw: no manifests, compose files, Dockerfiles or source files were found";
        warnings.push(msg.to_string());
        diagram.notes.push(format!("Empty diagram: {msg}."));
    }

    let out = cfg
        .out
        .clone()
        .unwrap_or_else(|| default_output(cfg, stages.renderer.extension()));
    finish(
        cfg,
        stages,
        &analysis,
        Finished {
            run_id,
            diagram,
            answered,
            check_profile,
            out,
            given,
            synthesis: round.synthesis,
            cached: round.cached,
            warnings,
            flows: vec![],
            flow: None,
        },
    )
}

pub use crate::clarify::FLOW_QUESTION;

fn flow_question(flows: &[workflow::Flow]) -> Question {
    Question {
        id: FLOW_QUESTION.into(),
        text: "Several user flows were found. Which one should I draw?".into(),
        kind: crate::ir::QuestionKind::SingleChoice,
        options: flows
            .iter()
            .take(workflow::MAX_FLOW_OPTIONS)
            .map(|f| f.summary.option())
            .collect(),
        default: AnswerValue::Index(0),
        evidence: vec![],
    }
}

fn run_workflow(cfg: &RunConfig, stages: &Stages<'_>) -> Result<RunResult, CoreError> {
    let analysis = analyze(cfg, stages)?;
    let run_id = run_id(cfg, &analysis.index)?;
    let mut warnings = Vec::new();

    // Saved answers about the stack (third-party or internal, names) shape the
    // stores and services a flow reaches, as in the system diagram.
    let saved = clarify::normalize(&cfg.config.answers, &analysis.profile.questions);
    let opts = FallbackOptions {
        repo_name: &analysis.index.name,
        names: Some(&cfg.config.names),
        answers: Some(&saved),
    };
    let (system, _) = fallback::system_diagram(&analysis.profile, &analysis.facts, &opts);
    let app = workflow::App::new(&analysis.profile, &analysis.facts, &analysis.targets);
    let flows = app.candidates(cfg.focus.as_deref());
    let summaries: Vec<workflow::FlowSummary> = flows.iter().map(|f| f.summary.clone()).collect();
    if flows.is_empty() {
        return Err(no_flows(cfg));
    }

    // Which flow: --flow, else the only one, else ask (one question).
    let mut answered: Vec<Answered> = Vec::new();
    let mut defaulted: Vec<Question> = Vec::new();
    let mut asked_flow = 0;
    let flow = match &cfg.flow {
        Some(name) => workflow::find_flow(&flows, name).ok_or_else(|| {
            let names: Vec<&str> = flows.iter().map(|f| f.name()).collect();
            CoreError::Unsupported(format!(
                "no flow named `{name}`; found: {}",
                names.join(", ")
            ))
        })?,
        None if flows.len() == 1 => &flows[0],
        None => {
            let q = flow_question(&flows);
            let qs = std::slice::from_ref(&q);
            let pre = clarify::normalize(&cfg.config.answers, qs);
            let asked = clarify::ask(
                qs,
                &pre,
                stages.clarifier,
                cfg.non_interactive,
                MAX_QUESTIONS,
            )?;
            if asked.paused {
                return pause(cfg, &run_id, asked.defaulted, &[], warnings, summaries);
            }
            asked_flow = usize::from(!pre.contains_key(FLOW_QUESTION));
            let a = clarify::answered(qs, &pre, &asked.given);
            let choice = match pre
                .get(FLOW_QUESTION)
                .or_else(|| asked.given.get(FLOW_QUESTION))
            {
                Some(AnswerValue::Index(i)) => *i as usize,
                _ => 0,
            };
            if a.iter().any(|x| x.source == AnswerSource::Default) {
                defaulted.push(q.clone());
            }
            answered.extend(a);
            &flows[choice.min(flows.len() - 1)]
        }
    };

    let drawn = workflow::draw::diagram(&app, flow, &system, &analysis.index.name);
    let flow_ctx = FlowContext {
        name: flow.name(),
        steps: &drawn.steps,
    };
    let base = SynthContext {
        kind: cfg.kind,
        repo_name: &analysis.index.name,
        root: &cfg.root,
        profile: &analysis.profile,
        facts: &analysis.facts,
        focus: None,
        depth: cfg.depth,
        answered: &[],
        draft: &drawn.diagram,
        flow: Some(flow_ctx),
        final_pass: false,
    };
    let mut answers = saved.clone();
    let mut given = BTreeMap::new();
    let round = match model_round(
        cfg,
        stages,
        &base,
        None,
        &answers,
        MAX_QUESTIONS - asked_flow,
        &mut answered,
        &mut given,
        &mut warnings,
    )? {
        Round::Paused(questions, model) => {
            return pause(cfg, &run_id, questions, &model, warnings, summaries);
        }
        Round::Done(r) => r,
    };
    answers.extend(given.clone());
    let mut diagram = round.diagram;
    if round.used_model {
        // `[names]` wins over the model's labels, as in the system diagram.
        // Overrides keyed by detected name match the draft drawn without them.
        let plain = FallbackOptions {
            names: None,
            ..opts.clone()
        };
        let (system_plain, _) =
            fallback::system_diagram(&analysis.profile, &analysis.facts, &plain);
        let detected = workflow::draw::diagram(&app, flow, &system_plain, &analysis.index.name);
        apply_names(&mut diagram, &detected.diagram, &cfg.config.names);
    }
    workflow::assign_lanes(&mut diagram);
    add_default_notes(&mut diagram, &answered);

    defaulted.extend(
        round
            .questions
            .iter()
            .filter(|q| {
                answered
                    .iter()
                    .any(|a| a.id == q.id && a.source == AnswerSource::Default)
            })
            .cloned(),
    );
    if !defaulted.is_empty()
        && let Err(e) = record(
            cfg,
            &run_id,
            &defaulted,
            &round.questions,
            &summaries,
            false,
        )
    {
        warnings.push(format!(
            "could not record the run for `codeviz answer`: {e}"
        ));
    }

    let out = workflow_output(cfg, stages, flow.name());
    finish(
        cfg,
        stages,
        &analysis,
        Finished {
            run_id,
            diagram,
            answered,
            check_profile: None,
            out,
            given,
            synthesis: round.synthesis,
            cached: round.cached,
            warnings,
            flows: summaries,
            flow: Some(flow.name().to_string()),
        },
    )
}

pub(crate) fn no_flows(cfg: &RunConfig) -> CoreError {
    let scope = cfg
        .focus
        .as_deref()
        .map(|f| format!(" matching --focus `{f}`"))
        .unwrap_or_default();
    CoreError::Unsupported(format!(
        "no user flows found{scope}: no screens (pages, React Router routes) with actions or API calls, and no API routes. `codeviz system` draws the architecture"
    ))
}

/// Where a workflow diagram goes: `--out`, else `workflow-<flow>.drawio`.
pub(crate) fn workflow_output(cfg: &RunConfig, stages: &Stages<'_>, flow: &str) -> PathBuf {
    cfg.out.clone().unwrap_or_else(|| {
        cfg.root
            .join(cfg.config.output_dir())
            .join(format!("workflow-{flow}.{}", stages.renderer.extension()))
    })
}

/// The outcome of synthesis (with any model-raised questions answered).
struct ModelRound {
    diagram: Diagram,
    synthesis: String,
    cached: bool,
    used_model: bool,
    /// Questions the model raised.
    questions: Vec<Question>,
}

enum Round {
    Done(ModelRound),
    /// Paused at the model's questions: (questions to answer, model questions).
    Paused(Vec<Question>, Vec<Question>),
}

/// Synthesize from `base` (its draft when there is no model), ask the
/// questions the model raised within `budget`, and redraw once if an answer
/// changed a default. Answers given here are added to `given`.
#[allow(clippy::too_many_arguments)]
fn model_round(
    cfg: &RunConfig,
    stages: &Stages<'_>,
    base: &SynthContext<'_>,
    check_profile: Option<&StackProfile>,
    answers: &BTreeMap<String, AnswerValue>,
    budget: usize,
    answered: &mut Vec<Answered>,
    given: &mut BTreeMap<String, AnswerValue>,
    warnings: &mut Vec<String>,
) -> Result<Round, CoreError> {
    let synthesizer = stages.synthesizer.filter(|_| !cfg.no_llm);
    if !cfg.no_llm && synthesizer.is_none() {
        warnings.push("no LLM provider is available; drew a facts-only diagram".into());
    }
    let s = match synthesizer {
        Some(s) if !base.draft.nodes.is_empty() => s,
        _ => {
            return Ok(Round::Done(ModelRound {
                diagram: base.draft.clone(),
                synthesis: "facts-only".into(),
                cached: false,
                used_model: false,
                questions: vec![],
            }));
        }
    };
    let first = synth::synthesize(
        s,
        &SynthContext {
            answered: answered.as_slice(),
            ..*base
        },
        check_profile,
    );
    warnings.extend(first.warnings.iter().cloned());
    let synthesis = first.source.clone();
    let mut cached = first.cached;
    let mut diagram = first.diagram;

    // Questions the model raised, within what is left of the budget.
    let model_questions: Vec<Question> = first
        .questions
        .into_iter()
        .filter(|q| !answers.contains_key(&q.id))
        .collect();
    if !model_questions.is_empty() {
        let asked = clarify::ask(
            &model_questions,
            answers,
            stages.clarifier,
            cfg.non_interactive,
            budget,
        )?;
        if asked.paused {
            return Ok(Round::Paused(asked.defaulted, model_questions));
        }
        let changed = asked.given.iter().any(|(id, a)| {
            model_questions
                .iter()
                .any(|q| &q.id == id && &q.default != a)
        });
        let mut model_answered = clarify::answered(&model_questions, answers, &asked.given);
        // Saved as text: the question itself is not saved, so the next
        // run's model sees a readable answer.
        for a in &model_answered {
            if a.source == AnswerSource::User {
                given.insert(
                    a.id.clone(),
                    clarify::model_answer_value(&a.text, &a.answer),
                );
            }
        }
        answered.append(&mut model_answered);
        if changed {
            let second = synth::synthesize(
                s,
                &SynthContext {
                    answered: answered.as_slice(),
                    final_pass: true,
                    ..*base
                },
                check_profile,
            );
            if second.source == synthesis {
                diagram = second.diagram;
                cached &= second.cached;
                warnings.extend(second.warnings);
            } else {
                warnings.push(format!(
                    "redrawing with your answers failed ({}); kept the first model diagram",
                    second.warnings.join("; ")
                ));
            }
        }
    }
    if first.used_model {
        add_default_notes(&mut diagram, answered);
    }
    Ok(Round::Done(ModelRound {
        diagram,
        synthesis,
        cached,
        used_model: first.used_model,
        questions: model_questions,
    }))
}

/// Everything needed to validate, lay out, render and write a diagram.
pub(crate) struct Finished<'a> {
    pub(crate) run_id: String,
    pub(crate) diagram: Diagram,
    pub(crate) answered: Vec<Answered>,
    pub(crate) check_profile: Option<&'a StackProfile>,
    pub(crate) out: PathBuf,
    /// Answers given during the run, saved once the file is written.
    pub(crate) given: BTreeMap<String, AnswerValue>,
    pub(crate) synthesis: String,
    pub(crate) cached: bool,
    pub(crate) warnings: Vec<String>,
    pub(crate) flows: Vec<workflow::FlowSummary>,
    pub(crate) flow: Option<String>,
}

pub(crate) fn finish(
    cfg: &RunConfig,
    stages: &Stages<'_>,
    analysis: &Analysis,
    f: Finished<'_>,
) -> Result<RunResult, CoreError> {
    let Finished {
        run_id,
        diagram,
        answered,
        check_profile,
        out,
        given,
        synthesis,
        cached,
        mut warnings,
        flows,
        flow,
    } = f;
    let issues = validate::validate(&diagram, &analysis.facts, check_profile);
    let errors: Vec<String> = issues
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| i.message.clone())
        .collect();
    if !errors.is_empty() {
        return Err(CoreError::Invalid(errors.join("; ")));
    }
    warnings.extend(
        issues
            .iter()
            .filter(|i| i.severity == Severity::Warning)
            .map(|i| i.message.clone()),
    );

    let auto = stages.layouter.layout(&diagram)?;
    let (previous, backup) = read_previous(stages, &out, &mut warnings)?;
    let mut stable = stages.layouter.stabilize(&diagram, auto, &previous);
    stable.layout.edges = stages.layouter.route(&diagram, &stable.layout);
    let text = stages.renderer.render(&RenderInput {
        diagram: &diagram,
        layout: &stable.layout,
        placed: &stable.placed,
        facts: &analysis.facts,
        answered: &answered,
        previous: &previous,
    })?;

    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| CoreError::io(parent, e))?;
    }
    if let Some(bak) = backup {
        std::fs::copy(&out, &bak).map_err(|e| CoreError::io(&bak, e))?;
    }
    std::fs::write(&out, text).map_err(|e| CoreError::io(&out, e))?;
    // Saved only once the diagram is written, so a failed run saves nothing.
    // The flow choice is not saved: it is this run's `--flow`.
    let mut to_save = given;
    to_save.remove(FLOW_QUESTION);
    let saved_answers =
        clarify::save_answers(&cfg.root, &to_save)?.map(|p| p.display().to_string());

    Ok(RunResult {
        status: RunStatus::Done,
        run_id,
        output: Some(out.display().to_string()),
        title: diagram.title.clone(),
        synthesis,
        cached,
        nodes: diagram.nodes.len(),
        edges: diagram.edges.len(),
        inferred_edges: diagram.edges.iter().filter(|e| e.is_inferred()).count(),
        assumptions: diagram.notes.clone(),
        answered,
        questions: vec![],
        saved_answers,
        warnings,
        flow,
        flows,
        exports: vec![],
        preview: None,
    })
}

/// The file a re-run replaces, if there is one. A file that cannot be read
/// as a diagram is copied to `<file>.bak` before it is replaced.
fn read_previous(
    stages: &Stages<'_>,
    out: &Path,
    warnings: &mut Vec<String>,
) -> Result<(Previous, Option<PathBuf>), CoreError> {
    let text = match std::fs::read(out) {
        Ok(bytes) => String::from_utf8(bytes).ok(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((Previous::default(), None));
        }
        Err(e) => return Err(CoreError::io(out, e)),
    };
    let read = text
        .as_deref()
        .map(|t| stages.renderer.read_previous(t).map_err(|e| e.to_string()))
        .unwrap_or_else(|| Err("not UTF-8 text".into()));
    match read {
        Ok(mut p) => {
            warnings.append(&mut p.warnings);
            Ok((p, None))
        }
        Err(why) => {
            let mut bak = out.as_os_str().to_owned();
            bak.push(".bak");
            let bak = PathBuf::from(bak);
            warnings.push(format!(
                "{} could not be read as a diagram ({why}); it was copied to {} and replaced.",
                out.display(),
                bak.display()
            ));
            Ok((Previous::default(), Some(bak)))
        }
    }
}

/// How many of `questions` had no saved answer (and so were up for asking).
fn asked_count(
    questions: &[Question],
    saved: &std::collections::BTreeMap<String, AnswerValue>,
) -> usize {
    questions
        .iter()
        .filter(|q| {
            !saved
                .get(&q.id)
                .is_some_and(|a| clarify::is_valid_answer(q, a))
        })
        .count()
        .min(MAX_QUESTIONS)
}

/// Rename nodes per `codeviz.toml` `[names]`. A key is a node id or a
/// detected name; detected names are looked up on the draft built without
/// overrides (`detected`), whose ids the model reuses.
pub(crate) fn apply_names(
    d: &mut Diagram,
    detected: &Diagram,
    names: &std::collections::BTreeMap<String, String>,
) {
    if names.is_empty() {
        return;
    }
    for n in &mut d.nodes {
        let by_detected = detected
            .nodes
            .iter()
            .find(|o| o.id == n.id)
            .and_then(|o| names.get(&o.label));
        if let Some(label) = names
            .get(&n.id)
            .or(by_detected)
            .or_else(|| names.get(&n.label))
        {
            n.label = crate::ir::cap_label(label);
        }
    }
}

/// Record each defaulted answer on the legend, as the facts-only path does.
pub(crate) fn add_default_notes(d: &mut Diagram, answered: &[Answered]) {
    for a in answered
        .iter()
        .filter(|a| a.source == AnswerSource::Default)
    {
        let tag = format!("[{}]", a.id);
        if !d.notes.iter().any(|n| n.contains(&tag)) {
            d.notes
                .push(format!("{} Assumed: {}. {tag}", a.text, a.answer));
        }
    }
}

fn record(
    cfg: &RunConfig,
    run_id: &str,
    questions: &[Question],
    model: &[Question],
    flows: &[workflow::FlowSummary],
    paused: bool,
) -> Result<(), CoreError> {
    let Some(dir) = &cfg.cache_dir else {
        return Ok(());
    };
    let rec = RunRecord {
        run_id: run_id.to_string(),
        root: cfg.root.clone(),
        kind: cfg.kind,
        focus: cfg.focus.clone(),
        depth: cfg.depth,
        out: cfg.out.clone(),
        no_llm: cfg.no_llm,
        provider: cfg.config.provider.clone(),
        flow: cfg.flow.clone(),
        flows: if questions.iter().any(|q| q.id == FLOW_QUESTION) {
            flows
                .iter()
                .take(workflow::MAX_FLOW_OPTIONS)
                .map(|f| f.name.clone())
                .collect()
        } else {
            vec![]
        },
        questions: questions.to_vec(),
        from_model: questions
            .iter()
            .filter(|q| model.iter().any(|m| m.id == q.id))
            .map(|q| q.id.clone())
            .collect(),
        paused,
    };
    Cache::new(dir).put(RUNS_NAMESPACE, run_id, &rec)
}

/// Load the record of a paused or defaulted run.
pub fn load_record(cache_dir: &Path, run_id: &str) -> Option<RunRecord> {
    Cache::new(cache_dir).get(RUNS_NAMESPACE, run_id)
}

fn pause(
    cfg: &RunConfig,
    run_id: &str,
    questions: Vec<Question>,
    model: &[Question],
    mut warnings: Vec<String>,
    flows: Vec<workflow::FlowSummary>,
) -> Result<RunResult, CoreError> {
    if let Err(e) = record(cfg, run_id, &questions, model, &flows, true) {
        warnings.push(format!("could not record the paused run: {e}"));
    }
    Ok(RunResult {
        status: RunStatus::NeedsInput,
        run_id: run_id.to_string(),
        output: None,
        title: String::new(),
        synthesis: String::new(),
        cached: false,
        nodes: 0,
        edges: 0,
        inferred_edges: 0,
        assumptions: vec![],
        answered: vec![],
        questions,
        saved_answers: None,
        warnings,
        flow: None,
        flows,
        exports: vec![],
        preview: None,
    })
}
