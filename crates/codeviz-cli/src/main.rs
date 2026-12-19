//! `codeviz`: turn a codebase into editable draw.io diagrams.

mod open;
mod prompt;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args, Parser, Subcommand};
use codeviz_core::cache::Cache;
use codeviz_core::clarify::{self, Clarified, Clarifier};
use codeviz_core::config::{CACHE_DIR, CONFIG_FILE, Config};
use codeviz_core::facts::{FactKind, MessageDirection};
use codeviz_core::fallback::unit_node_id;
use codeviz_core::ir::AnswerSource;
use codeviz_core::ir::DiagramKind;
use codeviz_core::pipeline::{self, Analysis, RunConfig, RunResult, RunStatus, Stages};
use codeviz_core::stack::{ComponentKind, UnitKind};
use codeviz_drawio::{DrawioRenderer, StylePresets};
use codeviz_extract::CodeExtractor;
use codeviz_infer::Inferrer;
use codeviz_layout::DefaultLayouter;
use codeviz_llm::{LlmSynthesizer, ProviderSpec, Selection, Source};
use codeviz_scan::FsScanner;
use serde::Serialize;

#[derive(Parser)]
#[command(
    name = "codeviz",
    version,
    about = "Turn a codebase into editable draw.io diagrams"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Draw the architecture: components, data stores, external services, queues.
    System(SystemArgs),
    /// Draw one user flow: screens, actions, API calls and what they reach,
    /// in swimlanes. Lists the flows found and asks which to draw.
    Workflow(WorkflowArgs),
    /// Print the inferred stack profile and facts summary. No LLM call.
    Inspect {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Machine-readable output.
        #[arg(long)]
        json: bool,
        /// Do not read or write the fact cache.
        #[arg(long)]
        no_cache: bool,
    },
    /// Answer the questions of an earlier run (paused, or answered with
    /// defaults), save the answers to codeviz.toml, and draw again.
    Answer {
        /// The run id printed by the earlier run.
        run_id: String,
        /// Repo of that run.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Answers file (YAML: `id: answer`) instead of prompts.
        #[arg(long)]
        answers: Option<PathBuf>,
        /// Machine-readable result.
        #[arg(long)]
        json: bool,
        /// Do not open the result.
        #[arg(long)]
        no_open: bool,
    },
    /// Write codeviz.toml with detected defaults.
    Init {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Overwrite an existing codeviz.toml.
        #[arg(long)]
        force: bool,
    },
    /// Manage the .codeviz/ cache.
    Cache {
        #[command(subcommand)]
        action: CacheAction,
    },
}

#[derive(Subcommand)]
enum CacheAction {
    /// Delete the cache directory.
    Clear {
        #[arg(default_value = ".")]
        path: PathBuf,
    },
}

/// Options shared by the commands that draw a diagram.
#[derive(Args, Clone)]
struct DrawArgs {
    /// Repo to analyze.
    #[arg(default_value = ".")]
    path: PathBuf,
    /// Output file (default: under docs/diagrams/ in the repo).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Facts-only diagram: deterministic, no model call.
    #[arg(long)]
    no_llm: bool,
    /// Never prompt; use defaults and record each assumption on the legend page.
    #[arg(long)]
    non_interactive: bool,
    /// LLM provider, optionally with a model: anthropic, openai, ollama or
    /// host, e.g. `anthropic:claude-opus-5-5`, `ollama:qwen3`.
    #[arg(long)]
    provider: Option<String>,
    /// Model, e.g. `claude-sonnet-5-5`, `openai:gpt-5`, `ollama:qwen3`.
    #[arg(long)]
    model: Option<String>,
    /// Answers to clarifying questions (YAML: `id: answer`).
    #[arg(long)]
    answers: Option<PathBuf>,
    /// Open the result in draw.io (default when stdout is a terminal).
    #[arg(long, overrides_with = "no_open")]
    open: bool,
    /// Do not open the result.
    #[arg(long)]
    no_open: bool,
    /// Machine-readable result.
    #[arg(long)]
    json: bool,
    /// Do not read or write the fact and response caches.
    #[arg(long)]
    no_cache: bool,
}

#[derive(Args)]
struct SystemArgs {
    #[command(flatten)]
    draw: DrawArgs,
    /// Limit to a subsystem, e.g. `services/billing` or `checkout`.
    #[arg(long)]
    focus: Option<String>,
    /// 1 = deployable units, 2 = + modules, 3 = + key classes.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=3))]
    depth: u8,
}

#[derive(Args)]
struct WorkflowArgs {
    #[command(flatten)]
    draw: DrawArgs,
    /// The flow to draw, by name or entry path, e.g. `checkout` or `/orders`.
    #[arg(long)]
    flow: Option<String>,
    /// Only flows that touch a unit, path or screen, e.g. `web` or `checkout`.
    #[arg(long)]
    focus: Option<String>,
}

/// What to draw: the diagram kind and its kind-specific options.
struct Target {
    kind: DiagramKind,
    focus: Option<String>,
    depth: u8,
    flow: Option<String>,
}

/// The cache directory: `$CODEVIZ_CACHE_DIR`, else `.codeviz/` in the repo.
fn cache_dir(root: &Path) -> PathBuf {
    match std::env::var_os("CODEVIZ_CACHE_DIR") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => root.join(CACHE_DIR),
    }
}

struct DefaultStages {
    scanner: FsScanner,
    inferrer: Inferrer,
    extractor: CodeExtractor,
    layouter: DefaultLayouter,
    renderer: DrawioRenderer,
    synthesizer: Option<LlmSynthesizer>,
    clarifier: Option<prompt::TerminalClarifier>,
}

impl DefaultStages {
    fn new(root: &Path, config: &Config, use_cache: bool) -> Result<Self> {
        let styles = match &config.styles {
            Some(p) => {
                let path = root.join(p);
                let text = std::fs::read_to_string(&path)
                    .with_context(|| format!("reading styles file {}", path.display()))?;
                StylePresets::builtin_with_overrides(&text)?
            }
            None => StylePresets::builtin()?,
        };
        Ok(DefaultStages {
            scanner: FsScanner::default(),
            inferrer: Inferrer::default(),
            extractor: CodeExtractor::new(use_cache.then(|| Cache::new(cache_dir(root)))),
            layouter: DefaultLayouter::default(),
            renderer: DrawioRenderer::new(styles),
            synthesizer: None,
            clarifier: None,
        })
    }

    fn stages(&self) -> Stages<'_> {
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
            clarifier: self.clarifier.as_ref().map(|c| c as &dyn Clarifier),
        }
    }
}

fn env_var(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.is_empty())
}

/// Pick the provider: flags, then codeviz.toml, then the environment.
/// Returns the synthesizer (None for facts-only) and the spec to record.
fn synthesizer(
    root: &Path,
    config: &Config,
    args: &DrawArgs,
) -> Result<(Option<LlmSynthesizer>, Option<String>, Option<String>)> {
    if args.no_llm {
        return Ok((None, None, None));
    }
    let flag = ProviderSpec::from_flags(args.provider.as_deref(), args.model.as_deref())?;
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
        true => anyhow!("{e}"),
        false => anyhow!("{e} (provider set in {CONFIG_FILE})"),
    })?;
    match selection {
        Selection::None { reason } => Ok((None, None, Some(reason))),
        Selection::Provider { provider, source } => {
            let cache = (!args.no_cache).then(|| Cache::new(cache_dir(root)));
            let note = (source == Source::Env).then(|| {
                format!(
                    "Sending the extracted facts to {} (found in the environment; --no-llm keeps everything local).",
                    provider.name()
                )
            });
            let synth = LlmSynthesizer::new(provider, cache)?;
            Ok((Some(synth), recorded, note))
        }
    }
}

fn repo_root(path: &Path) -> Result<PathBuf> {
    let root = path
        .canonicalize()
        .with_context(|| format!("cannot open {}", path.display()))?;
    if !root.is_dir() {
        bail!("{} is not a directory", root.display());
    }
    Ok(root)
}

/// Show a path relative to the current directory when it is inside it.
fn display_path(p: &Path) -> String {
    std::env::current_dir()
        .ok()
        .and_then(|cwd| p.strip_prefix(cwd).ok().map(|r| r.display().to_string()))
        .unwrap_or_else(|| p.display().to_string())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::System(args) => draw(
            args.draw,
            Target {
                kind: DiagramKind::System,
                focus: args.focus,
                depth: args.depth,
                flow: None,
            },
        ),
        Command::Workflow(args) => draw(
            args.draw,
            Target {
                kind: DiagramKind::Workflow,
                focus: args.focus,
                depth: 1,
                flow: args.flow,
            },
        ),
        Command::Inspect {
            path,
            json,
            no_cache,
        } => inspect(&path, json, !no_cache),
        Command::Answer {
            run_id,
            path,
            answers,
            json,
            no_open,
        } => answer(&run_id, &path, answers.as_deref(), json, no_open),
        Command::Init { path, force } => init(&path, force),
        Command::Cache {
            action: CacheAction::Clear { path },
        } => {
            let root = repo_root(&path)?;
            let removed = Cache::new(cache_dir(&root)).clear()?;
            println!(
                "{}",
                if removed {
                    "Cache cleared."
                } else {
                    "No cache to clear."
                }
            );
            Ok(())
        }
    }
}

fn interactive(non_interactive: bool) -> bool {
    !non_interactive && std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

fn draw(args: DrawArgs, target: Target) -> Result<()> {
    let root = repo_root(&args.path)?;
    let mut config = Config::load(&root)?;
    if let Some(file) = &args.answers {
        // Answers from a file apply to this run only; they are not saved.
        config.answers.extend(prompt::load_answers(file)?);
    }
    let mut stages = DefaultStages::new(&root, &config, !args.no_cache)?;
    let (synth, recorded, note) = synthesizer(&root, &config, &args)?;
    let no_llm = args.no_llm || synth.is_none();
    stages.synthesizer = synth;
    let non_interactive = !interactive(args.non_interactive);
    if !non_interactive {
        stages.clarifier = Some(prompt::TerminalClarifier);
    }
    if recorded.is_some() {
        config.provider = recorded;
    }
    let out = match &args.out {
        Some(o) if o.is_absolute() => Some(o.clone()),
        Some(o) => Some(std::env::current_dir()?.join(o)),
        None => None,
    };
    let cfg = RunConfig {
        root: root.clone(),
        kind: target.kind,
        focus: target.focus,
        depth: target.depth,
        out,
        no_llm,
        non_interactive,
        config,
        cache_dir: (!args.no_cache).then(|| cache_dir(&root)),
        flow: target.flow,
    };
    // Say which model gets the repo's facts before the call, not after it.
    if !no_llm && let Some(n) = &note {
        eprintln!("{n}");
    }
    let mut result = pipeline::run(&cfg, &stages.stages())?;
    if no_llm && let Some(n) = note {
        result.warnings.insert(0, n);
    }

    if args.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        let resume = (!args.no_cache).then(|| answer_command(&result.run_id, &root));
        print_result(&result, resume.as_deref());
    }

    let should_open = if args.no_open {
        false
    } else {
        args.open || (std::io::stdout().is_terminal() && !args.json)
    };
    if should_open && let Some(out) = &result.output {
        open_result(Path::new(out), args.json);
    }
    Ok(())
}

/// `codeviz answer <RUN_ID>`: answer recorded questions, save, draw again.
fn answer(
    run_id: &str,
    path: &Path,
    answers: Option<&Path>,
    json: bool,
    no_open: bool,
) -> Result<()> {
    let root = repo_root(path)?;
    let dir = cache_dir(&root);
    let rec = pipeline::load_record(&dir, run_id).ok_or_else(|| {
        anyhow!(
            "no record of run {run_id} under {}; a run is recorded when it pauses or answers a question with its default",
            dir.display()
        )
    })?;
    let given = match answers {
        Some(file) => prompt::load_answers(file)?,
        None if interactive(false) => match prompt::TerminalClarifier.ask(&rec.questions)? {
            Clarified::Answers(a) => a,
            Clarified::Pause => bail!("no answers given"),
        },
        None => bail!("not a terminal: pass the answers with --answers <file>"),
    };
    let given = clarify::normalize(&given, &rec.questions);
    let mut valid = std::collections::BTreeMap::new();
    // The flow choice is this run's `--flow`, not a saved answer.
    let mut flow = rec.flow.clone();
    for q in &rec.questions {
        match given.get(&q.id) {
            Some(a) if clarify::is_valid_answer(q, a) && q.id == pipeline::FLOW_QUESTION => {
                flow = rec.flow_choice(a).or(flow);
            }
            Some(a) if clarify::is_valid_answer(q, a) => {
                let model = rec.from_model.contains(&q.id);
                valid.insert(q.id.clone(), rec.saved_value(q, a, model));
            }
            Some(_) => eprintln!("warning: ignored an answer that does not fit `{}`", q.id),
            None => {}
        }
    }
    if let Some(p) = clarify::save_answers(&rec.root, &valid)? {
        eprintln!("Saved {} answer(s) to {}.", valid.len(), display_path(&p));
    }
    let args = DrawArgs {
        path: rec.root,
        out: rec.out,
        no_llm: rec.no_llm,
        non_interactive: true,
        provider: rec.provider,
        model: None,
        answers: None,
        open: false,
        no_open,
        json,
        no_cache: false,
    };
    let target = Target {
        kind: rec.kind,
        focus: rec.focus,
        depth: rec.depth,
        flow: if rec.kind == DiagramKind::Workflow {
            flow
        } else {
            None
        },
    };
    draw(args, target)
}

/// The `codeviz answer` command line for a run of the repo at `root`.
fn answer_command(run_id: &str, root: &Path) -> String {
    let here = std::env::current_dir()
        .ok()
        .and_then(|c| c.canonicalize().ok())
        .is_some_and(|c| c == root);
    if here {
        format!("codeviz answer {run_id}")
    } else {
        let p = display_path(root);
        if p.contains(char::is_whitespace) {
            format!("codeviz answer {run_id} '{p}'")
        } else {
            format!("codeviz answer {run_id} {p}")
        }
    }
}

fn print_result(r: &RunResult, resume: Option<&str>) {
    for w in &r.warnings {
        eprintln!("warning: {w}");
    }
    if r.status == RunStatus::NeedsInput {
        println!("Paused: {} question(s) need an answer.", r.questions.len());
        for q in &r.questions {
            println!("  - [{}] {}", q.id, q.text);
            for (i, o) in q.options.iter().enumerate() {
                println!("      {i}: {o}");
            }
        }
        match resume {
            Some(cmd) => println!("Answer with: {cmd}"),
            None => println!("Run again without --no-cache to be able to answer later."),
        }
        if !r.flows.is_empty() {
            println!("Or draw one flow directly: codeviz workflow --flow <name>");
        }
        return;
    }
    let synthesis = if r.cached {
        format!("{} (cached response)", r.synthesis)
    } else {
        r.synthesis.clone()
    };
    let out = r
        .output
        .as_deref()
        .map(|o| display_path(Path::new(o)))
        .unwrap_or_default();
    println!(
        "Wrote {out}: {} nodes, {} edges ({} inferred), {synthesis}.",
        r.nodes, r.edges, r.inferred_edges
    );
    if let Some(flow) = &r.flow {
        let others: Vec<&str> = r
            .flows
            .iter()
            .map(|f| f.name.as_str())
            .filter(|n| n != flow)
            .collect();
        if others.is_empty() {
            println!("Flow: {flow}.");
        } else {
            println!(
                "Flow: {flow}. Other flows: {} (draw one with --flow <name>).",
                others.join(", ")
            );
        }
    }
    if !r.assumptions.is_empty() {
        println!("Assumptions (also on the legend page):");
        for a in &r.assumptions {
            println!("  - {a}");
        }
    }
    if let Some(p) = &r.saved_answers {
        println!("Saved your answers to {}.", display_path(Path::new(p)));
    }
    let defaulted = r
        .answered
        .iter()
        .filter(|a| a.source == AnswerSource::Default)
        .count();
    if defaulted > 0
        && let Some(cmd) = resume
    {
        println!("{defaulted} question(s) used their defaults. To answer them: {cmd}");
    }
}

fn open_result(file: &Path, quiet: bool) {
    let env = open::RealEnv;
    let opener = open::find_opener(&env);
    match open::open(&opener, file) {
        Ok(what) if !quiet => eprintln!("Opened in {what}."),
        Ok(_) => {}
        Err(_) => eprintln!(
            "Could not find draw.io or a default app. Open {} at https://app.diagrams.net (File > Open from > Device).",
            file.display()
        ),
    }
}

#[derive(Serialize)]
struct InspectJson<'a> {
    repo: RepoSummary,
    profile: &'a codeviz_core::stack::StackProfile,
    fact_counts: std::collections::BTreeMap<String, usize>,
    /// Candidate flows for `codeviz workflow`, best first.
    flows: Vec<codeviz_core::workflow::FlowSummary>,
    facts: &'a codeviz_core::facts::Facts,
}

#[derive(Serialize)]
struct RepoSummary {
    name: String,
    files: usize,
    languages: std::collections::BTreeMap<String, usize>,
    unit_roots: Vec<codeviz_core::repo::UnitRoot>,
}

fn analyze(path: &Path, use_cache: bool) -> Result<(Analysis, PathBuf)> {
    let root = repo_root(path)?;
    let config = Config::load(&root)?;
    let stages = DefaultStages::new(&root, &config, use_cache)?;
    let mut cfg = RunConfig::new(root.clone(), DiagramKind::System);
    cfg.config = config;
    Ok((pipeline::analyze(&cfg, &stages.stages())?, root))
}

fn inspect(path: &Path, json: bool, use_cache: bool) -> Result<()> {
    let (a, _) = analyze(path, use_cache)?;
    let languages = a
        .index
        .language_counts()
        .into_iter()
        .filter(|(l, _)| l.is_source())
        .map(|(l, n)| (l.display_name().to_string(), n))
        .collect();
    let repo = RepoSummary {
        name: a.index.name.clone(),
        files: a.index.files.len(),
        languages,
        unit_roots: a.index.unit_roots.clone(),
    };
    let flows: Vec<codeviz_core::workflow::FlowSummary> =
        codeviz_core::workflow::App::new(&a.profile, &a.facts, &a.targets)
            .candidates(None)
            .into_iter()
            .map(|f| f.summary)
            .collect();
    if json {
        let out = InspectJson {
            repo,
            profile: &a.profile,
            fact_counts: a.facts.counts(),
            flows,
            facts: &a.facts,
        };
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }

    let langs: Vec<String> = repo
        .languages
        .iter()
        .map(|(l, n)| format!("{l} {n}"))
        .collect();
    println!(
        "Repo {} — {} files ({})",
        repo.name,
        repo.files,
        langs.join(", ")
    );
    let p = &a.profile;
    println!("\nUnits");
    for u in &p.units {
        let kind = match u.kind {
            UnitKind::Service => "service",
            UnitKind::Frontend => "frontend",
            UnitKind::Worker => "worker",
            UnitKind::Gateway => "gateway",
            UnitKind::Library => "library",
        };
        let mut extra = Vec::new();
        if let Some(path) = &u.path {
            extra.push(if path.is_empty() {
                "./".to_string()
            } else {
                format!("{path}/")
            });
        }
        if !u.frameworks.is_empty() {
            extra.push(u.frameworks.join(" · "));
        } else if !u.languages.is_empty() {
            extra.push(u.languages.join(", "));
        }
        if let Some(i) = &u.image {
            extra.push(format!("image {i}"));
        }
        if !u.ports.is_empty() {
            extra.push(format!("ports {}", u.ports.join(" ")));
        }
        println!("  {:<18} {:<9} {}", u.id, kind, extra.join("  "));
    }
    println!("\nComponents");
    for c in &p.components {
        let kind = match c.kind {
            ComponentKind::Database => "database",
            ComponentKind::Cache => "cache",
            ComponentKind::Queue => "queue",
            ComponentKind::ExternalApi => "external",
        };
        let tech = match &c.version {
            Some(v) => format!("{} {v}", c.tech),
            None => c.tech.clone(),
        };
        let ev = a.facts.spans_of(&c.evidence);
        println!(
            "  {:<18} {:<9} {:<16} {}",
            c.id,
            kind,
            tech,
            ev.first().cloned().unwrap_or_default()
        );
    }
    println!("\nLinks");
    for l in &p.links {
        let ev = a.facts.spans_of(&l.evidence);
        let label = l
            .label
            .as_deref()
            .map(|t| format!(" ({t})"))
            .unwrap_or_default();
        let shown: Vec<&str> = ev.iter().take(3).map(String::as_str).collect();
        let more = if ev.len() > 3 {
            format!(" +{} more", ev.len() - 3)
        } else {
            String::new()
        };
        println!(
            "  {} → {}{label}   {}{more}",
            l.from,
            l.to,
            shown.join(", ")
        );
    }
    print_code_facts(&a);
    if !flows.is_empty() {
        println!("\nFlows (codeviz workflow --flow <name>)");
        for f in &flows {
            println!("  {:<24} {}", f.option(), f.entry);
        }
    }
    if !p.questions.is_empty() {
        println!("\nOpen questions (defaults used with --non-interactive)");
        for q in &p.questions {
            println!("  [{}] {}", q.id, q.text);
        }
    }
    if !p.assumptions.is_empty() {
        println!("\nAssumptions");
        for s in &p.assumptions {
            println!("  - {s}");
        }
    }
    let counts: Vec<String> = a
        .facts
        .counts()
        .iter()
        .map(|(k, n)| format!("{k} {n}"))
        .collect();
    println!("\nFacts: {} ({})", a.facts.len(), counts.join(", "));
    Ok(())
}

/// Routes, calls, data access, messages and auth found in code, per unit.
fn print_code_facts(a: &Analysis) {
    let mut by_unit: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
    for f in a.facts.facts.iter().filter(|f| f.kind.is_code()) {
        let unit = f
            .scope
            .as_deref()
            .and_then(|s| s.strip_prefix("unit:"))
            .unwrap_or("(no unit)");
        let what = match &f.kind {
            FactKind::Route {
                method,
                path,
                handler,
                ..
            } => {
                let h = handler
                    .as_deref()
                    .map(|h| format!(" → {h}"))
                    .unwrap_or_default();
                format!("route  {method:<6} {path}{h}")
            }
            FactKind::Mount { prefix, target, .. } => format!("mount  {prefix} ← {target}"),
            FactKind::OutboundCall {
                protocol,
                target,
                method,
                ..
            } => format!(
                "call   {protocol} {} {target}",
                method.as_deref().unwrap_or("")
            ),
            FactKind::DataAccess { store, op, entity } => {
                format!("data   {store} {op} {}", entity.as_deref().unwrap_or(""))
            }
            FactKind::Message {
                system,
                topic,
                direction,
            } => {
                let d = match direction {
                    MessageDirection::Produce => "→",
                    MessageDirection::Consume => "←",
                };
                format!("msg    {system} {d} {topic}")
            }
            FactKind::Auth { mechanism, detail } => {
                format!("auth   {mechanism} {}", detail.as_deref().unwrap_or(""))
            }
            FactKind::Navigation { target, .. } => format!("nav    → {target}"),
            FactKind::UiAction {
                event,
                label,
                handler,
                ..
            } => format!(
                "action {event} {}",
                label.as_deref().or(handler.as_deref()).unwrap_or("")
            ),
            // Links between facts; `inspect --json` has them.
            FactKind::Stack { .. } | FactKind::Component { .. } | FactKind::Function { .. } => {
                continue;
            }
        };
        by_unit
            .entry(unit)
            .or_default()
            .push(format!("{:<44} {}", what.trim_end(), f.span));
    }
    if by_unit.is_empty() {
        return;
    }
    const MAX: usize = 25;
    println!("\nCode facts");
    for (unit, lines) in by_unit {
        println!("  {unit}");
        for l in lines.iter().take(MAX) {
            println!("    {l}");
        }
        if lines.len() > MAX {
            println!(
                "    … {} more (inspect --json lists all)",
                lines.len() - MAX
            );
        }
    }
}

fn init(path: &Path, force: bool) -> Result<()> {
    let (a, root) = analyze(path, true)?;
    let file = root.join(CONFIG_FILE);
    if file.exists() && !force {
        bail!(
            "{} already exists (use --force to overwrite)",
            display_path(&file)
        );
    }
    let mut cfg = Config {
        output_dir: Some(codeviz_core::config::DEFAULT_OUTPUT_DIR.to_string()),
        ..Config::default()
    };
    for u in a
        .profile
        .units
        .iter()
        .filter(|u| u.kind != UnitKind::Library)
    {
        cfg.names.insert(unit_node_id(u), u.name.clone());
    }
    let header = "# codeviz configuration. Every key is optional.\n\
                  # provider = \"anthropic:claude-sonnet-5-5\"   # or openai:…, ollama:…, host\n\
                  # ignore = [\"legacy/**\"]\n\
                  # styles = \"codeviz-styles.toml\"           # overrides for the draw.io style presets\n\
                  # [names] renames diagram nodes by id; [answers] holds saved answers to questions.\n\n";
    std::fs::write(&file, format!("{header}{}", cfg.to_toml()?))
        .with_context(|| format!("writing {}", file.display()))?;
    println!("Wrote {}", display_path(&file));
    Ok(())
}
