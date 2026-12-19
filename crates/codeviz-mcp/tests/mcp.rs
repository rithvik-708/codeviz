//! The MCP tools over an in-memory client/server pair. Every call passes
//! `provider: "none"` (or uses host mode), so no model is ever called.

#![allow(clippy::unwrap_used)] // test-only helpers; unwrap is allowed in tests.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use codeviz_mcp::CodevizServer;
use rmcp::ClientHandler;
use rmcp::model::*;
use rmcp::service::{RequestContext, RoleClient, RoleServer, RunningService, serve_directly};
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let p = e.path();
        let name = e.file_name();
        if name == ".codeviz" || name == "docs" {
            continue;
        }
        if p.is_dir() {
            copy_dir(&p, &to.join(&name));
        } else {
            std::fs::copy(&p, to.join(&name)).unwrap();
        }
    }
}

/// A copy of a fixture, so runs can write their output and records.
fn repo(name: &str) -> (tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(name);
    copy_dir(&fixtures().join(name), &root);
    let path = root.display().to_string();
    (dir, path)
}

/// What the test client does when asked.
#[derive(Clone, Copy)]
enum Reply {
    /// Accept, picking this option of every choice field.
    Pick(usize),
    Decline,
}

struct TestClient {
    elicitation: bool,
    version: ProtocolVersion,
    reply: Reply,
    asked: Arc<AtomicUsize>,
}

impl ClientHandler for TestClient {
    fn get_info(&self) -> ClientConfig {
        client_info(self.elicitation, self.version.clone())
    }

    async fn create_elicitation(
        &self,
        request: ElicitRequestParams,
        _: RequestContext<RoleClient>,
    ) -> Result<ElicitResult, ErrorData> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let ElicitRequestParams::FormElicitationParams {
            requested_schema, ..
        } = request
        else {
            return Ok(ElicitResult::new(ElicitationAction::Decline));
        };
        let schema = serde_json::to_value(requested_schema).unwrap();
        let Reply::Pick(i) = self.reply else {
            return Ok(ElicitResult::new(ElicitationAction::Decline));
        };
        let mut content = serde_json::Map::new();
        for (id, p) in schema["properties"].as_object().unwrap() {
            if let Some(options) = p["enum"].as_array() {
                content.insert(id.clone(), options[i].clone());
            }
        }
        Ok(ElicitResult::new(ElicitationAction::Accept).with_content(Value::Object(content)))
    }
}

fn client_info(elicitation: bool, version: ProtocolVersion) -> InitializeRequestParams {
    let caps = if elicitation {
        ClientCapabilities::builder().enable_elicitation().build()
    } else {
        ClientCapabilities::default()
    };
    InitializeRequestParams::new(caps, Implementation::new("test-client", "0.0.0"))
        .with_protocol_version(version)
}

struct Pair {
    client: RunningService<RoleClient, TestClient>,
    asked: Arc<AtomicUsize>,
    server: tokio::task::JoinHandle<()>,
}

impl Drop for Pair {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn pair(server: CodevizServer, elicitation: bool, version: ProtocolVersion, reply: Reply) -> Pair {
    let (server_io, client_io) = tokio::io::duplex(1 << 16);
    let server_peer_info = client_info(elicitation, version.clone());
    let mut client_peer_info =
        InitializeResult::new(ServerCapabilities::builder().enable_tools().build());
    client_peer_info.protocol_version = version.clone();
    let server = tokio::spawn(async move {
        let running =
            serve_directly::<RoleServer, _, _, _, _>(server, server_io, Some(server_peer_info));
        let _ = running.waiting().await;
    });
    let asked = Arc::new(AtomicUsize::new(0));
    let client = serve_directly::<RoleClient, _, _, _, _>(
        TestClient {
            elicitation,
            version,
            reply,
            asked: asked.clone(),
        },
        client_io,
        Some(client_peer_info.into()),
    );
    Pair {
        client,
        asked,
        server,
    }
}

fn plain() -> Pair {
    pair(
        CodevizServer::new(),
        false,
        ProtocolVersion::V_2025_11_25,
        Reply::Decline,
    )
}

async fn call(p: &Pair, tool: &'static str, args: Value) -> CallToolResult {
    p.client
        .call_tool(
            CallToolRequestParams::new(tool).with_arguments(args.as_object().unwrap().clone()),
        )
        .await
        .unwrap()
}

fn structured(r: &CallToolResult) -> &Value {
    assert_ne!(r.is_error, Some(true), "tool error: {:?}", r.content);
    r.structured_content.as_ref().unwrap()
}

fn error_text(r: &CallToolResult) -> String {
    assert_eq!(r.is_error, Some(true));
    r.content[0].as_text().unwrap().text.clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn lists_the_six_tools() {
    let p = plain();
    let tools = p.client.list_all_tools().await.unwrap();
    let mut names: Vec<&str> = tools.iter().map(|t| t.name.as_ref()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "codeviz_answer",
            "codeviz_extract",
            "codeviz_inspect",
            "codeviz_render",
            "codeviz_system",
            "codeviz_workflow"
        ]
    );
    for t in &tools {
        assert!(
            t.description.as_ref().is_some_and(|d| d.len() > 80),
            "{}",
            t.name
        );
        assert!(t.input_schema.contains_key("properties"), "{}", t.name);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn system_facts_only_is_done() {
    let (_d, path) = repo("ts-fullstack");
    let p = plain();
    let r = call(
        &p,
        "codeviz_system",
        json!({"path": path, "provider": "none"}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "done");
    assert_eq!(v["synthesis"], "facts-only");
    assert!(v["nodes"].as_u64().unwrap() > 3);
    assert!(Path::new(v["output"].as_str().unwrap()).is_file());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_provider_the_agent_is_the_model() {
    let (_d, path) = repo("ts-fullstack");
    let p = plain();
    let r = call(&p, "codeviz_system", json!({"path": path})).await;
    let v = structured(&r);
    assert_eq!(v["status"], "done", "{v}");
    assert!(Path::new(v["output"].as_str().unwrap()).is_file());
    // Everything needed to write the diagram, and no talk of API keys
    // beyond saying none is needed.
    let host = &v["host"];
    assert_eq!(host["kind"], "system");
    for k in ["instructions", "context", "draft", "schema"] {
        assert!(!host[k].is_null(), "missing {k}");
    }
    let next = v["next"].as_str().unwrap();
    assert!(next.contains("codeviz_render") && next.contains("no API key"));
    assert!(!v.to_string().contains("ANTHROPIC_API_KEY"));

    // The draft as returned renders.
    let r = call(
        &p,
        "codeviz_render",
        json!({"path": path, "diagram": host["draft"]}),
    )
    .await;
    assert_eq!(structured(&r)["status"], "done");

    // `none` stops at the draft.
    let r = call(
        &p,
        "codeviz_system",
        json!({"path": path, "provider": "none"}),
    )
    .await;
    assert!(structured(&r).get("host").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn host_mode_survives_a_question() {
    let (_d, path) = repo("ts-fullstack");
    let p = plain();
    let r = call(&p, "codeviz_workflow", json!({"path": path})).await;
    let v = structured(&r).clone();
    assert_eq!(v["status"], "needs_input");
    assert!(v.get("host").is_none());
    let r = call(
        &p,
        "codeviz_answer",
        json!({"run_id": v["run_id"], "answers": {"flow": "cart"}}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "done", "{v}");
    assert_eq!(v["host"]["flow"], "cart");
    assert_eq!(v["host"]["kind"], "workflow");
}

#[tokio::test(flavor = "multi_thread")]
async fn errors_are_tool_errors() {
    let p = plain();
    let r = call(
        &p,
        "codeviz_system",
        json!({"path": "/no/such/repo", "provider": "none"}),
    )
    .await;
    assert!(error_text(&r).contains("/no/such/repo"));
}

#[tokio::test(flavor = "multi_thread")]
async fn workflow_needs_input_then_answers_by_index_text_and_name() {
    let (_d, path) = repo("ts-fullstack");
    let p = plain();
    let r = call(
        &p,
        "codeviz_workflow",
        json!({"path": path, "provider": "none"}),
    )
    .await;
    let v = structured(&r).clone();
    assert_eq!(v["status"], "needs_input");
    let run_id = v["run_id"].as_str().unwrap().to_string();
    let q = &v["questions"][0];
    assert_eq!(q["id"], "flow");
    assert!(v["next"].as_str().unwrap().contains("codeviz_answer"));
    let options: Vec<String> = q["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o.as_str().unwrap().to_string())
        .collect();
    let cart = options.iter().position(|o| o.starts_with("cart ")).unwrap();
    let login = options
        .iter()
        .position(|o| o.starts_with("login "))
        .unwrap();

    // By index.
    let r = call(
        &p,
        "codeviz_answer",
        json!({"run_id": run_id, "answers": {"flow": cart}}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "done");
    assert_eq!(v["flow"], "cart");
    assert!(
        v["output"]
            .as_str()
            .unwrap()
            .ends_with("workflow-cart.drawio")
    );

    // By the option's text.
    let r = call(
        &p,
        "codeviz_answer",
        json!({"run_id": run_id, "answers": {"flow": options[login]}}),
    )
    .await;
    assert_eq!(structured(&r)["flow"], "login");

    // By a bare flow name, from a server that did not start the run.
    let fresh = plain();
    let r = call(
        &fresh,
        "codeviz_answer",
        json!({"run_id": run_id, "answers": {"flow": "cart"}}),
    )
    .await;
    assert!(error_text(&r).contains("pass `path`"));
    let r = call(
        &fresh,
        "codeviz_answer",
        json!({"run_id": run_id, "answers": {"flow": "cart"}, "path": path}),
    )
    .await;
    assert_eq!(structured(&r)["flow"], "cart");
}

#[tokio::test(flavor = "multi_thread")]
async fn workflow_with_flow_is_done_at_once() {
    let (_d, path) = repo("ts-fullstack");
    let p = plain();
    let r = call(
        &p,
        "codeviz_workflow",
        json!({"path": path, "flow": "login", "provider": "none"}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "done");
    assert_eq!(v["flow"], "login");
}

#[tokio::test(flavor = "multi_thread")]
async fn input_required_round_trip_on_2026_07_28() {
    let (_d, path) = repo("ts-fullstack");
    let p = pair(
        CodevizServer::new(),
        true,
        ProtocolVersion::V_2026_07_28,
        Reply::Pick(2),
    );
    let r = call(
        &p,
        "codeviz_workflow",
        json!({"path": path, "provider": "none"}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "done");
    assert_eq!(v["flow"], "cart");
    assert_eq!(p.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn in_call_elicitation_on_older_protocols() {
    let (_d, path) = repo("ts-fullstack");
    let p = pair(
        CodevizServer::new(),
        true,
        ProtocolVersion::V_2025_11_25,
        Reply::Pick(1),
    );
    let r = call(
        &p,
        "codeviz_workflow",
        json!({"path": path, "provider": "none"}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "done");
    assert_eq!(v["flow"], "login");
    assert_eq!(p.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn declining_leaves_the_run_for_codeviz_answer() {
    let (_d, path) = repo("ts-fullstack");
    for version in [ProtocolVersion::V_2026_07_28, ProtocolVersion::V_2025_11_25] {
        let p = pair(CodevizServer::new(), true, version, Reply::Decline);
        let r = call(
            &p,
            "codeviz_workflow",
            json!({"path": path, "provider": "none"}),
        )
        .await;
        let v = structured(&r).clone();
        assert_eq!(v["status"], "needs_input");
        assert_eq!(p.asked.load(Ordering::SeqCst), 1);
        let r = call(
            &p,
            "codeviz_answer",
            json!({"run_id": v["run_id"], "answers": {"flow": "cart"}}),
        )
        .await;
        assert_eq!(structured(&r)["flow"], "cart");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn extract_then_render_the_draft() {
    let (_d, path) = repo("ts-fullstack");
    let p = plain();
    let r = call(
        &p,
        "codeviz_extract",
        json!({"path": path, "kind": "system"}),
    )
    .await;
    let v = structured(&r).clone();
    assert!(
        v["context"]
            .as_str()
            .unwrap()
            .contains("# Repository: ts-fullstack")
    );
    assert!(v["instructions"].as_str().unwrap().len() > 200);
    assert!(v["schema"]["properties"]["nodes"].is_object());
    let draft = v["draft"].clone();
    assert!(!draft["nodes"].as_array().unwrap().is_empty());

    // The host renames a node and sends it back; `kind` comes from the diagram.
    let mut diagram = draft.clone();
    diagram["nodes"][0]["label"] = json!("Renamed by host");
    let r = call(
        &p,
        "codeviz_render",
        json!({"path": path, "diagram": diagram}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "done");
    assert_eq!(v["synthesis"], "host");
    let out = v["output"].as_str().unwrap();
    let xml = std::fs::read_to_string(out).unwrap();
    assert!(xml.contains("Renamed by host"));
}

#[tokio::test(flavor = "multi_thread")]
async fn render_returns_validation_errors_and_writes_nothing() {
    let (_d, path) = repo("ts-fullstack");
    let p = plain();
    let r = call(
        &p,
        "codeviz_extract",
        json!({"path": path, "kind": "system"}),
    )
    .await;
    let mut diagram = structured(&r)["draft"].clone();
    let mut bad = diagram["edges"][0].clone();
    bad["id"] = json!("e-bad");
    bad["to"] = json!("nowhere");
    diagram["edges"].as_array_mut().unwrap().push(bad);
    let r = call(
        &p,
        "codeviz_render",
        json!({"path": path, "kind": "system", "diagram": diagram}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "invalid");
    let errors = v["errors"].as_array().unwrap();
    assert!(
        errors
            .iter()
            .any(|e| e.as_str().unwrap().contains("nowhere")),
        "{errors:?}"
    );
    assert!(!Path::new(&path).join("docs").exists());

    let r = call(
        &p,
        "codeviz_render",
        json!({"path": path, "kind": "system", "diagram": {"title": 3}}),
    )
    .await;
    assert_eq!(structured(&r)["status"], "invalid");
    // A `kind` that disagrees with the diagram's own.
    let r = call(
        &p,
        "codeviz_render",
        json!({"path": path, "kind": "workflow", "diagram": diagram}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "invalid");
    assert!(v["errors"][0].as_str().unwrap().contains("pass one kind"));
}

#[tokio::test(flavor = "multi_thread")]
async fn host_mode_workflow_uses_the_flow() {
    let (_d, path) = repo("ts-fullstack");
    let p = plain();
    let r = call(
        &p,
        "codeviz_extract",
        json!({"path": path, "kind": "workflow"}),
    )
    .await;
    let v = structured(&r).clone();
    assert_eq!(v["flows"].as_array().unwrap().len(), 4);
    assert!(v["notes"][0].as_str().unwrap().contains("Pass `flow`"));

    let r = call(
        &p,
        "codeviz_extract",
        json!({"path": path, "kind": "workflow", "flow": "cart"}),
    )
    .await;
    let v = structured(&r).clone();
    assert_eq!(v["flow"], "cart");
    assert!(v["context"].as_str().unwrap().contains("`cart` flow"));
    let r = call(
        &p,
        "codeviz_render",
        json!({"path": path, "kind": "workflow", "flow": "cart", "diagram": v["draft"]}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "done");
    assert!(
        v["output"]
            .as_str()
            .unwrap()
            .ends_with("workflow-cart.drawio")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn inspect_reports_profile_facts_and_flows() {
    let p = plain();
    let (_d, path) = repo("ts-fullstack");
    let r = call(&p, "codeviz_inspect", json!({"path": path})).await;
    let v = structured(&r);
    assert!(!v["profile"]["units"].as_array().unwrap().is_empty());
    assert!(v["facts"]["route"].as_u64().unwrap() > 0);
    assert_eq!(v["flows"].as_array().unwrap().len(), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn system_answers_are_saved_to_codeviz_toml() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("shop");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("requirements.txt"),
        "fastapi==0.110\nuvicorn==0.29\n",
    )
    .unwrap();
    std::fs::write(
        root.join("main.py"),
        "from fastapi import FastAPI\napp = FastAPI()\n",
    )
    .unwrap();
    std::fs::write(root.join(".env.example"), "ACME_API_KEY=\n").unwrap();
    let path = root.display().to_string();
    let p = plain();
    let r = call(
        &p,
        "codeviz_system",
        json!({"path": path, "provider": "none"}),
    )
    .await;
    let v = structured(&r).clone();
    assert_eq!(v["status"], "needs_input", "{v}");
    let run_id = v["run_id"].as_str().unwrap().to_string();
    let q = &v["questions"][0];
    assert_eq!(q["kind"], "single_choice");
    let id = q["id"].as_str().unwrap().to_string();
    let r = call(
        &p,
        "codeviz_answer",
        json!({"run_id": run_id, "answers": {id.clone(): "Internal service"}}),
    )
    .await;
    let v = structured(&r);
    assert_eq!(v["status"], "done", "{v}");
    assert_eq!(v["answered"][0]["source"], "saved");
    assert_eq!(v["answered"][0]["answer"], "Internal service");
    let toml = std::fs::read_to_string(root.join("codeviz.toml")).unwrap();
    assert!(toml.contains(&id), "{toml}");

    // A new call uses the saved answer and asks nothing.
    let r = call(
        &p,
        "codeviz_system",
        json!({"path": path, "provider": "none"}),
    )
    .await;
    assert_eq!(structured(&r)["status"], "done");
}
