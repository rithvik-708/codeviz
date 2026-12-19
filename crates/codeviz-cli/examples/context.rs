//! Print the context a model would receive for a repo, or the facts-only
//! draft as JSON:
//! `cargo run -p codeviz-cli --example context -- <repo> [workflow <flow>] [draft]`.

use std::path::PathBuf;

use codeviz_core::fallback::{self, FallbackOptions};
use codeviz_core::ir::DiagramKind;
use codeviz_core::pipeline::{self, RunConfig, Stages};
use codeviz_core::synth::SynthContext;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let root: PathBuf = args.next().unwrap_or_else(|| ".".into()).into();
    let root = root.canonicalize()?;
    let rest: Vec<String> = args.collect();
    let draft_only = rest.iter().any(|a| a == "draft");
    let flow_name = rest
        .iter()
        .position(|a| a == "workflow")
        .and_then(|i| rest.get(i + 1))
        .cloned();
    let styles = codeviz_drawio::StylePresets::builtin()?;
    let (scanner, inferrer) = (
        codeviz_scan::FsScanner::default(),
        codeviz_infer::Inferrer::default(),
    );
    let extractor = codeviz_extract::CodeExtractor::new(None);
    let (layouter, renderer) = (
        codeviz_layout::DefaultLayouter::default(),
        codeviz_drawio::DrawioRenderer::new(styles),
    );
    let stages = Stages {
        scanner: &scanner,
        inferrer: &inferrer,
        extractor: &extractor,
        layouter: &layouter,
        renderer: &renderer,
        synthesizer: None,
        clarifier: None,
    };
    let cfg = RunConfig::new(root.clone(), DiagramKind::System);
    let a = pipeline::analyze(&cfg, &stages)?;
    let opts = FallbackOptions {
        repo_name: &a.index.name,
        names: None,
        answers: None,
    };
    let (draft, answered) = fallback::system_diagram(&a.profile, &a.facts, &opts);
    if let Some(name) = flow_name {
        let app = codeviz_core::workflow::App::new(&a.profile, &a.facts, &a.targets);
        let flows = app.candidates(None);
        let flow = codeviz_core::workflow::find_flow(&flows, &name)
            .ok_or_else(|| anyhow::anyhow!("no flow named {name}"))?;
        let drawn = codeviz_core::workflow::draw::diagram(&app, flow, &draft, &a.index.name);
        if draft_only {
            println!("{}", serde_json::to_string_pretty(&drawn.diagram)?);
            return Ok(());
        }
        let ctx = SynthContext {
            kind: DiagramKind::Workflow,
            repo_name: &a.index.name,
            root: &root,
            profile: &a.profile,
            facts: &a.facts,
            focus: None,
            depth: 1,
            answered: &[],
            draft: &drawn.diagram,
            flow: Some(codeviz_core::synth::FlowContext {
                name: flow.name(),
                steps: &drawn.steps,
            }),
            final_pass: false,
        };
        print!("{}", codeviz_llm::context::build(&ctx));
        return Ok(());
    }
    if draft_only {
        println!("{}", serde_json::to_string_pretty(&draft)?);
        return Ok(());
    }
    let ctx = SynthContext {
        kind: DiagramKind::System,
        repo_name: &a.index.name,
        root: &root,
        profile: &a.profile,
        facts: &a.facts,
        focus: None,
        depth: 1,
        answered: &answered,
        draft: &draft,
        flow: None,
        final_pass: false,
    };
    print!("{}", codeviz_llm::context::build(&ctx));
    Ok(())
}
