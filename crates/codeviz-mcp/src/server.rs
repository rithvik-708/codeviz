//! `codeviz mcp`: the pipeline as MCP tools over stdio.
//!
//! Every question goes through the run's pause and resume: a run that needs
//! answers is recorded under its `run_id` and drawn again once they come.
//! How the answers come depends on the client:
//!
//! - MCP 2026-07-28 with form elicitation: the tool returns an
//!   input-required result and the client calls again with the answers.
//! - An older protocol with form elicitation: the server asks during the
//!   call and draws again in the same call.
//! - Otherwise, or when the user declines: a `needs_input` result, answered
//!   with `codeviz_answer`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use codeviz_core::clarify::{Clarified, Clarifier};
use codeviz_core::error::StageError;
use codeviz_core::host::{self, Rendered};
use codeviz_core::ir::{AnswerValue, DiagramKind, Question, QuestionKind};
use codeviz_core::pipeline::{RunResult, RunStatus};
use rmcp::handler::server::tool::{InputResponses, RequestState};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{
    CallToolResponse, CallToolResult, ContentBlock, ElicitRequest, ElicitRequestParams,
    ElicitationAction, ElicitationSchema, ErrorData, Implementation, InputRequest, InputRequests,
    InputRequiredResult, ProtocolVersion, Resource, ServerCapabilities, ServerConfig,
};
use rmcp::service::RequestContext;
use rmcp::{RoleServer, ServerHandler, ServiceExt, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::{self, AppError, DrawOptions};

/// Shown when no model drew the diagram.
pub const HOST_HINT: &str = "No model API key was found, so this is the facts-only diagram. To draw a richer one yourself, call codeviz_extract with the same path and kind, write the Graph IR it describes, and pass it to codeviz_render.";

/// The key of the one elicitation a paused run asks for.
const FORM: &str = "answers";

/// A clarifier that never answers: questions pause the run.
struct PauseClarifier;

impl Clarifier for PauseClarifier {
    fn ask(&self, _: &[Question]) -> Result<Clarified, StageError> {
        Ok(Clarified::Pause)
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SystemParams {
    /// The repository: an absolute path, or one relative to where the server runs.
    pub path: String,
    /// Draw only this unit or folder (by name or path) and what it talks to.
    #[serde(default)]
    pub focus: Option<String>,
    /// 1 draws deployable units (default).
    #[serde(default)]
    pub depth: Option<u8>,
    /// Who groups and names the facts: `anthropic`, `openai`, `ollama` (optionally `:model`),
    /// `none` for the facts-only diagram, or `host` to write the diagram yourself with
    /// codeviz_extract and codeviz_render. Default: `codeviz.toml`, then an API key in the
    /// environment, else facts-only.
    #[serde(default)]
    pub provider: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct WorkflowParams {
    /// The repository: an absolute path, or one relative to where the server runs.
    pub path: String,
    /// The flow to draw, by name (e.g. `cart`, `orders-id`). Omit it to see the flows found.
    #[serde(default)]
    pub flow: Option<String>,
    /// Keep only flows whose screens or routes match this text.
    #[serde(default)]
    pub focus: Option<String>,
    /// As for codeviz_system.
    #[serde(default)]
    pub provider: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct AnswerParams {
    /// The `run_id` of a `needs_input` result.
    pub run_id: String,
    /// Answers by question id: an option's index or text for a choice, a list of indices
    /// for several choices, text, or true/false. For the flow question a flow name works too.
    /// Unanswered questions take their defaults.
    pub answers: BTreeMap<String, AnswerValue>,
    /// The repository, if this server did not start the run (e.g. after a restart).
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    System,
    Workflow,
}

impl From<Kind> for DiagramKind {
    fn from(k: Kind) -> Self {
        match k {
            Kind::System => DiagramKind::System,
            Kind::Workflow => DiagramKind::Workflow,
        }
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExtractParams {
    /// The repository.
    pub path: String,
    /// `system` (architecture) or `workflow` (one user flow).
    pub kind: Kind,
    /// System: draw only this unit or folder. Workflow: keep only matching flows.
    #[serde(default)]
    pub focus: Option<String>,
    /// Workflow: the flow to draft. Default: the first one found.
    #[serde(default)]
    pub flow: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RenderParams {
    /// The repository, as given to codeviz_extract.
    pub path: String,
    /// `system` or `workflow`. Optional: the diagram's own `kind` is used.
    #[serde(default)]
    pub kind: Option<Kind>,
    /// The Graph IR diagram (JSON matching the schema codeviz_extract returned).
    pub diagram: Value,
    /// As given to codeviz_extract.
    #[serde(default)]
    pub focus: Option<String>,
    /// Workflow: the flow drafted, as codeviz_extract reported it.
    #[serde(default)]
    pub flow: Option<String>,
}

/// The kind to render: the parameter if given, else the diagram's own
/// `kind`. A parameter that disagrees with the diagram is an error.
fn render_kind(given: Option<Kind>, diagram: &Value) -> Result<Kind, String> {
    let own = diagram
        .get("kind")
        .and_then(|k| serde_json::from_value::<Kind>(k.clone()).ok());
    match (given, own) {
        (Some(g), Some(o)) if DiagramKind::from(g) != DiagramKind::from(o) => Err(format!(
            "`kind` is {:?} but the diagram's kind is {:?}: pass one kind",
            DiagramKind::from(g),
            DiagramKind::from(o)
        )),
        (Some(k), _) | (None, Some(k)) => Ok(k),
        (None, None) => {
            Err("the diagram has no `kind` (`system` or `workflow`); set it or pass `kind`".into())
        }
    }
}

fn invalid(errors: Vec<String>) -> CallToolResponse {
    CallToolResult::structured(json!({
        "status": "invalid",
        "errors": errors,
        "next": "Fix these errors and call codeviz_render again. Nothing was written.",
    }))
    .into()
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct InspectParams {
    /// The repository.
    pub path: String,
}

/// The codeviz MCP server.
#[derive(Clone, Default)]
pub struct CodevizServer {
    /// Repo root of each run this server paused, for codeviz_answer.
    runs: Arc<Mutex<BTreeMap<String, PathBuf>>>,
}

/// How the client can be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asking {
    /// Input-required results (MCP 2026-07-28).
    Retry,
    /// Elicitation requests during the call (older protocols).
    InCall,
    /// Neither: return `needs_input`.
    Result,
}

fn asking(ctx: &RequestContext<RoleServer>) -> Asking {
    let form = ctx
        .client_capabilities()
        .and_then(|c| c.elicitation)
        .is_some_and(|e| e.supports_form());
    let modern = ctx
        .protocol_version()
        .is_some_and(|v| v >= ProtocolVersion::V_2026_07_28);
    match (form, modern) {
        (false, _) => Asking::Result,
        (true, true) => Asking::Retry,
        (true, false) => Asking::InCall,
    }
}

fn internal(e: impl std::fmt::Display) -> ErrorData {
    ErrorData::internal_error(e.to_string(), None)
}

/// A failed run as a tool error the agent can read.
fn failed(e: AppError) -> CallToolResponse {
    CallToolResult::error(vec![rmcp::model::ContentBlock::text(e.to_string())]).into()
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, AppError> + Send + 'static,
) -> Result<Result<T, AppError>, ErrorData> {
    tokio::task::spawn_blocking(f).await.map_err(internal)
}

/// Draw with the default stages. The stages are built and dropped on this
/// blocking thread: the model client owns a runtime.
fn draw(opts: DrawOptions, ask: bool) -> Result<RunResult, AppError> {
    let host_provider = opts
        .provider
        .as_deref()
        .is_some_and(|p| p.trim().eq_ignore_ascii_case("host"));
    let mut opts = opts;
    if host_provider {
        opts.provider = None;
        opts.no_llm = true;
    }
    let mut prepared = app::prepare(&opts)?;
    let host_config = prepared
        .cfg
        .config
        .provider
        .as_deref()
        .is_some_and(|p| p.trim().eq_ignore_ascii_case("host"));
    if host_config {
        prepared.stages.synthesizer = None;
        prepared.cfg.no_llm = true;
    }
    if prepared.stages.synthesizer.is_none() && (host_provider || host_config || !opts.no_llm) {
        prepared.note = Some(HOST_HINT.into());
    }
    let clarifier = PauseClarifier;
    let root = prepared.cfg.root.clone();
    let mut r = prepared.run(ask.then_some(&clarifier as &dyn Clarifier), true)?;
    app::preview(&mut r, &root);
    Ok(r)
}

fn result_value(r: &RunResult) -> Result<Value, ErrorData> {
    let mut v = serde_json::to_value(r).map_err(internal)?;
    if r.status == RunStatus::NeedsInput
        && let Some(o) = v.as_object_mut()
    {
        o.insert(
            "next".into(),
            json!(format!(
                "Ask the user these questions, then call codeviz_answer with run_id `{}` and answers by question id. Unanswered questions take their defaults.",
                r.run_id
            )),
        );
    }
    Ok(v)
}

fn done(r: &RunResult) -> Result<CallToolResponse, ErrorData> {
    let mut res = CallToolResult::structured(result_value(r)?);
    // An SVG preview, so agents that view images can check the diagram.
    if let Some(p) = &r.preview {
        let path = std::path::Path::new(p);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut link = Resource::new(file_uri(path), name)
            .with_title(format!("Preview of {}", r.title))
            .with_description("SVG export of the diagram's first page.")
            .with_mime_type("image/svg+xml");
        if let Ok(m) = std::fs::metadata(path) {
            link = link.with_size(m.len());
        }
        res.content.push(ContentBlock::resource_link(link));
    }
    Ok(res.into())
}

/// `file://` URI of an absolute path, percent-encoding what a URI cannot hold.
fn file_uri(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::from("file://");
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The elicitation form for a paused run's questions: one field each.
pub fn form_schema(questions: &[Question]) -> Value {
    let mut props = serde_json::Map::new();
    for q in questions {
        let mut p = serde_json::Map::new();
        p.insert("title".into(), json!(q.text));
        if !q.evidence.is_empty() {
            p.insert("description".into(), json!(q.evidence.join(", ")));
        }
        match (q.kind, &q.default) {
            (QuestionKind::SingleChoice, d) => {
                p.insert("type".into(), json!("string"));
                p.insert("enum".into(), json!(q.options));
                if let AnswerValue::Index(i) = d
                    && let Some(o) = q.options.get(*i as usize)
                {
                    p.insert("default".into(), json!(o));
                }
            }
            (QuestionKind::MultiChoice, d) => {
                p.insert("type".into(), json!("array"));
                p.insert("items".into(), json!({"type": "string", "enum": q.options}));
                if let AnswerValue::Indices(is) = d {
                    let picked: Vec<&String> = is
                        .iter()
                        .filter_map(|i| q.options.get(*i as usize))
                        .collect();
                    p.insert("default".into(), json!(picked));
                }
            }
            (QuestionKind::Text, d) => {
                p.insert("type".into(), json!("string"));
                if let AnswerValue::Text(t) = d {
                    p.insert("default".into(), json!(t));
                }
            }
            (QuestionKind::Confirm, d) => {
                p.insert("type".into(), json!("boolean"));
                if let AnswerValue::Bool(b) = d {
                    p.insert("default".into(), json!(b));
                }
            }
        }
        props.insert(q.id.clone(), Value::Object(p));
    }
    json!({"type": "object", "properties": props})
}

/// The form as the MCP elicitation schema, if it fits one.
pub fn elicitation_schema(questions: &[Question]) -> Option<ElicitationSchema> {
    serde_json::from_value(form_schema(questions)).ok()
}

/// Answers from a submitted form. Choices come back as option text, which
/// the run's resume maps to indices.
pub fn form_answers(questions: &[Question], content: &Value) -> BTreeMap<String, AnswerValue> {
    let mut out = BTreeMap::new();
    for q in questions {
        let a = match content.get(&q.id) {
            Some(Value::String(s)) => AnswerValue::Text(s.clone()),
            Some(Value::Bool(b)) => AnswerValue::Bool(*b),
            Some(Value::Number(n)) => match n.as_u64().and_then(|n| u32::try_from(n).ok()) {
                Some(i) => AnswerValue::Index(i),
                None => continue,
            },
            Some(Value::Array(items)) => AnswerValue::Indices(
                items
                    .iter()
                    .filter_map(|v| v.as_str())
                    .filter_map(|s| q.options.iter().position(|o| o == s))
                    .map(|i| i as u32)
                    .collect(),
            ),
            _ => continue,
        };
        out.insert(q.id.clone(), a);
    }
    out
}

fn form_message(r: &RunResult) -> String {
    match r.questions.len() {
        1 => "codeviz needs one answer to draw this diagram.".into(),
        n => format!("codeviz needs {n} answers to draw this diagram."),
    }
}

/// The state echoed back with an input-required retry.
#[derive(Debug, Serialize, Deserialize)]
struct RetryState {
    run_id: String,
    root: PathBuf,
}

impl CodevizServer {
    pub fn new() -> Self {
        Self::default()
    }

    fn remember(&self, run_id: &str, root: PathBuf) {
        if let Ok(mut runs) = self.runs.lock() {
            runs.insert(run_id.to_string(), root);
        }
    }

    fn root_of(&self, run_id: &str) -> Option<PathBuf> {
        self.runs.lock().ok()?.get(run_id).cloned()
    }

    /// Run a system or workflow diagram, asking the client when it can.
    async fn draw_tool(
        &self,
        opts: DrawOptions,
        ctx: &RequestContext<RoleServer>,
        state: Option<String>,
        responses: Option<rmcp::model::InputResponses>,
    ) -> Result<CallToolResponse, ErrorData> {
        // A retry with the user's answers (MCP 2026-07-28).
        if let Some(state) = state {
            let st: RetryState = serde_json::from_str(&state)
                .map_err(|e| ErrorData::invalid_params(format!("bad request state: {e}"), None))?;
            let response = responses.as_ref().and_then(|r| r.get(FORM));
            let accepted = response.is_some_and(|r| r["action"] == "accept");
            if !accepted {
                // Declined: leave the run paused for codeviz_answer.
                return self.paused_result(&st.root, &st.run_id).await;
            }
            let content = response
                .map(|r| r["content"].clone())
                .unwrap_or(Value::Null);
            return self.resume(&st.root, &st.run_id, Some(content), None).await;
        }

        let mode = asking(ctx);
        let root = match app::repo_root(&opts.path) {
            Ok(r) => r,
            Err(e) => return Ok(failed(e)),
        };
        let mut opts = opts;
        opts.non_interactive = false;
        let r = match blocking(move || draw(opts, true)).await? {
            Ok(r) => r,
            Err(e) => return Ok(failed(e)),
        };
        if r.status != RunStatus::NeedsInput {
            return done(&r);
        }
        self.remember(&r.run_id, root.clone());
        match mode {
            Asking::Result => done(&r),
            Asking::Retry => {
                // A form the elicitation schema cannot hold: answer with codeviz_answer.
                let Some(schema) = elicitation_schema(&r.questions) else {
                    return done(&r);
                };
                let mut requests = InputRequests::new();
                requests.insert(
                    FORM.to_string(),
                    InputRequest::Elicitation(ElicitRequest::new(
                        ElicitRequestParams::FormElicitationParams {
                            meta: None,
                            message: form_message(&r),
                            requested_schema: schema,
                        },
                    )),
                );
                let state = serde_json::to_string(&RetryState {
                    run_id: r.run_id.clone(),
                    root,
                })
                .map_err(internal)?;
                Ok(InputRequiredResult::new(Some(requests), Some(state)).into())
            }
            Asking::InCall => {
                let Some(schema) = elicitation_schema(&r.questions) else {
                    return done(&r);
                };
                let asked = ctx
                    .peer
                    .create_elicitation(ElicitRequestParams::FormElicitationParams {
                        meta: None,
                        message: form_message(&r),
                        requested_schema: schema,
                    })
                    .await;
                match asked {
                    Ok(res) if res.action == ElicitationAction::Accept => {
                        self.resume(&root, &r.run_id, res.content, None).await
                    }
                    // Declined, cancelled or failed: answer later.
                    _ => done(&r),
                }
            }
        }
    }

    /// The `needs_input` result of a paused run, from its record.
    async fn paused_result(
        &self,
        root: &std::path::Path,
        run_id: &str,
    ) -> Result<CallToolResponse, ErrorData> {
        let (root, id) = (root.to_path_buf(), run_id.to_string());
        let rec = match blocking(move || app::load_record(&root, &id)).await? {
            Ok(rec) => rec,
            Err(e) => return Ok(failed(e)),
        };
        let v = json!({
            "status": "needs_input",
            "run_id": rec.run_id,
            "questions": rec.questions,
            "next": format!(
                "Ask the user these questions, then call codeviz_answer with run_id `{}` and answers by question id. Unanswered questions take their defaults.",
                rec.run_id
            ),
        });
        Ok(CallToolResult::structured(v).into())
    }

    /// Apply answers to a paused run and draw it again. `content` is a
    /// submitted form; `given` answers from codeviz_answer.
    async fn resume(
        &self,
        root: &std::path::Path,
        run_id: &str,
        content: Option<Value>,
        given: Option<BTreeMap<String, AnswerValue>>,
    ) -> Result<CallToolResponse, ErrorData> {
        let (root, id) = (root.to_path_buf(), run_id.to_string());
        let out = blocking(move || {
            let rec = app::load_record(&root, &id)?;
            let given = match (given, content) {
                (Some(g), _) => g,
                (None, Some(c)) => form_answers(&rec.questions, &c),
                (None, None) => BTreeMap::new(),
            };
            let answered = app::answer(&rec, &given)?;
            let mut r = draw(answered.opts, false)?;
            if !answered.ignored.is_empty() {
                r.warnings.push(format!(
                    "ignored answers that fit no question: {}",
                    answered.ignored.join(", ")
                ));
            }
            Ok(r)
        })
        .await?;
        match out {
            Ok(r) => done(&r),
            Err(e) => Ok(failed(e)),
        }
    }
}

fn opts_for(path: &str, kind: DiagramKind, provider: Option<String>) -> DrawOptions {
    let mut o = DrawOptions::new(path, kind);
    if provider
        .as_deref()
        .is_some_and(|p| p.trim().eq_ignore_ascii_case("none"))
    {
        o.no_llm = true;
    } else {
        o.provider = provider;
    }
    o
}

#[tool_router]
impl CodevizServer {
    #[tool(
        name = "codeviz_system",
        description = "Draw the architecture of a local repository as an editable draw.io file: deployable units, datastores, queues and external services, with every edge backed by file:line evidence. Static analysis only; no code from the repo is run. Returns status `done` with the file path, node and edge counts and the assumptions made, or `needs_input` with questions and a run_id (answer with codeviz_answer). Without a model API key it draws the facts-only diagram; then codeviz_extract and codeviz_render let you write a richer one yourself."
    )]
    async fn codeviz_system(
        &self,
        Parameters(p): Parameters<SystemParams>,
        ctx: RequestContext<RoleServer>,
        RequestState(state): RequestState,
        InputResponses(responses): InputResponses,
    ) -> Result<CallToolResponse, ErrorData> {
        let mut opts = opts_for(&p.path, DiagramKind::System, p.provider);
        opts.focus = p.focus;
        opts.depth = p.depth.unwrap_or(1);
        self.draw_tool(opts, &ctx, state, responses).await
    }

    #[tool(
        name = "codeviz_workflow",
        description = "Draw one user flow of a local repository as an editable draw.io swimlane diagram: screens, user actions, API routes, and the stores and services they reach, with file:line evidence. Without `flow`, when several flows are found, returns `needs_input` with the candidate flows (or asks the user directly when the client supports it). Same results and provider rules as codeviz_system."
    )]
    async fn codeviz_workflow(
        &self,
        Parameters(p): Parameters<WorkflowParams>,
        ctx: RequestContext<RoleServer>,
        RequestState(state): RequestState,
        InputResponses(responses): InputResponses,
    ) -> Result<CallToolResponse, ErrorData> {
        let mut opts = opts_for(&p.path, DiagramKind::Workflow, p.provider);
        opts.focus = p.focus;
        opts.flow = p.flow;
        self.draw_tool(opts, &ctx, state, responses).await
    }

    #[tool(
        name = "codeviz_answer",
        description = "Answer the questions of a `needs_input` result and draw the diagram. Pass the run_id and answers by question id; questions left out take their defaults. Answers about the stack are saved to codeviz.toml so later runs do not ask again; a flow choice is not saved."
    )]
    async fn codeviz_answer(
        &self,
        Parameters(p): Parameters<AnswerParams>,
    ) -> Result<CallToolResponse, ErrorData> {
        let root = match &p.path {
            Some(path) => match app::repo_root(std::path::Path::new(path)) {
                Ok(r) => r,
                Err(e) => return Ok(failed(e)),
            },
            None => match self.root_of(&p.run_id) {
                Some(r) => r,
                None => {
                    return Ok(failed(AppError::Config(format!(
                        "unknown run_id `{}`: pass `path`, the repository the run was for",
                        p.run_id
                    ))));
                }
            },
        };
        self.resume(&root, &p.run_id, None, Some(p.answers)).await
    }

    #[tool(
        name = "codeviz_extract",
        description = "Host mode, step 1: get what you need to write the diagram yourself. Returns the repository's facts in compressed form (units, routes, calls, stores, each with an id and file:line), the instructions a model would get, the deterministic draft diagram whose ids you should reuse, and the JSON Schema of the Graph IR. Write a diagram that matches the schema, then pass it to codeviz_render. Never invent edges: every edge needs evidence from the facts, or it is drawn dashed as inferred."
    )]
    async fn codeviz_extract(
        &self,
        Parameters(p): Parameters<ExtractParams>,
    ) -> Result<CallToolResponse, ErrorData> {
        let out = blocking(move || {
            let mut opts = DrawOptions::new(&p.path, p.kind.into());
            opts.no_llm = true;
            opts.focus = p.focus;
            opts.flow = p.flow;
            let prepared = app::prepare(&opts)?;
            let stages = prepared.stages.stages(None);
            let h = host::draft(&prepared.cfg, &stages)?;
            let context = codeviz_llm::context::build(&h.context(&prepared.cfg));
            let (_, instructions) = codeviz_llm::prompts::for_kind(prepared.cfg.kind);
            Ok(json!({
                "kind": prepared.cfg.kind.as_str(),
                "flow": h.flow,
                "flows": h.flows,
                "notes": h.notes,
                "instructions": instructions,
                "context": context,
                "draft": h.draft,
                "schema": codeviz_llm::schema::diagram_schema(),
                "next": "Write a diagram matching `schema`, reusing the draft's ids, and call codeviz_render with the same path, kind, focus and flow.",
            }))
        })
        .await?;
        match out {
            Ok(v) => Ok(CallToolResult::structured(v).into()),
            Err(e) => Ok(failed(e)),
        }
    }

    #[tool(
        name = "codeviz_render",
        description = "Host mode, step 2: check a Graph IR diagram you wrote against the repository's facts, then lay it out and write the draw.io file. Returns status `done` with the file path, or status `invalid` with the validation errors (nothing is written): fix them and call again. Layout is automatic; never send coordinates."
    )]
    async fn codeviz_render(
        &self,
        Parameters(p): Parameters<RenderParams>,
    ) -> Result<CallToolResponse, ErrorData> {
        let kind = match render_kind(p.kind, &p.diagram) {
            Ok(k) => k,
            Err(e) => return Ok(invalid(vec![e])),
        };
        let out = blocking(move || {
            let mut opts = DrawOptions::new(&p.path, kind.into());
            opts.no_llm = true;
            opts.focus = p.focus;
            opts.flow = p.flow;
            let prepared = app::prepare(&opts)?;
            let stages = prepared.stages.stages(None);
            let mut out = host::render(&prepared.cfg, &stages, &p.diagram)?;
            if let Rendered::Done(r) = &mut out {
                app::preview(r, &prepared.cfg.root);
            }
            Ok(out)
        })
        .await?;
        match out {
            Ok(Rendered::Done(r)) => done(&r),
            Ok(Rendered::Invalid(errors)) => Ok(invalid(errors)),
            Err(e) => Ok(failed(e)),
        }
    }

    #[tool(
        name = "codeviz_inspect",
        description = "Show what codeviz detects in a local repository without drawing: the stack profile (units, languages, frameworks, datastores, queues, external services, with evidence), fact counts by kind, and the user flows codeviz_workflow can draw."
    )]
    async fn codeviz_inspect(
        &self,
        Parameters(p): Parameters<InspectParams>,
    ) -> Result<CallToolResponse, ErrorData> {
        let out = blocking(move || {
            let (analysis, _) = app::analyze(std::path::Path::new(&p.path), true)?;
            let counts = analysis.facts.counts();
            let app = codeviz_core::workflow::App::new(
                &analysis.profile,
                &analysis.facts,
                &analysis.targets,
            );
            let flows: Vec<_> = app
                .candidates(None)
                .into_iter()
                .map(|f| f.summary)
                .collect();
            Ok(json!({
                "profile": analysis.profile,
                "facts": counts,
                "flows": flows,
            }))
        })
        .await?;
        match out {
            Ok(v) => Ok(CallToolResult::structured(v).into()),
            Err(e) => Ok(failed(e)),
        }
    }
}

#[tool_handler]
impl ServerHandler for CodevizServer {
    fn get_info(&self) -> ServerConfig {
        let mut info = ServerConfig::new(ServerCapabilities::builder().enable_tools().build());
        info.protocol_version = ProtocolVersion::V_2026_07_28;
        info.server_info = Implementation::new("codeviz", env!("CARGO_PKG_VERSION"));
        info.instructions = Some(
            "codeviz turns a local codebase into editable draw.io diagrams. Use codeviz_system for the architecture and codeviz_workflow for one user flow. Without a model API key they draw the facts-only diagram; to draw a richer one yourself, use codeviz_extract then codeviz_render.".into(),
        );
        info
    }
}

/// Serve over stdin and stdout until the client disconnects.
pub async fn serve_stdio() -> Result<(), std::io::Error> {
    let service = CodevizServer::new()
        .serve(rmcp::transport::stdio())
        .await
        .map_err(std::io::Error::other)?;
    service.waiting().await.map_err(std::io::Error::other)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(id: &str, kind: QuestionKind, options: &[&str], default: AnswerValue) -> Question {
        Question {
            id: id.into(),
            text: format!("{id}?"),
            kind,
            options: options.iter().map(|o| o.to_string()).collect(),
            default,
            evidence: vec!["a.py:1".into()],
        }
    }

    #[test]
    fn every_question_kind_makes_a_form_and_comes_back() {
        let qs = vec![
            q(
                "flow",
                QuestionKind::SingleChoice,
                &["login", "cart"],
                AnswerValue::Index(1),
            ),
            q(
                "stores",
                QuestionKind::MultiChoice,
                &["pg", "redis", "s3"],
                AnswerValue::Indices(vec![0, 2]),
            ),
            q(
                "name",
                QuestionKind::Text,
                &[],
                AnswerValue::Text("shop".into()),
            ),
            q("ok", QuestionKind::Confirm, &[], AnswerValue::Bool(true)),
        ];
        let v = form_schema(&qs);
        assert_eq!(v["properties"]["flow"]["enum"], json!(["login", "cart"]));
        assert_eq!(v["properties"]["flow"]["default"], json!("cart"));
        assert_eq!(v["properties"]["stores"]["type"], json!("array"));
        assert_eq!(v["properties"]["stores"]["default"], json!(["pg", "s3"]));
        assert_eq!(v["properties"]["name"]["default"], json!("shop"));
        assert_eq!(v["properties"]["ok"]["type"], json!("boolean"));
        assert_eq!(v["properties"]["ok"]["description"], json!("a.py:1"));
        // The client's schema type holds every kind.
        assert!(elicitation_schema(&qs).is_some());

        let content = json!({
            "flow": "login",
            "stores": ["redis", "nope", "s3"],
            "name": "Shop",
            "ok": false,
            "extra": 1,
        });
        let a = form_answers(&qs, &content);
        assert_eq!(a["flow"], AnswerValue::Text("login".into()));
        assert_eq!(a["stores"], AnswerValue::Indices(vec![1, 2]));
        assert_eq!(a["name"], AnswerValue::Text("Shop".into()));
        assert_eq!(a["ok"], AnswerValue::Bool(false));
        assert_eq!(a.len(), 4);
        // Unanswered questions are left to their defaults.
        assert!(form_answers(&qs, &json!({})).is_empty());
    }
}
