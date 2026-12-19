//! End-to-end tests of the LLM path with recorded responses (`--provider
//! replay:<file>`). No test here can reach a real model: API keys are removed
//! from the environment and Ollama points at a closed port. The one test that
//! calls a real model is `#[ignore]`d.

#![allow(clippy::unwrap_used)] // test-only helpers; unwrap is allowed in tests.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> PathBuf {
    root().join("tests/fixtures").join(name)
}

fn recorded(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/llm")
        .join(name);
    format!("replay:{}", p.display())
}

/// The binary with a private cache and no way to reach a real model.
fn cmd(cache: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_codeviz"));
    c.env("CODEVIZ_CACHE_DIR", cache)
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .env_remove("ANTHROPIC_BASE_URL")
        .env_remove("OPENAI_API_KEY")
        .env_remove("OPENAI_BASE_URL")
        .env("OLLAMA_HOST", "http://127.0.0.1:9");
    c
}

fn ok(o: Output) -> serde_json::Value {
    assert!(
        o.status.success(),
        "codeviz failed:\n{}",
        String::from_utf8_lossy(&o.stderr)
    );
    serde_json::from_slice(&o.stdout).unwrap()
}

/// `codeviz system <repo> --non-interactive --no-open --json --out <out> <extra>`.
fn system(cache: &Path, repo: &Path, out: &Path, extra: &[&str]) -> serde_json::Value {
    ok(cmd(cache)
        .args(["system", repo.to_str().unwrap()])
        .args(["--non-interactive", "--no-open", "--json", "--out"])
        .arg(out)
        .args(extra)
        .output()
        .unwrap())
}

fn warnings(r: &serde_json::Value) -> String {
    r["warnings"]
        .as_array()
        .map(|w| {
            w.iter()
                .map(|x| x.as_str().unwrap_or_default())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()));
        } else {
            std::fs::copy(&p, to.join(e.file_name())).unwrap();
        }
    }
}

#[test]
fn model_output_is_validated_and_drawn() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("s.drawio");
    let provider = recorded("compose-multi.json");
    let r = system(
        &tmp.path().join("cache"),
        &fixture("compose-multi"),
        &out,
        &["--provider", &provider],
    );
    assert_eq!(r["synthesis"], "replay:compose-multi.json");
    assert_eq!(r["inferred_edges"], 0);
    assert_eq!(warnings(&r), "");
    // The model's question was answered with its default and recorded.
    let model_q = r["answered"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "geocoder-in-use")
        .unwrap();
    assert_eq!(model_q["source"], "default");
    assert!(
        r["assumptions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a.as_str().unwrap().ends_with("[geocoder-in-use]"))
    );

    let xml = std::fs::read_to_string(&out).unwrap();
    let pages = codeviz_drawio::check(&xml).unwrap();
    assert_eq!(pages.len(), 2);
    assert!(xml.contains("Orders API"));
    assert!(
        !xml.contains("geocoder-in-use\" kind"),
        "questions are not drawn"
    );
    insta::assert_snapshot!("xml-llm-compose-multi", xml);
}

#[test]
fn cached_response_reruns_without_the_model_and_byte_identical() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let replay = tmp.path().join("resp.json");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/llm/compose-multi.json"),
        &replay,
    )
    .unwrap();
    let provider = format!("replay:{}", replay.display());
    let (a, b) = (tmp.path().join("a.drawio"), tmp.path().join("b.drawio"));
    let first = system(
        &cache,
        &fixture("compose-multi"),
        &a,
        &["--provider", &provider],
    );
    assert_eq!(
        first["cached"],
        serde_json::Value::Null,
        "first run calls the model"
    );

    // Any model call now fails; the rerun must come from the cache.
    std::fs::write(&replay, r#"{"error": "the model must not be called"}"#).unwrap();
    let second = system(
        &cache,
        &fixture("compose-multi"),
        &b,
        &["--provider", &provider],
    );
    assert_eq!(second["cached"], true);
    assert_eq!(second["synthesis"], first["synthesis"]);
    assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());

    // --no-cache skips it, so the (now failing) model is called and the run
    // falls back.
    let third = system(
        &cache,
        &fixture("compose-multi"),
        &tmp.path().join("c.drawio"),
        &["--provider", &provider, "--no-cache"],
    );
    assert_eq!(third["synthesis"], "facts-only (fallback)");
}

#[test]
fn one_repair_turn_fixes_invalid_output() {
    let tmp = tempfile::tempdir().unwrap();
    let provider = recorded("compose-multi-repair.json");
    let r = system(
        &tmp.path().join("cache"),
        &fixture("compose-multi"),
        &tmp.path().join("s.drawio"),
        &["--provider", &provider],
    );
    assert_eq!(r["synthesis"], "replay:compose-multi-repair.json");
    let w = warnings(&r);
    assert!(w.contains("repair turn fixed it"), "{w}");
    assert!(w.contains("unknown fact `fdeadbeef000`"), "{w}");
    assert!(w.contains("unknown node `svc-ghost`"), "{w}");
}

#[test]
fn two_failures_fall_back_to_the_facts_only_diagram() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let (llm, plain) = (
        tmp.path().join("llm.drawio"),
        tmp.path().join("plain.drawio"),
    );
    let provider = recorded("compose-multi-invalid.json");
    let r = system(
        &cache,
        &fixture("compose-multi"),
        &llm,
        &["--provider", &provider],
    );
    assert_eq!(r["synthesis"], "facts-only (fallback)");
    let w = warnings(&r);
    assert!(w.contains("failed validation twice"), "{w}");
    system(&cache, &fixture("compose-multi"), &plain, &["--no-llm"]);
    assert_eq!(std::fs::read(&llm).unwrap(), std::fs::read(&plain).unwrap());
    // Rejected responses are not kept, so the next run asks the model again.
    let kept = std::fs::read_dir(cache.join("llm"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(kept, 0, "a rejected response stayed in the cache");
}

#[test]
fn name_overrides_apply_to_model_output() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    copy_dir(&fixture("compose-multi"), &repo);
    // Keyed by detected name and by node id.
    std::fs::write(
        repo.join("codeviz.toml"),
        "[names]\napi = \"Checkout API\"\n\"db-db\" = \"Main DB\"\n",
    )
    .unwrap();
    let out = tmp.path().join("s.drawio");
    let provider = recorded("compose-multi.json");
    system(
        &tmp.path().join("cache"),
        &repo,
        &out,
        &["--provider", &provider],
    );
    let xml = std::fs::read_to_string(&out).unwrap();
    assert!(xml.contains("Checkout API"), "override by detected name");
    assert!(xml.contains("Main DB"), "override by node id");
    assert!(!xml.contains("label=\"Orders API"), "model label replaced");
}

#[test]
fn hostile_model_strings_stay_escaped_and_ids_stay_safe() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("s.drawio");
    let provider = recorded("compose-multi-hostile.json");
    let r = system(
        &tmp.path().join("cache"),
        &fixture("compose-multi"),
        &out,
        &["--provider", &provider],
    );
    // Ids `1` and `Legend-Title` would collide with draw.io's root cell and
    // the legend page; they are rejected and repaired.
    assert_eq!(r["synthesis"], "replay:compose-multi-hostile.json");
    let w = warnings(&r);
    assert!(w.contains("id `1`"), "{w}");
    assert!(w.contains("id `legend-title`"), "{w}");
    let xml = std::fs::read_to_string(&out).unwrap();
    codeviz_drawio::check(&xml).unwrap();
    assert!(!xml.contains("<script>"));
    assert!(!xml.contains("<b>Orders"));
    let mut ids = std::collections::BTreeSet::new();
    for part in xml.split(" id=\"").skip(1) {
        let id = part.split('"').next().unwrap();
        assert!(ids.insert(id.to_string()), "duplicate cell id {id}");
    }
}

#[test]
fn provider_errors_fall_back_and_say_why() {
    let tmp = tempfile::tempdir().unwrap();
    let provider = recorded("error.json");
    let r = system(
        &tmp.path().join("cache"),
        &fixture("compose-multi"),
        &tmp.path().join("s.drawio"),
        &["--provider", &provider],
    );
    assert_eq!(r["synthesis"], "facts-only (fallback)");
    assert!(warnings(&r).contains("HTTP 529 overloaded"));
}

#[test]
fn without_a_provider_the_run_is_facts_only_with_a_warning() {
    let tmp = tempfile::tempdir().unwrap();
    let r = system(
        &tmp.path().join("cache"),
        &fixture("compose-multi"),
        &tmp.path().join("s.drawio"),
        &[],
    );
    assert_eq!(r["synthesis"], "facts-only");
    assert!(warnings(&r).contains("no LLM provider found"));
}

#[test]
fn an_explicit_provider_without_a_key_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let o = cmd(&tmp.path().join("cache"))
        .args(["system", fixture("compose-multi").to_str().unwrap()])
        .args(["--provider", "anthropic", "--no-open", "--out"])
        .arg(tmp.path().join("s.drawio"))
        .output()
        .unwrap();
    assert!(!o.status.success());
    assert!(String::from_utf8_lossy(&o.stderr).contains("ANTHROPIC_API_KEY"));
}

#[test]
fn answer_saves_answers_and_redraws() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    copy_dir(&fixture("compose-multi"), &repo);
    let cache = tmp.path().join("cache");
    let out = tmp.path().join("s.drawio");
    let provider = recorded("compose-multi.json");
    let first = system(&cache, &repo, &out, &["--provider", &provider]);
    let run_id = first["run_id"].as_str().unwrap();

    let answers = tmp.path().join("answers.yaml");
    std::fs::write(
        &answers,
        "what-is-partner: 1\ngeocoder-in-use: false\nnot-asked: 3\n",
    )
    .unwrap();
    let second = ok(cmd(&cache)
        .args([
            "answer",
            run_id,
            repo.to_str().unwrap(),
            "--json",
            "--no-open",
        ])
        .arg("--answers")
        .arg(&answers)
        .output()
        .unwrap());

    let toml = std::fs::read_to_string(repo.join("codeviz.toml")).unwrap();
    assert!(toml.contains("what-is-partner = 1"), "{toml}");
    assert!(
        toml.contains("Keep it on the diagram? → no"),
        "model answers keep their question: {toml}"
    );
    assert!(!toml.contains("not-asked"), "{toml}");

    let source = |id: &str| {
        second["answered"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["id"] == id)
            .map(|a| a["source"].clone())
    };
    assert_eq!(source("what-is-partner"), Some("saved".into()));
    assert_eq!(source("geocoder-in-use"), Some("saved".into()));
    assert_eq!(source("what-is-geocoder"), Some("default".into()));
    // The partner is now drawn as an internal service.
    let xml = std::fs::read_to_string(&out).unwrap();
    assert!(xml.contains("Partner"));

    let unknown = cmd(&cache)
        .args(["answer", "0000000000000000", repo.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!unknown.status.success());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("no record of run"));
}

/// `codeviz workflow <repo> --flow <flow> --non-interactive --no-open --json --out <out> <extra>`.
fn workflow(
    cache: &Path,
    repo: &Path,
    flow: &str,
    out: &Path,
    extra: &[&str],
) -> serde_json::Value {
    ok(cmd(cache)
        .args(["workflow", repo.to_str().unwrap(), "--flow", flow])
        .args(["--non-interactive", "--no-open", "--json", "--out"])
        .arg(out)
        .args(extra)
        .output()
        .unwrap())
}

#[test]
fn workflow_model_output_gets_lanes_and_is_validated() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let repo = fixture("ts-fullstack");
    let provider = recorded("ts-fullstack-cart.json");
    let out = tmp.path().join("w.drawio");
    let r = workflow(&cache, &repo, "cart", &out, &["--provider", &provider]);
    assert_eq!(
        r["synthesis"],
        "replay:ts-fullstack-cart.json",
        "{}",
        warnings(&r)
    );
    assert_eq!(r["title"], "Cart and checkout");
    assert_eq!(r["inferred_edges"], 1);
    let xml = std::fs::read_to_string(&out).unwrap();
    codeviz_drawio::check(&xml).unwrap();
    // The model left `groups` empty: codeviz put every node in its lane.
    assert!(xml.contains("codeviz_id=\"lane-external\""));
    assert!(xml.contains("label=\"Payment accepted?\""));
    let dashed = xml
        .split("<object ")
        .find(|o| o.contains("codeviz_id=\"e14\""))
        .unwrap();
    assert!(dashed.contains("inferred=\"1\""));

    // The second run comes from the response cache, byte-identical; --focus
    // narrows the candidate flows, not the drawing.
    let again = tmp.path().join("w2.drawio");
    let r2 = workflow(
        &cache,
        &repo,
        "cart",
        &again,
        &["--provider", &provider, "--focus", "cart"],
    );
    assert_eq!(r2["cached"], true);
    assert_eq!(std::fs::read_to_string(&again).unwrap(), xml);

    // `[names]` wins over the model's labels, as in system diagrams.
    let copy = tmp.path().join("shop");
    copy_dir(&repo, &copy);
    std::fs::write(
        copy.join("codeviz.toml"),
        "[names]\n\"db\" = \"Orders DB\"\n",
    )
    .unwrap();
    let named = tmp.path().join("w3.drawio");
    workflow(&cache, &copy, "cart", &named, &["--provider", &provider]);
    let xml = std::fs::read_to_string(&named).unwrap();
    assert!(
        xml.contains("label=\"Orders DB"),
        "model label kept over [names]"
    );
    assert!(!xml.contains("Shop database"));
}

/// Calls a real model. Run by hand with a key set:
/// `cargo test -p codeviz-cli --test llm -- --ignored`.
#[test]
#[ignore = "calls a real LLM API; needs ANTHROPIC_API_KEY, OPENAI_API_KEY or Ollama"]
fn real_model_smoke() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("s.drawio");
    let o = Command::new(env!("CARGO_BIN_EXE_codeviz"))
        .env("CODEVIZ_CACHE_DIR", tmp.path().join("cache"))
        .args(["system", fixture("compose-multi").to_str().unwrap()])
        .args(["--non-interactive", "--no-open", "--json", "--out"])
        .arg(&out)
        .output()
        .unwrap();
    let r = ok(o);
    eprintln!("{}", serde_json::to_string_pretty(&r).unwrap());
    let synthesis = r["synthesis"].as_str().unwrap();
    assert!(
        !synthesis.starts_with("facts-only"),
        "the model output was not used: {}",
        warnings(&r)
    );
    codeviz_drawio::check(&std::fs::read_to_string(&out).unwrap()).unwrap();
}
