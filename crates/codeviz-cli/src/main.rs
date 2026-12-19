//! `codeviz`: turn a codebase into editable draw.io diagrams.

mod open;
mod prompt;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use codeviz_core::cache::Cache;
use codeviz_core::clarify::{Clarified, Clarifier};
use codeviz_core::config::{CONFIG_FILE, Config};
use codeviz_core::facts::{FactKind, MessageDirection};
use codeviz_core::fallback::unit_node_id;
use codeviz_core::ir::AnswerSource;
use codeviz_core::ir::DiagramKind;
use codeviz_core::pipeline::{Analysis, RunResult, RunStatus};
use codeviz_core::stack::{ComponentKind, UnitKind};
use codeviz_mcp::app::{self, DrawOptions, cache_dir, repo_root};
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
        /// Also export images with the draw.io desktop app, e.g. `svg,png`.
        #[arg(long, value_delimiter = ',', default_value = "drawio")]
        format: Vec<String>,
    },
    /// Write codeviz.toml with detected defaults.
    Init {
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Overwrite an existing codeviz.toml.
        #[arg(long)]
        force: bool,
    },
    /// Serve the codeviz tools over MCP on stdin and stdout, for agents such
    /// as Claude Code and Codex. Logs go to stderr; stdout carries only
    /// protocol messages.
    Mcp,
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
    /// Also export images with the draw.io desktop app, e.g. `drawio,svg,png`.
    #[arg(long, value_delimiter = ',', default_value = "drawio")]
    format: Vec<String>,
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
            format,
        } => answer(&run_id, &path, answers.as_deref(), json, no_open, format),
        Command::Init { path, force } => init(&path, force),
        Command::Mcp => {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()?;
            rt.block_on(codeviz_mcp::serve_stdio())?;
            Ok(())
        }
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
    let formats = codeviz_mcp::export::parse_formats(&args.format).map_err(anyhow::Error::msg)?;
    let mut answers = std::collections::BTreeMap::new();
    if let Some(file) = &args.answers {
        // Answers from a file apply to this run only; they are not saved.
        answers = prompt::load_answers(file)?;
    }
    let out = match &args.out {
        Some(o) if o.is_absolute() => Some(o.clone()),
        Some(o) => Some(std::env::current_dir()?.join(o)),
        None => None,
    };
    let non_interactive = !interactive(args.non_interactive);
    let opts = DrawOptions {
        path: args.path.clone(),
        kind: target.kind,
        focus: target.focus,
        depth: target.depth,
        flow: target.flow,
        out,
        no_llm: args.no_llm,
        provider: args.provider.clone(),
        model: args.model.clone(),
        non_interactive,
        use_cache: !args.no_cache,
        answers,
    };
    let prepared = app::prepare(&opts)?;
    // Say which model gets the repo's facts before the call, not after it.
    if !prepared.cfg.no_llm
        && let Some(n) = &prepared.note
    {
        eprintln!("{n}");
    }
    let clarifier = prompt::TerminalClarifier;
    let mut result = prepared.run(
        (!non_interactive).then_some(&clarifier as &dyn Clarifier),
        false,
    )?;
    app::export_result(&mut result, &formats);
    let root = prepared.cfg.root.clone();
    drop(prepared);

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
    format: Vec<String>,
) -> Result<()> {
    let root = repo_root(path)?;
    let rec = app::load_record(&root, run_id)?;
    let given = match answers {
        Some(file) => prompt::load_answers(file)?,
        None if interactive(false) => match prompt::TerminalClarifier.ask(&rec.questions)? {
            Clarified::Answers(a) => a,
            Clarified::Pause => bail!("no answers given"),
        },
        None => bail!("not a terminal: pass the answers with --answers <file>"),
    };
    let done = app::answer(&rec, &given)?;
    for id in &done.ignored {
        eprintln!("warning: ignored an answer that does not fit `{id}`");
    }
    if let Some(p) = &done.saved {
        eprintln!(
            "Saved {} answer(s) to {}.",
            done.saved_count,
            display_path(p)
        );
    }
    let o = done.opts;
    let args = DrawArgs {
        path: o.path,
        out: o.out,
        no_llm: o.no_llm,
        non_interactive: true,
        provider: o.provider,
        model: None,
        answers: None,
        open: false,
        no_open,
        json,
        no_cache: false,
        format,
    };
    let target = Target {
        kind: o.kind,
        focus: o.focus,
        depth: o.depth,
        flow: o.flow,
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
    for e in &r.exports {
        println!("Exported {}.", display_path(Path::new(e)));
    }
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
    Ok(app::analyze(path, use_cache)?)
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
