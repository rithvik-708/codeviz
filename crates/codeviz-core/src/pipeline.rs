//! Pipeline orchestration over injected stages:
//! scan → infer → extract → clarify → synthesize → validate → layout → render.
//!
//! Stage implementations live in their own crates and are passed in through
//! [`Stages`], which keeps `codeviz-core` free of dependencies on them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cache::Cache;
use crate::clarify::{self, Clarifier, MAX_QUESTIONS, RUNS_NAMESPACE, RunRecord};
use crate::config::Config;
use crate::error::{CoreError, StageError};
use crate::facts::Facts;
use crate::fallback::{self, FallbackOptions};
use crate::ir::{AnswerSource, AnswerValue, Answered, Diagram, DiagramKind, Question};
use crate::layout::{Layout, Layouter};
use crate::repo::RepoIndex;
use crate::stack::StackProfile;
use crate::synth::{self, SynthContext, Synthesizer};
use crate::validate::{self, Severity};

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
    pub facts: &'a Facts,
    pub answered: &'a [Answered],
}

pub trait Renderer: Send + Sync {
    /// File extension of the output, without the dot.
    fn extension(&self) -> &str;
    fn render(&self, input: &RenderInput<'_>) -> Result<String, StageError>;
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
}

/// Run scan, infer and extract.
pub fn analyze(cfg: &RunConfig, stages: &Stages<'_>) -> Result<Analysis, CoreError> {
    let index = stages.scanner.scan(&cfg.root, &cfg.config.ignore)?;
    let (mut profile, mut facts) = stages.inferrer.infer(&index)?;
    let code = stages.extractor.extract(&index, &profile)?;
    crate::enrich::enrich(&mut profile, &code);
    facts.extend(code);
    Ok(Analysis {
        index,
        profile,
        facts,
    })
}

/// Content-derived run id: same repo content and options give the same id.
pub fn run_id(cfg: &RunConfig, index: &RepoIndex) -> Result<String, CoreError> {
    let config = cfg.config.to_toml()?;
    let key = Cache::key(&[
        "run",
        cfg.kind.as_str(),
        &index.fingerprint(),
        cfg.focus.as_deref().unwrap_or(""),
        &cfg.depth.to_string(),
        &config,
    ]);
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
    if cfg.kind == DiagramKind::Workflow {
        return Err(CoreError::Unsupported(
            "workflow diagrams are not implemented yet (planned for phase 4)".into(),
        ));
    }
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
        return pause(cfg, &run_id, asked.defaulted, &[], warnings);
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

    let mut model_questions: Vec<Question> = Vec::new();
    let mut diagram;
    let mut synthesis = "facts-only".to_string();
    let mut cached = false;
    let synthesizer = stages.synthesizer.filter(|_| !cfg.no_llm);
    if !cfg.no_llm && synthesizer.is_none() {
        warnings.push("no LLM provider is available; drew a facts-only diagram".into());
    }
    match synthesizer {
        Some(s) if !draft.nodes.is_empty() => {
            let ctx = SynthContext {
                kind: cfg.kind,
                repo_name: &analysis.index.name,
                root: &cfg.root,
                profile: &analysis.profile,
                facts: &analysis.facts,
                focus: cfg.focus.as_deref(),
                depth: cfg.depth,
                answered: &answered,
                draft: &draft,
                final_pass: false,
            };
            let first = synth::synthesize(s, &ctx, check_profile);
            warnings.extend(first.warnings.iter().cloned());
            synthesis = first.source.clone();
            cached = first.cached;
            diagram = first.diagram;

            // Questions the model raised, within what is left of the budget.
            model_questions = first
                .questions
                .into_iter()
                .filter(|q| !answers.contains_key(&q.id))
                .collect();
            if !model_questions.is_empty() {
                let asked = clarify::ask(
                    &model_questions,
                    &answers,
                    stages.clarifier,
                    cfg.non_interactive,
                    budget,
                )?;
                if asked.paused {
                    return pause(cfg, &run_id, asked.defaulted, &model_questions, warnings);
                }
                let changed = asked.given.iter().any(|(id, a)| {
                    model_questions
                        .iter()
                        .any(|q| &q.id == id && &q.default != a)
                });
                let mut model_answered =
                    clarify::answered(&model_questions, &answers, &asked.given);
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
                    let ctx = SynthContext {
                        kind: cfg.kind,
                        repo_name: &analysis.index.name,
                        root: &cfg.root,
                        profile: &analysis.profile,
                        facts: &analysis.facts,
                        focus: cfg.focus.as_deref(),
                        depth: cfg.depth,
                        answered: &answered,
                        draft: &draft,
                        final_pass: true,
                    };
                    let second = synth::synthesize(s, &ctx, check_profile);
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
                // Overrides keyed by detected name match the draft's labels
                // before renaming; carry them over by node id.
                let plain = FallbackOptions {
                    names: None,
                    ..opts.clone()
                };
                let (detected, _) =
                    fallback::system_diagram(&analysis.profile, &analysis.facts, &plain);
                apply_names(&mut diagram, &detected, &cfg.config.names);
            }
            add_default_notes(&mut diagram, &answered);
        }
        _ => diagram = draft,
    }

    let defaulted: Vec<Question> = profile_questions
        .iter()
        .chain(&model_questions)
        .filter(|q| {
            answered
                .iter()
                .any(|a| a.id == q.id && a.source == AnswerSource::Default)
        })
        .cloned()
        .collect();
    if !defaulted.is_empty()
        && let Err(e) = record(cfg, &run_id, &defaulted, &model_questions, false)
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

    let layout = stages.layouter.layout(&diagram)?;
    let text = stages.renderer.render(&RenderInput {
        diagram: &diagram,
        layout: &layout,
        facts: &analysis.facts,
        answered: &answered,
    })?;

    let out = cfg
        .out
        .clone()
        .unwrap_or_else(|| default_output(cfg, stages.renderer.extension()));
    if let Some(parent) = out.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| CoreError::io(parent, e))?;
    }
    std::fs::write(&out, text).map_err(|e| CoreError::io(&out, e))?;
    // Saved only once the diagram is written, so a failed run saves nothing.
    let saved_answers = clarify::save_answers(&cfg.root, &given)?.map(|p| p.display().to_string());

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
    })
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
fn apply_names(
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
fn add_default_notes(d: &mut Diagram, answered: &[Answered]) {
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
) -> Result<RunResult, CoreError> {
    if let Err(e) = record(cfg, run_id, &questions, model, true) {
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
    })
}
