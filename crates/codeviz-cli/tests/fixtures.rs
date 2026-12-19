//! End-to-end tests over the fixture repos in `tests/fixtures/`: snapshot the
//! stack profile, facts and final XML; check determinism and XML validity.

#![allow(clippy::unwrap_used)] // test-only helpers; unwrap is allowed in tests.

use std::path::{Path, PathBuf};
use std::process::Command;

const FIXTURES: &[&str] = &[
    "compose-multi",
    "go-gin",
    "java-spring",
    "node-express",
    "python-django",
    "python-fastapi",
    "python-flask",
    "rust-actix",
    "rust-axum",
    "ts-fastify",
    "ts-nest",
    "ts-nextjs",
    "ts-react",
];

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

/// A cache directory outside the fixtures, shared by the tests in this run.
fn test_cache() -> PathBuf {
    std::env::temp_dir().join(format!("codeviz-test-cache-{}", std::process::id()))
}

fn codeviz(args: &[&str]) -> std::process::Output {
    codeviz_with_cache(args, &test_cache())
}

/// The binary with a private cache and no way to reach a real model: API
/// keys removed and Ollama pointed at a closed port.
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

fn codeviz_with_cache(args: &[&str], cache: &Path) -> std::process::Output {
    let out = cmd(cache).args(args).output().expect("run codeviz");
    assert!(
        out.status.success(),
        "codeviz {args:?} failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn system(name: &str, out: &Path, extra: &[&str]) -> serde_json::Value {
    let dir = fixture(name);
    let mut args = vec![
        "system",
        dir.to_str().unwrap(),
        "--no-llm",
        "--non-interactive",
        "--no-open",
        "--json",
        "--out",
        out.to_str().unwrap(),
    ];
    args.extend_from_slice(extra);
    let o = codeviz(&args);
    let mut v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    v["output"] = "<out>".into();
    v
}

#[test]
fn inspect_snapshots() {
    for name in FIXTURES {
        let dir = fixture(name);
        let o = codeviz(&["inspect", dir.to_str().unwrap(), "--json"]);
        let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
        insta::assert_json_snapshot!(format!("inspect-{name}"), v);
    }
}

#[test]
fn system_snapshots_and_determinism() {
    let tmp = tempfile::tempdir().unwrap();
    for name in FIXTURES {
        let a = tmp.path().join(format!("{name}-a.drawio"));
        let b = tmp.path().join(format!("{name}-b.drawio"));
        let result = system(name, &a, &[]);
        system(name, &b, &[]);
        let xml_a = std::fs::read(&a).unwrap();
        let xml_b = std::fs::read(&b).unwrap();
        assert_eq!(xml_a, xml_b, "{name}: two runs differ");

        let xml = String::from_utf8(xml_a).unwrap();
        let pages = codeviz_drawio::check(&xml).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(pages.len(), 2, "{name}: expected diagram + legend pages");
        assert!(pages[0].vertices > 0, "{name}: empty diagram");

        insta::assert_json_snapshot!(format!("result-{name}"), result);
        insta::assert_snapshot!(format!("xml-{name}"), xml);
    }
}

#[test]
fn every_edge_has_evidence_or_is_marked_inferred() {
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("s.drawio");
    system("compose-multi", &out, &[]);
    let xml = std::fs::read_to_string(&out).unwrap();
    for obj in xml.split("<object ").skip(1) {
        let head = obj.split('>').next().unwrap();
        if !obj.contains("edge=\"1\"") {
            continue;
        }
        let has_evidence = !head.contains("evidence=\"\"");
        let inferred = head.contains("inferred=\"1\"");
        assert!(
            has_evidence ^ inferred,
            "edge must have evidence xor inferred: {head}"
        );
    }
}

#[test]
fn default_output_goes_to_docs_diagrams_and_fixtures_stay_clean() {
    // Copy a fixture so the default output path does not touch the repo.
    let tmp = tempfile::tempdir().unwrap();
    let src = fixture("node-express");
    for f in ["package.json", "index.js", "Dockerfile"] {
        std::fs::copy(src.join(f), tmp.path().join(f)).unwrap();
    }
    codeviz(&[
        "system",
        tmp.path().to_str().unwrap(),
        "--no-llm",
        "--no-open",
    ]);
    assert!(tmp.path().join("docs/diagrams/system.drawio").is_file());
    assert!(!src.join("docs").exists(), "fixture was written to");

    // Without the override, the fact cache lives in the repo's .codeviz/.
    let o = Command::new(env!("CARGO_BIN_EXE_codeviz"))
        .env_remove("CODEVIZ_CACHE_DIR")
        .args(["inspect", tmp.path().to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(o.status.success());
    assert!(tmp.path().join(".codeviz/facts").is_dir());

    for name in FIXTURES {
        assert!(
            !fixture(name).join(".codeviz").exists(),
            "{name}: cache written into the fixture"
        );
    }
}

#[test]
fn focus_narrows_the_diagram() {
    let tmp = tempfile::tempdir().unwrap();
    let full = system("compose-multi", &tmp.path().join("full.drawio"), &[]);
    let focused = system(
        "compose-multi",
        &tmp.path().join("f.drawio"),
        &["--focus", "worker"],
    );
    assert!(focused["nodes"].as_u64() < full["nodes"].as_u64());
    let xml = std::fs::read_to_string(tmp.path().join("f.drawio")).unwrap();
    assert!(xml.contains("codeviz_id=\"job-worker\""));
    assert!(!xml.contains("codeviz_id=\"web-web\""));

    let bad = cmd(&test_cache())
        .args([
            "system",
            fixture("compose-multi").to_str().unwrap(),
            "--no-llm",
            "--no-open",
            "--focus",
            "nope",
        ])
        .args(["--out", tmp.path().join("x.drawio").to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("matched nothing"));
}

#[test]
fn saved_answers_and_names_change_the_diagram() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    copy_dir(&fixture("compose-multi"), &repo);
    std::fs::write(
        repo.join("codeviz.toml"),
        "[answers]\n\"what-is-geocoder\" = 2\n\"what-is-partner\" = 1\n\n[names]\n\"svc-api\" = \"Orders API\"\n",
    )
    .unwrap();
    let out = tmp.path().join("s.drawio");
    let r = system_at(&repo, &out);
    let xml = std::fs::read_to_string(&out).unwrap();
    assert!(xml.contains("label=\"Orders API"));
    assert!(!xml.contains("codeviz_id=\"ext-geocoder\""));
    // "Internal service" draws the external as a service and still validates.
    assert!(xml.contains("codeviz_id=\"svc-partner\""));
    let answered = r["answered"].as_array().unwrap();
    assert!(
        answered
            .iter()
            .any(|a| a["id"] == "what-is-geocoder" && a["source"] == "saved")
    );
}

#[test]
fn drawio_cli_export_when_installed() {
    let Ok(drawio) = which("drawio") else {
        eprintln!("drawio CLI not installed; skipping SVG export check");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("s.drawio");
    system("compose-multi", &out, &[]);
    let svg = tmp.path().join("s.svg");
    let status = Command::new(drawio)
        .args([
            "-x",
            "-f",
            "svg",
            "-o",
            svg.to_str().unwrap(),
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(svg.is_file());
}

fn which(bin: &str) -> Result<PathBuf, ()> {
    let path = std::env::var_os("PATH").ok_or(())?;
    std::env::split_paths(&path)
        .map(|p| p.join(bin))
        .find(|p| p.is_file())
        .ok_or(())
}

fn system_at(repo: &Path, out: &Path) -> serde_json::Value {
    let o = codeviz(&[
        "system",
        repo.to_str().unwrap(),
        "--no-llm",
        "--no-open",
        "--json",
        "--out",
        out.to_str().unwrap(),
    ]);
    serde_json::from_slice(&o.stdout).unwrap()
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
fn inferred_edges_are_dashed_and_listed_on_the_legend() {
    // A frontend with no published port: the User → web edge has no evidence.
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("site");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(
        repo.join("package.json"),
        r#"{"name":"site","scripts":{"dev":"next dev"},"dependencies":{"next":"15","react":"19"}}"#,
    )
    .unwrap();
    let out = tmp.path().join("s.drawio");
    let r = system_at(&repo, &out);
    assert_eq!(r["inferred_edges"], 1);
    let xml = std::fs::read_to_string(&out).unwrap();
    let edge = xml
        .split("<object ")
        .find(|o| o.contains("edge=\"1\""))
        .unwrap();
    assert!(edge.contains("inferred=\"1\""));
    assert!(edge.contains("dashed=1;strokeColor=#999999"));
    assert!(edge.contains("label=\"HTTPS (inferred)\""));
    assert!(xml.contains("• User → site"));
}

#[test]
fn no_llm_always_draws_something_or_says_why() {
    let tmp = tempfile::tempdir().unwrap();
    // Script-only repo: one unit for the repo with its languages.
    let scripts = tmp.path().join("scripts");
    std::fs::create_dir_all(scripts.join("bin")).unwrap();
    std::fs::write(scripts.join("bin/run.py"), "print(1)\n").unwrap();
    let r = system_at(&scripts, &tmp.path().join("a.drawio"));
    assert_eq!(r["nodes"], 1);
    let xml = std::fs::read_to_string(tmp.path().join("a.drawio")).unwrap();
    assert!(xml.contains("codeviz_id=\"svc-scripts\""));
    assert!(xml.contains("Python"));

    // Empty repo: a valid file, a warning, and a legend note.
    let empty = tmp.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    let r = system_at(&empty, &tmp.path().join("b.drawio"));
    assert_eq!(r["nodes"], 0);
    assert!(
        r["warnings"][0]
            .as_str()
            .unwrap()
            .contains("nothing to draw")
    );
    let xml = std::fs::read_to_string(tmp.path().join("b.drawio")).unwrap();
    codeviz_drawio::check(&xml).unwrap();
    assert!(xml.contains("Empty diagram"));
}

/// The fact cache changes speed, never output: a cold and a warm run give
/// byte-identical XML, and `--no-cache` writes nothing.
#[test]
fn cold_and_warm_fact_cache_give_identical_output() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let dir = fixture("compose-multi");
    let run = |out: &str, extra: &[&str]| {
        let out = tmp.path().join(out);
        let mut args = vec![
            "system",
            dir.to_str().unwrap(),
            "--no-llm",
            "--non-interactive",
            "--no-open",
            "--out",
            out.to_str().unwrap(),
        ];
        args.extend_from_slice(extra);
        codeviz_with_cache(&args, &cache);
        std::fs::read_to_string(out).unwrap()
    };
    let cold = run("cold.drawio", &[]);
    let entries = std::fs::read_dir(cache.join("facts")).unwrap().count();
    assert!(entries > 0, "cold run filled the cache");
    let warm = run("warm.drawio", &[]);
    assert_eq!(cold, warm);

    let uncached = tmp.path().join("nocache");
    let out = tmp.path().join("n.drawio");
    codeviz_with_cache(
        &[
            "system",
            dir.to_str().unwrap(),
            "--no-llm",
            "--non-interactive",
            "--no-open",
            "--no-cache",
            "--out",
            out.to_str().unwrap(),
        ],
        &uncached,
    );
    assert_eq!(std::fs::read_to_string(out).unwrap(), cold);
    assert!(!uncached.exists(), "--no-cache wrote a cache");
}
