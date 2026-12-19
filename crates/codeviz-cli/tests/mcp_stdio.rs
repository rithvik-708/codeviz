//! `codeviz mcp` as an agent runs it: a child process speaking JSON-RPC on
//! stdin and stdout. Stdout must carry protocol messages only. API keys are
//! removed and Ollama points at a closed port, so no real model is reached.

#![allow(clippy::unwrap_used)] // test-only helpers; unwrap is allowed in tests.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let name = e.file_name();
        if name == ".codeviz" || name == "docs" {
            continue;
        }
        if e.path().is_dir() {
            copy_dir(&e.path(), &to.join(&name));
        } else {
            std::fs::copy(e.path(), to.join(&name)).unwrap();
        }
    }
}

#[test]
fn stdio_server_speaks_only_json_rpc() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("ts-fullstack");
    copy_dir(&fixture("ts-fullstack"), &repo);
    let recorded = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/llm/ts-fullstack-cart.json");

    let mut child = Command::new(env!("CARGO_BIN_EXE_codeviz"))
        .arg("mcp")
        .env("CODEVIZ_CACHE_DIR", tmp.path().join("cache"))
        // A key in the environment is ignored: the agent is the model. The
        // base URLs go nowhere, so a call would fail rather than spend.
        .env("ANTHROPIC_API_KEY", "sk-ant-not-used")
        .env("ANTHROPIC_BASE_URL", "http://127.0.0.1:9")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        .env_remove("OPENAI_API_KEY")
        .env("OPENAI_BASE_URL", "http://127.0.0.1:9")
        .env("OLLAMA_HOST", "http://127.0.0.1:9")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut send = |v: Value| {
        writeln!(stdin, "{v}").unwrap();
        stdin.flush().unwrap();
    };
    // Every line on stdout is a JSON-RPC message; return the response to `id`.
    let mut recv = |id: u64| -> Value {
        loop {
            let line = lines.next().unwrap().unwrap();
            let m: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("not JSON-RPC on stdout ({e}): {line}"));
            assert_eq!(m["jsonrpc"], "2.0", "{line}");
            if m["id"] == id {
                return m;
            }
        }
    };

    send(
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-11-25", "capabilities": {},
        "clientInfo": {"name": "test", "version": "0"}}}),
    );
    assert_eq!(recv(1)["result"]["serverInfo"]["name"], "codeviz");
    send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));

    // No provider: the draft, plus what the agent needs to finish it.
    send(
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "codeviz_system", "arguments": {"path": repo}}}),
    );
    let r = recv(2)["result"]["structuredContent"].clone();
    assert_eq!(r["status"], "done", "{r}");
    assert_eq!(r["synthesis"], "facts-only");
    assert_eq!(r["host"]["kind"], "system", "{r}");
    assert!(r["next"].as_str().unwrap().contains("codeviz_render"));

    // A recorded model response, through the model client's own runtime.
    send(
        json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
        "name": "codeviz_workflow", "arguments": {"path": repo, "flow": "cart",
        "provider": format!("replay:{}", recorded.display())}}}),
    );
    let r = recv(3)["result"]["structuredContent"].clone();
    assert_eq!(r["synthesis"], "replay:ts-fullstack-cart.json", "{r}");
    assert_eq!(r["title"], "Cart and checkout");
    let out = r["output"].as_str().unwrap();
    assert!(
        out.ends_with("workflow-cart.drawio") && Path::new(out).is_file(),
        "{out}"
    );

    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
}
