//! `codeviz`: turn a codebase into editable draw.io diagrams.

mod open;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};
use codeviz_core::cache::Cache;
use codeviz_core::config::{CACHE_DIR, CONFIG_FILE, Config};
use codeviz_core::facts::{FactKind, MessageDirection};
use codeviz_core::fallback::unit_node_id;
use codeviz_core::ir::DiagramKind;
use codeviz_core::pipeline::{self, Analysis, RunConfig, RunResult, Stages};
use codeviz_core::stack::{ComponentKind, UnitKind};
use codeviz_drawio::{DrawioRenderer, StylePresets};
use codeviz_extract::CodeExtractor;
use codeviz_infer::Inferrer;
use codeviz_layout::LayeredLayouter;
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

#[derive(Args)]
struct SystemArgs {
    /// Repo to analyze.
    #[arg(default_value = ".")]
    path: PathBuf,
    /// Limit to a subsystem, e.g. `services/billing` or `checkout`.
    #[arg(long)]
    focus: Option<String>,
    /// 1 = deployable units, 2 = + modules, 3 = + key classes.
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u8).range(1..=3))]
    depth: u8,
    /// Output file (default: docs/diagrams/system.drawio under the repo).
    #[arg(long)]
    out: Option<PathBuf>,
    /// Facts-only diagram: deterministic grouping, no model call.
    #[arg(long)]
    no_llm: bool,
    /// Never prompt; use defaults and record each assumption on the legend page.
    #[arg(long)]
    non_interactive: bool,
    /// Open the result in draw.io (default when stdout is a terminal).
    #[arg(long, overrides_with = "no_open")]
    open: bool,
    /// Do not open the result.
    #[arg(long)]
    no_open: bool,
    /// Machine-readable result.
    #[arg(long)]
    json: bool,
    /// Do not read or write the fact cache.
    #[arg(long)]
    no_cache: bool,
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
    layouter: LayeredLayouter,
    renderer: DrawioRenderer,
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
            layouter: LayeredLayouter::default(),
            renderer: DrawioRenderer::new(styles),
        })
    }

    fn stages(&self) -> Stages<'_> {
        Stages {
            scanner: &self.scanner,
            inferrer: &self.inferrer,
            extractor: &self.extractor,
            layouter: &self.layouter,
            renderer: &self.renderer,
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
        Command::System(args) => system(args),
        Command::Inspect {
            path,
            json,
            no_cache,
        } => inspect(&path, json, !no_cache),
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

fn system(args: SystemArgs) -> Result<()> {
    let root = repo_root(&args.path)?;
    let config = Config::load(&root)?;
    let stages = DefaultStages::new(&root, &config, !args.no_cache)?;
    let out = match &args.out {
        Some(o) if o.is_absolute() => Some(o.clone()),
        Some(o) => Some(std::env::current_dir()?.join(o)),
        None => None,
    };
    let cfg = RunConfig {
        root,
        kind: DiagramKind::System,
        focus: args.focus.clone(),
        depth: args.depth,
        out,
        // No LLM provider exists yet, so every run is facts-only for now.
        no_llm: args.no_llm,
        non_interactive: args.non_interactive || !std::io::stdin().is_terminal(),
        config,
    };
    let result = pipeline::run(&cfg, &stages.stages())?;

    if args.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        print_result(&result);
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

fn print_result(r: &RunResult) {
    for w in &r.warnings {
        eprintln!("warning: {w}");
    }
    let out = r
        .output
        .as_deref()
        .map(|o| display_path(Path::new(o)))
        .unwrap_or_default();
    println!(
        "Wrote {out}: {} nodes, {} edges ({} inferred), {}.",
        r.nodes, r.edges, r.inferred_edges, r.synthesis
    );
    if !r.assumptions.is_empty() {
        println!("Assumptions (also on the legend page):");
        for a in &r.assumptions {
            println!("  - {a}");
        }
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
    if json {
        let out = InspectJson {
            repo,
            profile: &a.profile,
            fact_counts: a.facts.counts(),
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
            FactKind::Stack { .. } => continue,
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
