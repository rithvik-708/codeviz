//! Print the context a model would receive for a repo, and the facts-only
//! draft as JSON: `cargo run -p codeviz-cli --example context -- <repo> [draft]`.

use std::path::PathBuf;

use codeviz_core::fallback::{self, FallbackOptions};
use codeviz_core::ir::DiagramKind;
use codeviz_core::pipeline::{self, RunConfig, Stages};
use codeviz_core::synth::SynthContext;

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let root: PathBuf = args.next().unwrap_or_else(|| ".".into()).into();
    let root = root.canonicalize()?;
    let draft_only = args.next().as_deref() == Some("draft");
    let styles = codeviz_drawio::StylePresets::builtin()?;
    let (scanner, inferrer) = (
        codeviz_scan::FsScanner::default(),
        codeviz_infer::Inferrer::default(),
    );
    let extractor = codeviz_extract::CodeExtractor::new(None);
    let (layouter, renderer) = (
        codeviz_layout::LayeredLayouter::default(),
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
        final_pass: false,
    };
    print!("{}", codeviz_llm::context::build(&ctx));
    Ok(())
}
