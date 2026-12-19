//! Running the pipeline with the default stages: shared by the CLI and the
//! MCP server, so both pick providers, record runs and resume them the same
//! way.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use codeviz_core::cache::Cache;
use codeviz_core::clarify::{self, Clarifier, RunRecord};
use codeviz_core::config::{CACHE_DIR, CONFIG_FILE, Config};
use codeviz_core::ir::{AnswerValue, DiagramKind};
use codeviz_core::pipeline::{self, Analysis, RunConfig, RunResult, Stages};
use codeviz_drawio::{DrawioRenderer, StylePresets};
use codeviz_extract::CodeExtractor;
use codeviz_infer::Inferrer;
use codeviz_layout::DefaultLayouter;
use codeviz_llm::{LlmSynthesizer, ProviderSpec, Selection, Source};
use codeviz_scan::FsScanner;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Core(#[from] codeviz_core::CoreError),
    #[error("{0}")]
    Config(String),
    #[error("cannot open {path}: {source}")]
    Path {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

/// The cache directory: `$CODEVIZ_CACHE_DIR`, else `.codeviz/` in the repo.
pub fn cache_dir(root: &Path) -> PathBuf {
    match std::env::var_os("CODEVIZ_CACHE_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => root.join(CACHE_DIR),
    }
}

/// The canonical repo root for a path.
pub fn repo_root(path: &Path) -> Result<PathBuf, AppError> {
    let root = path.canonicalize().map_err(|source| AppError::Path {
        path: path.display().to_string(),
        source,
    })?;
    if !root.is_dir() {
        return Err(AppError::Config(format!(
            "{} is not a directory",
            root.display()
        )));
    }
    Ok(root)
}

fn env_var(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

/// The concrete stages. Build and drop them on one thread: the model
/// client owns a small runtime of its own.
pub struct DefaultStages {
    scanner: FsScanner,
    inferrer: Inferrer,
    extractor: CodeExtractor,
    layouter: DefaultLayouter,
    renderer: DrawioRenderer,
    pub synthesizer: Option<LlmSynthesizer>,
}

impl DefaultStages {
    pub fn new(root: &Path, config: &Config, use_cache: bool) -> Result<Self, AppError> {
        let styles = match &config.styles {
            Some(p) => {
                let path = root.join(p);
                let text = std::fs::read_to_string(&path).map_err(|source| AppError::Path {
                    path: path.display().to_string(),
                    source,
                })?;
                StylePresets::builtin_with_overrides(&text)
                    .map_err(|e| AppError::Config(format!("{}: {e}", path.display())))?
            }
            None => StylePresets::builtin().map_err(|e| AppError::Config(e.to_string()))?,
        };
        Ok(DefaultStages {
            scanner: FsScanner::default(),
            inferrer: Inferrer::default(),
            extractor: CodeExtractor::new(use_cache.then(|| Cache::new(cache_dir(root)))),
            layouter: DefaultLayouter::default(),
            renderer: DrawioRenderer::new(styles),
            synthesizer: None,
        })
    }

    pub fn stages<'a>(&'a self, clarifier: Option<&'a dyn Clarifier>) -> Stages<'a> {
        Stages {
            scanner: &self.scanner,
            inferrer: &self.inferrer,
            extractor: &self.extractor,
            layouter: &self.layouter,
            renderer: &self.renderer,
            synthesizer: self
                .synthesizer
                .as_ref()
                .map(|s| s as &dyn codeviz_core::synth::Synthesizer),
            clarifier,
        }
    }
}

/// What to draw and how.
#[derive(Debug, Clone)]
pub struct DrawOptions {
    pub path: PathBuf,
    pub kind: DiagramKind,
    pub focus: Option<String>,
    pub depth: u8,
    pub flow: Option<String>,
    /// Absolute output path; None writes under the repo's output dir.
    pub out: Option<PathBuf>,
    pub no_llm: bool,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub non_interactive: bool,
    pub use_cache: bool,
    /// Answers for this run only (not saved).
    pub answers: BTreeMap<String, AnswerValue>,
}

impl DrawOptions {
    pub fn new(path: impl Into<PathBuf>, kind: DiagramKind) -> Self {
        DrawOptions {
            path: path.into(),
            kind,
            focus: None,
            depth: 1,
            flow: None,
            out: None,
            no_llm: false,
            provider: None,
            model: None,
            non_interactive: true,
            use_cache: true,
            answers: BTreeMap::new(),
        }
    }
}

/// A run ready to go: config, stages and the provider note.
pub struct Prepared {
    pub cfg: RunConfig,
    pub stages: DefaultStages,
    /// Which model gets the repo's facts, or why there is none.
    pub note: Option<String>,
}

/// Load the config, pick the provider and build the stages.
pub fn prepare(opts: &DrawOptions) -> Result<Prepared, AppError> {
    let root = repo_root(&opts.path)?;
    let mut config = Config::load(&root)?;
    config.answers.extend(opts.answers.clone());
    let mut stages = DefaultStages::new(&root, &config, opts.use_cache)?;
    let (synth, recorded, note) = synthesizer(&root, &config, opts)?;
    let no_llm = opts.no_llm || synth.is_none();
    stages.synthesizer = synth;
    if recorded.is_some() {
        config.provider = recorded;
    }
    let cfg = RunConfig {
        root: root.clone(),
        kind: opts.kind,
        focus: opts.focus.clone(),
        depth: opts.depth,
        out: opts.out.clone(),
        no_llm,
        non_interactive: opts.non_interactive,
        config,
        cache_dir: opts.use_cache.then(|| cache_dir(&root)),
        flow: opts.flow.clone(),
    };
    Ok(Prepared { cfg, stages, note })
}

impl Prepared {
    /// Run the pipeline. With `note_in_result`, the provider note becomes
    /// the first warning (the CLI prints it before the call instead).
    pub fn run(
        &self,
        clarifier: Option<&dyn Clarifier>,
        note_in_result: bool,
    ) -> Result<RunResult, AppError> {
        let mut result = pipeline::run(&self.cfg, &self.stages.stages(clarifier))?;
        if let Some(n) = &self.note
            && (note_in_result || self.cfg.no_llm)
        {
            result.warnings.insert(0, n.clone());
        }
        Ok(result)
    }
}

/// The synthesizer (None for facts-only), the provider spec to record, and
/// a note saying where the facts go or why no model is used.
type Picked = (Option<LlmSynthesizer>, Option<String>, Option<String>);

/// Pick the provider: flags, then codeviz.toml, then the environment.
/// Returns the synthesizer (None for facts-only), the spec to record, and a
/// note saying where the facts go or why no model is used.
fn synthesizer(root: &Path, config: &Config, opts: &DrawOptions) -> Result<Picked, AppError> {
    if opts.no_llm {
        return Ok((None, None, None));
    }
    let flag = ProviderSpec::from_flags(opts.provider.as_deref(), opts.model.as_deref())
        .map_err(|e| AppError::Config(e.to_string()))?;
    let recorded = flag.as_ref().map(|s| match &s.model {
        Some(m) => format!("{}:{m}", s.kind.as_str()),
        None => s.kind.as_str().to_string(),
    });
    let selection = codeviz_llm::select(
        flag.as_ref(),
        config.provider.as_deref(),
        &env_var,
        &codeviz_llm::ollama_reachable,
    )
    .map_err(|e| match flag.is_some() || config.provider.is_none() {
        true => AppError::Config(e.to_string()),
        false => AppError::Config(format!("{e} (provider set in {CONFIG_FILE})")),
    })?;
    match selection {
        Selection::None { reason } => Ok((None, None, Some(reason))),
        Selection::Provider { provider, source } => {
            let cache = opts.use_cache.then(|| Cache::new(cache_dir(root)));
            let note = (source == Source::Env).then(|| {
                format!(
                    "Sending the extracted facts to {} (found in the environment; --no-llm keeps everything local).",
                    provider.name()
                )
            });
            let synth = LlmSynthesizer::new(provider, cache)
                .map_err(|e| AppError::Config(e.to_string()))?;
            Ok((Some(synth), recorded, note))
        }
    }
}

/// Run scan, infer and extract only.
pub fn analyze(path: &Path, use_cache: bool) -> Result<(Analysis, PathBuf), AppError> {
    let root = repo_root(path)?;
    let config = Config::load(&root)?;
    let stages = DefaultStages::new(&root, &config, use_cache)?;
    let mut cfg = RunConfig::new(root.clone(), DiagramKind::System);
    cfg.config = config;
    Ok((pipeline::analyze(&cfg, &stages.stages(None))?, root))
}

/// Answers given to a recorded run, applied.
pub struct Answered {
    /// How to draw again (non-interactive, same options as the run).
    pub opts: DrawOptions,
    /// `codeviz.toml`, when answers were saved to it.
    pub saved: Option<PathBuf>,
    pub saved_count: usize,
    /// Ids whose answers did not fit their question.
    pub ignored: Vec<String>,
}

/// Load the record of a run.
pub fn load_record(root: &Path, run_id: &str) -> Result<RunRecord, AppError> {
    let dir = cache_dir(root);
    pipeline::load_record(&dir, run_id).ok_or_else(|| {
        AppError::Config(format!(
            "no record of run {run_id} under {}; a run is recorded when it pauses or answers a question with its default",
            dir.display()
        ))
    })
}

/// Apply answers to a recorded run: save them and say how to draw again.
pub fn answer(
    rec: &RunRecord,
    given: &BTreeMap<String, AnswerValue>,
) -> Result<Answered, AppError> {
    let resume = rec.resume(given);
    let saved = clarify::save_answers(&rec.root, &resume.save)?;
    let opts = DrawOptions {
        path: rec.root.clone(),
        kind: rec.kind,
        focus: rec.focus.clone(),
        depth: rec.depth,
        flow: if rec.kind == DiagramKind::Workflow {
            resume.flow
        } else {
            None
        },
        out: rec.out.clone(),
        no_llm: rec.no_llm,
        provider: rec.provider.clone(),
        model: None,
        non_interactive: true,
        use_cache: true,
        answers: BTreeMap::new(),
    };
    Ok(Answered {
        opts,
        saved,
        saved_count: resume.save.len(),
        ignored: resume.ignored,
    })
}

/// Export a written diagram to images with the draw.io CLI (`--format`).
/// A missing app or a failed export is a warning; the `.drawio` stands.
pub fn export_result(r: &mut RunResult, formats: &[crate::export::Format]) {
    use crate::export::{RealEnv, RealRunner, export, find_drawio};
    let Some(out) = r.output.clone().filter(|_| !formats.is_empty()) else {
        return;
    };
    let bin = find_drawio(&RealEnv);
    let (done, warnings) = export(bin.as_deref(), &RealRunner, Path::new(&out), None, formats);
    r.exports
        .extend(done.into_iter().map(|p| p.display().to_string()));
    r.warnings.extend(warnings);
}

/// An SVG preview of a written diagram, for agents, under the cache
/// directory. Nothing when the draw.io CLI is not installed.
pub fn preview(r: &mut RunResult, root: &Path) {
    use crate::export::{Format, RealEnv, RealRunner, export, find_drawio};
    let (Some(out), Some(bin)) = (r.output.clone(), find_drawio(&RealEnv)) else {
        return;
    };
    let dir = cache_dir(root).join("preview");
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let (done, warnings) = export(
        Some(&bin),
        &RealRunner,
        Path::new(&out),
        Some(&dir),
        &[Format::Svg],
    );
    r.preview = done.first().map(|p| p.display().to_string());
    r.warnings.extend(warnings);
}
