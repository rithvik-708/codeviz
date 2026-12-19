//! Pipeline orchestration over injected stages:
//! scan → infer → extract → clarify → synthesize → validate → layout → render.
//!
//! Stage implementations live in their own crates and are passed in through
//! [`Stages`], which keeps `codeviz-core` free of dependencies on them.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::cache::Cache;
use crate::config::Config;
use crate::error::{CoreError, StageError};
use crate::facts::Facts;
use crate::fallback::{self, FallbackOptions};
use crate::ir::{Answered, Diagram, DiagramKind, Question};
use crate::layout::{Layout, Layouter};
use crate::repo::RepoIndex;
use crate::stack::StackProfile;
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
    /// "facts-only" or the provider/model that synthesized the graph.
    pub synthesis: String,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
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
    if !cfg.no_llm {
        warnings
            .push("no LLM provider is available yet; drew a facts-only diagram (--no-llm)".into());
    }
    if cfg.depth > 1 {
        warnings.push(format!(
            "--depth {} needs code-level facts; drew depth 1",
            cfg.depth
        ));
    }

    let opts = FallbackOptions {
        repo_name: &analysis.index.name,
        names: Some(&cfg.config.names),
        answers: Some(&cfg.config.answers),
    };
    let (mut diagram, answered) =
        fallback::system_diagram(&analysis.profile, &analysis.facts, &opts);
    let mut check_profile = Some(&analysis.profile);
    if let Some(focus) = &cfg.focus {
        diagram = fallback::apply_focus(&diagram, &analysis.profile, focus).ok_or_else(|| {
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

    Ok(RunResult {
        status: RunStatus::Done,
        run_id,
        output: Some(out.display().to_string()),
        title: diagram.title.clone(),
        synthesis: "facts-only".into(),
        nodes: diagram.nodes.len(),
        edges: diagram.edges.len(),
        inferred_edges: diagram.edges.iter().filter(|e| e.is_inferred()).count(),
        assumptions: diagram.notes.clone(),
        answered,
        questions: vec![],
        warnings,
    })
}
