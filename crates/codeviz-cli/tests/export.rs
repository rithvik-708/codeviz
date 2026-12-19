//! `--format svg,png` and the MCP SVG preview, with a stand-in for the
//! draw.io CLI (`CODEVIZ_DRAWIO`): a script that writes the `-o` file and
//! prints noise, which must never reach the MCP protocol stream.
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
}

/// A fake `drawio`: `drawio -x -f <fmt> -o <out> <in>` writes `<out>` and
/// logs its arguments.
fn fake_drawio(dir: &Path) -> PathBuf {
    let p = dir.join("drawio");
    std::fs::write(
        &p,
        "#!/bin/sh\necho \"drawio says hello\"\necho \"$@\" >> \"$(dirname \"$0\")/calls.log\"\nprintf '<svg xmlns=\"http://www.w3.org/2000/svg\"/>' > \"$5\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn base(cache: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_codeviz"));
    c.env("CODEVIZ_CACHE_DIR", cache)
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .env("OLLAMA_HOST", "http://127.0.0.1:9");
    c
}

#[test]
fn format_exports_with_the_drawio_cli() {
    let tmp = tempfile::tempdir().unwrap();
    let drawio = fake_drawio(tmp.path());
    let out = tmp.path().join("out/system.drawio");
    let o = base(&tmp.path().join("cache"))
        .env("CODEVIZ_DRAWIO", &drawio)
        .args([
            "system",
            "--no-llm",
            "--no-open",
            "--json",
            "--format",
            "drawio,svg,png",
        ])
        .arg(fixture("go-gin"))
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let v: Value = serde_json::from_slice(&o.stdout).unwrap();
    let exports: Vec<&str> = v["exports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e.as_str().unwrap())
        .collect();
    let dir = out.parent().unwrap();
    let svg = dir.join("system.svg");
    let png = dir.join("system.png");
    assert_eq!(exports, vec![svg.to_str().unwrap(), png.to_str().unwrap()]);
    assert!(svg.exists() && png.exists());
    let calls = std::fs::read_to_string(tmp.path().join("calls.log")).unwrap();
    assert_eq!(
        calls,
        format!(
            "-x -f svg -o {} {}\n-x -f png -o {} {}\n",
            svg.display(),
            out.display(),
            png.display(),
            out.display()
        )
    );
}

#[test]
fn mcp_results_link_an_svg_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let drawio = fake_drawio(tmp.path());
    let cache = tmp.path().join("cache");
    let mut child = base(&cache)
        .arg("mcp")
        .env("CODEVIZ_DRAWIO", &drawio)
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
    let mut recv = |id: u64| -> Value {
        loop {
            let line = lines.next().unwrap().unwrap();
            let m: Value = serde_json::from_str(&line)
                .unwrap_or_else(|e| panic!("not JSON-RPC on stdout ({e}): {line}"));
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
    recv(1);
    send(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    // A copy: the tool writes docs/diagrams/ into the repo.
    let repo = tmp.path().join("go-gin");
    std::fs::create_dir_all(&repo).unwrap();
    for e in std::fs::read_dir(fixture("go-gin")).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_file() {
            std::fs::copy(e.path(), repo.join(e.file_name())).unwrap();
        }
    }
    send(
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
        "name": "codeviz_system",
        "arguments": {"path": repo, "provider": "none"}}}),
    );
    let r = recv(2);
    let content = r["result"]["content"].as_array().unwrap();
    let link = content
        .iter()
        .find(|c| c["type"] == "resource_link")
        .unwrap_or_else(|| panic!("no preview link: {r}"));
    assert_eq!(link["mimeType"], "image/svg+xml");
    let uri = link["uri"].as_str().unwrap();
    let preview = cache.join("preview/system.svg");
    assert!(
        uri.starts_with("file:///") && uri.ends_with("/preview/system.svg"),
        "{uri}"
    );
    assert!(preview.exists());
    assert_eq!(
        r["result"]["structuredContent"]["preview"],
        preview.display().to_string()
    );
    drop(stdin);
    child.wait().unwrap();
}
