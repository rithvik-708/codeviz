# Codeviz: code-to-draw.io diagram tool (Rust spec)

Dec 19, 2026 · @Rithvik

## Overview

Codeviz is a single Rust binary that reads a codebase and writes an editable draw.io diagram. It has two commands: `codeviz system` for the architecture and `codeviz workflow` for user flows. It works as a CLI, a Rust library, and an MCP server, so Claude Code, Codex and other agent harnesses can call it directly. v2 adds GitHub: paste a repo link and the same pipeline runs locally or on a hosted worker.

The core rule: **static analysis finds the facts, the LLM groups and names them, and deterministic code draws them.** The model never writes XML or coordinates.

**Goals**

- One command per diagram type, with sensible defaults and no config file needed.
- The tech stack is inferred from the repo (manifests, imports, infra files). When something can’t be inferred, the user is asked instead of the tool guessing.
- Every edge in a diagram links to evidence (`file:line`). Edges with no evidence are drawn dashed and marked “inferred”.
- Output is a real `.drawio` file. It opens in the draw.io desktop app or diagrams.net, and the user can edit it by hand.
- Re-runs are stable. Unchanged parts keep their ids and positions, and manual edits survive.
- Provider-agnostic: Anthropic, OpenAI, Ollama, or a host-agent mode that uses no API key.
- v1 understands Python, TypeScript/JavaScript, Rust, Go, Java/Kotlin and infra files.

**Non-goals for v1**

- Exact call graphs or data-flow analysis. The tool works at the level of components and screens, not functions.
- Live tracing or runtime instrumentation.
- Other output formats such as Mermaid, PlantUML or Excalidraw. The Graph IR makes these easy to add later.

## Architecture

A Cargo workspace with one crate per pipeline stage, so the CLI, MCP server and cloud worker all share the same library. Each stage reads the output of the stage before it and writes a typed, serializable result. Results are cached in `.codeviz/` and keyed by content hash.

| Crate | Responsibility | Key dependencies |
| --- | --- | --- |
| `codeviz-core` | Pipeline orchestration, Graph IR types, config, cache | `serde`, `schemars`, `blake3` |
| `codeviz-scan` | File walk honoring `.gitignore`, language detection, size limits, hashing | `ignore`, `globset` |
| `codeviz-infer` | Stack detection from manifests and infra files, producing a `StackProfile` | `toml`, `serde_yaml`, `serde_json`, `quick-xml` |
| `codeviz-extract` | tree-sitter extractors per language and framework, producing `Facts` | `tree-sitter` + language grammars |
| `codeviz-llm` | `LlmProvider` trait, prompts, JSON-schema output, response cache | `reqwest`, `tokio` |
| `codeviz-layout` | Layered (Sugiyama) layout with groups, plus stable-position merge | pure Rust; optional Graphviz `dot` |
| `codeviz-drawio` | mxGraph XML writer, style presets, merging with an existing `.drawio` | `quick-xml` |
| `codeviz-mcp` | MCP server over stdio and streamable HTTP | `rmcp` (official Rust MCP SDK) |
| `codeviz-cli` | `codeviz` binary: commands, prompts, opening draw.io | `clap`, `dialoguer`, `indicatif` |
| `codeviz-cloud` (v2) | GitHub App, API, job queue, sandboxed workers | `axum`, `octocrab`, `sqlx` |

Pipeline: **scan → infer → extract → clarify → synthesize → validate → layout → render → open**. The clarify step can pause the run and resume it later from the cache. That pause is what lets the same pipeline ask questions in a terminal, through MCP, or from a web UI.

```text
Only one stage calls the model; every other stage is deterministic Rust

  [CLI]   [MCP server]   [Cloud worker (v2)]        [User or agent]
     \          |            /                            ^ |
      +---------+-----------+                   questions | v
      v
  [Scan] --> [Infer stack] --> [Extract facts] --> [Clarify]
                                                       |
      +------------------------------------------------+
      v
  [Synthesize (LLM)] --> [Validate] --> [Layout] --> [Render .drawio]
      ^                      |
      +--- repair once ------+

  Cache in .codeviz/ keyed by blake3 hash: an answer resumes at Synthesize
```

Clarify can pause a run until the user or the host agent answers. Validate gives the model one repair attempt, then falls back to the facts-only diagram.

## Commands

There are two main commands. Each takes a local path or, from v2 on, a GitHub URL. Each writes `docs/diagrams/<name>.drawio` and opens it.

```bash
codeviz system   [PATH|GITHUB_URL] [flags]   # components, data stores, external services, queues
codeviz workflow [PATH|GITHUB_URL] [flags]   # user journeys: screens/routes, actions, API calls, state changes
```

Supporting commands:

```bash
codeviz inspect  [PATH]          # print inferred StackProfile + Facts summary; no LLM call
codeviz answer   <RUN_ID>        # answer pending clarifying questions, then resume
codeviz mcp      [--http :7331]  # run as MCP server (stdio by default)
codeviz init                     # write codeviz.toml with detected defaults
codeviz cache clear
```

| Flag | Applies to | Purpose |
| --- | --- | --- |
| `--focus <glob or name>` | both | Limit to a subsystem, e.g. `--focus services/billing` or `--focus checkout` |
| `--flow <name>` | workflow | Draw one named journey (e.g. `signup`); without it, the tool lists the candidate flows and asks which to draw |
| `--depth <1-3>` | system | 1 = deployable units, 2 = + modules, 3 = + key classes |
| `--out <file>` | both | Output path (default `docs/diagrams/system.drawio` or `workflow-<flow>.drawio`) |
| `--format drawio,svg,png` | both | Also export images through the draw.io desktop CLI when it is installed |
| `--provider`, `--model` | both | e.g. `anthropic:claude-sonnet-5-5`, `openai:…`, `ollama:qwen3`, `host` |
| `--no-llm` | both | Facts-only diagram: deterministic grouping, no model call |
| `--non-interactive` | both | Never prompt; use defaults and record each assumption on the diagram’s legend page |
| `--answers <file>` | both | Pre-supplied answers to clarifying questions (YAML) |
| `--open / --no-open` | both | Open in draw.io after writing (default: open when stdout is a TTY) |
| `--json` | both | Machine-readable result for scripts and CI |

**Opening the result.** The tool looks for the draw.io desktop binary in this order: `drawio` on PATH, then `/Applications/draw.io.app` on macOS, then `%LOCALAPPDATA%\Programs\draw.io` on Windows. If it isn’t found, it falls back to the OS default handler (`open`, `xdg-open` or `start`). If no handler exists, it prints the path and a diagrams.net hint.

**Config** lives in `codeviz.toml` at the repo root (optional): provider, ignore globs, output dir, saved answers, and node-name overrides (e.g. `"svc-a" = "Payments API"`). Saved answers mean the next run asks nothing.

## Analysis pipeline

The pipeline turns a repo into two typed artifacts without any model call: a `StackProfile` (what technologies are used) and `Facts` (what talks to what, with evidence). Everything the LLM sees comes from these two artifacts, not from raw files.

### 1. Scan

- Walk with the `ignore` crate (respects `.gitignore`, `.ignore` and `.codevizignore`). Skip vendored, generated and lock files, and binaries over 1 MB.
- Detect the language from the extension, with a shebang fallback. Hash each file with `blake3`. That hash is the cache key for every later stage.
- Detect monorepo roots: workspaces in Cargo, npm/pnpm, Go, Gradle and Maven, plus `services/*` and `apps/*` conventions. Each root becomes a candidate *unit*.

### 2. Infer the stack

Detectors are small pure functions `fn detect(&RepoIndex) -> Vec<Signal>`. Each `Signal` has a kind, a value, a confidence and evidence. They are merged into a `StackProfile`, and a signal below 0.6 confidence becomes a clarifying question.

| Source | What it yields |
| --- | --- |
| `package.json`, `pnpm-workspace.yaml` | Node frameworks (Express, Nest, Next.js, React, Vue), ORMs (Prisma, TypeORM, Drizzle), queue clients |
| `pyproject.toml`, `requirements*.txt` | FastAPI, Django, Flask, Celery, SQLAlchemy, Pydantic, LLM SDKs |
| `Cargo.toml` | Axum, Actix, Tonic, SQLx, Diesel, rdkafka, async-nats |
| `go.mod` | Gin, Echo, Chi, gRPC, GORM, sarama |
| `pom.xml`, `build.gradle(.kts)` | Spring Boot (web, data, kafka), Ktor, Hibernate |
| `docker-compose*.yml`, `Dockerfile` | Deployable units, images (postgres, redis, kafka, nginx), ports, `depends_on` edges |
| k8s manifests, Helm charts | Deployments, Services, Ingress hosts, ConfigMap env vars |
| Terraform (`*.tf`) | Managed resources (RDS, S3, SQS, Pub/Sub, Lambda), mapped to node kinds |
| `.env.example`, config files | Connection strings and hostnames (`DATABASE_URL`, `REDIS_URL`, `*_API_KEY`), which reveal external services |
| CI workflows | Build targets and deploy destinations (a secondary signal) |

### 3. Extract facts

One tree-sitter extractor per language. Framework-specific patterns are written as `.scm` query files, so adding a framework means adding a query file, not new Rust code.

| Fact | Examples it captures |
| --- | --- |
| `Route` (method, path, handler) | `@app.get`, `router.post`, Axum `.route()`, Gin `r.GET`, Spring `@GetMapping` |
| `Screen` (route, component) | Next.js `app/` and `pages/`, React Router, Vue Router |
| `UiAction` (screen → call) | `onSubmit`/`onClick` handlers that call `fetch`, `axios` or a generated client |
| `OutboundCall` (target, protocol) | HTTP clients, gRPC stubs, SDK clients (Stripe, S3, OpenAI) |
| `DataAccess` (store, op, entity) | ORM models and queries, raw SQL, Redis commands |
| `Message` (topic, produce/consume) | Kafka, NATS, SQS, Celery tasks, BullMQ |
| `Auth` | Middleware/guards on routes, OAuth providers |
| `StateTransition` | Enum status fields with assignments (e.g. `order.status = SHIPPED`), XState machines |

Every fact carries a `Span { file, line_start, line_end }`. Cross-file resolution stays shallow but useful: match a frontend `fetch('/api/orders')` to a backend `Route` by method and normalized path, match a produced topic to its consumers by name, and match env-var hosts to compose service names.

### 4. Compress for the model

Facts are summarized per unit into a context of about 15–30k tokens: the unit list, the route table, outbound calls, data stores, topics, and short code excerpts (at most 40 lines each) around ambiguous facts. For repos with more than \~2,000 source files, a cheap model first writes a one-paragraph summary of each unit (map), and those summaries are cached by content hash. `--focus` narrows the context before this step.

## Clarifying questions

The tool asks only what it cannot infer: at most 5 questions per run, all asked in one batch, and each with a default. Answers are saved to `codeviz.toml`, so the same question is never asked twice.

**Where questions come from**

- Stack signals below 0.6 confidence (e.g. “`pg` and `mysql2` are both present. Which one is the primary store?”).
- Unresolved hosts: an outbound call to `https://api.acme.internal` with no matching unit (“Is this an internal service or a third party? What should it be called?”).
- Scope: several candidate user flows were found, or the repo is a monorepo with more than 8 units (“Which flows should I draw?”).
- Model-raised questions: the synthesis output schema has an optional `questions[]` field. The model may only use it to flag an ambiguity that changes the diagram, never for style choices.

**Question schema** (shared by the CLI, MCP and the web UI)

```json
{
  "id": "primary-db",
  "text": "Two databases detected. Which is the primary store?",
  "kind": "single_choice",
  "options": ["postgres (docker-compose: db)", "mysql (orders-service)", "Both, separate domains"],
  "default": 0,
  "evidence": ["docker-compose.yml:14", "orders/db.ts:3"]
}
```

Kinds: `single_choice`, `multi_choice`, `text`, `confirm`.

**How a question reaches the user**

| Context | Mechanism |
| --- | --- |
| Terminal (TTY) | `dialoguer` select/multiselect/input prompts, with evidence shown under each |
| MCP client that supports elicitation | The server checks client capabilities at `initialize`. If elicitation is supported, it sends `elicitation/create` with a flat JSON-schema form built from the questions, then continues in the same tool call |
| MCP client without elicitation (or the user declines) | The tool returns `status: "needs_input"` with `run_id` and the questions. The host agent (Claude Code, Codex) asks the user in chat, then calls `codeviz_answer(run_id, answers)`, which resumes from the cache |
| `--non-interactive`, CI | Defaults are used. Each assumption is written to the diagram’s legend and listed in the `--json` output |
| Cloud (v2) | Questions appear in the web UI. The job sits in `awaiting_input` until they are answered |

Resuming is cheap because scan, infer and extract results are cached by hash. An answer only re-runs synthesis and later stages.

## LLM layer and Graph IR

The model has one job: turn `StackProfile + Facts` into a Graph IR. It does this by grouping facts into components or steps, naming them, and choosing which edges matter. Output is constrained by a JSON schema generated from Rust types with `schemars`. That schema is sent as a tool definition (Anthropic, OpenAI) or as a `format` schema (Ollama).

### Provider trait

```rust
#[async_trait]
pub trait LlmProvider: Send + Sync {
    fn name(&self) -> &str;
    async fn complete_structured(
        &self,
        req: StructuredRequest,          // system, messages, json_schema, max_tokens
    ) -> Result<serde_json::Value, LlmError>;
}
// impls: AnthropicProvider, OpenAiProvider (also any OpenAI-compatible URL), OllamaProvider, HostProvider
```

- Provider and model are chosen by `--provider`, then `codeviz.toml`, then env vars (`ANTHROPIC_API_KEY`, then `OPENAI_API_KEY`, then a reachable Ollama), and finally `--no-llm` with a warning.
- Two model tiers: `summarize_model` (cheap, used for the map step on large repos) and `synth_model` (strong, used for the final graph).
- Responses are cached under `hash(prompt_version, model, context)`. A re-run with no code changes costs nothing.
- **Host mode** (`--provider host`): no API key needed. Through MCP, `codeviz_extract` returns the compressed facts plus the schema, the host agent (Claude Code or Codex) writes the graph itself, and `codeviz_render` validates it and draws it. The user’s existing subscription does the reasoning.

### Graph IR

```rust
pub struct Diagram {
    pub kind: DiagramKind,            // System | Workflow
    pub title: String,
    pub groups: Vec<Group>,           // containers: deployable unit, bounded context, lane/actor
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub notes: Vec<String>,           // assumptions, shown on the legend
    pub questions: Vec<Question>,     // optional; triggers the clarify step
}
pub struct Node {
    pub id: String,                   // stable slug, e.g. "svc-orders", "db-postgres"
    pub label: String,
    pub kind: NodeKind,               // Service, Frontend, Database, Cache, Queue, ExternalApi,
                                      // Actor, Screen, Action, Decision, Start, End, Job
    pub tech: Option<String>,         // "FastAPI", "Postgres 16"
    pub group: Option<String>,
    pub description: Option<String>,  // tooltip
    pub evidence: Vec<FactId>,
}
pub struct Edge {
    pub id: String, pub from: String, pub to: String,
    pub label: Option<String>,        // "REST POST /orders", "publishes order.created"
    pub kind: EdgeKind,               // Sync, Async, Data, Navigation, Branch{condition}
    pub evidence: Vec<FactId>,        // empty => drawn dashed, marked inferred
}
```

### Validation (deterministic, after every model call)

- Every `from`, `to` and `group` must refer to an id that exists, and every `FactId` must exist in `Facts`.
- In system diagrams, each data store and external API found in the facts must appear somewhere, or be listed in `notes` as deliberately omitted.
- Workflow diagrams need one `Start`, at least one `End`, and no unreachable nodes.
- Limits: no more than 40 nodes at depth 1, otherwise the tool suggests `--focus`. Labels are capped at 40 characters.
- If validation fails, the errors go back to the model in one repair turn. If it still fails, the tool falls back to the `--no-llm` deterministic grouping and reports what failed.

### Prompts

Prompts are versioned files in `codeviz-llm/prompts/`: `system_v1.md`, `workflow_v1.md` and `repair_v1.md`. Each states the node kinds, how to group things (by deployable unit first, then by domain), the rule that each edge needs a cited fact or an `inferred` mark, and two short few-shot examples. The prompt version is part of the cache key.

## Layout and draw.io rendering

Layout is deterministic Rust code. It runs on the validated Graph IR, and its result is written out as uncompressed mxGraph XML. draw.io routes the edges itself (orthogonal style), so the tool only places boxes and containers.

### Layout

- **System:** left to right in tiers. Clients and actors come first, then edge and gateway, then services, then async (queues and jobs), then data stores, then external APIs. Groups (deployable units and domains) are containers. Each container is laid out internally with a layered Sugiyama pass, then the containers are placed by tier.
- **Workflow:** top to bottom, with one swimlane per actor (User, Frontend, Backend, External). A step’s lane is set by its node kind, and branches become `Decision` diamonds with labeled edges.
- The algorithm sits behind a `Layouter` trait. The default is pure Rust: crossing reduction by barycenter, then coordinate assignment on an 8 px grid. If Graphviz is on PATH, `--layout dot` uses `dot -Tjson` instead.
- **Stable re-runs:** if the output file already exists, it is parsed first. A cell whose `codeviz_id` still exists keeps its geometry when the user has moved it (detected by comparing its current position to the stored `codeviz_auto_pos`). New nodes are placed next to their nearest existing neighbor. Removed nodes go to a “Removed since last run” layer, hidden by default, instead of being deleted.

### draw.io output

```xml
<mxfile host="codeviz" version="1">
  <diagram id="system" name="System">
    <mxGraphModel grid="1" gridSize="8" page="0">
      <root>
        <mxCell id="0"/><mxCell id="1" parent="0"/>
        <object id="grp-backend" label="Backend (docker-compose)" codeviz_id="grp-backend">
          <mxCell style="swimlane;startSize=24;rounded=1;" vertex="1" parent="1">
            <mxGeometry x="240" y="40" width="360" height="280" as="geometry"/></mxCell>
        </object>
        <object id="svc-orders" label="Orders API" tooltip="FastAPI · orders/main.py:12"
                codeviz_id="svc-orders" codeviz_auto_pos="24,48" evidence="orders/main.py:12">
          <mxCell style="rounded=1;whiteSpace=wrap;" vertex="1" parent="grp-backend">
            <mxGeometry x="24" y="48" width="160" height="56" as="geometry"/></mxCell>
        </object>
        <object id="e-orders-db" label="SQL" codeviz_id="e-orders-db" evidence="orders/db.py:8">
          <mxCell style="edgeStyle=orthogonalEdgeStyle;rounded=1;" edge="1"
                  source="svc-orders" target="db-postgres" parent="1"><mxGeometry relative="1" as="geometry"/></mxCell>
        </object>
      </root>
    </mxGraphModel>
  </diagram>
  <diagram id="legend" name="Legend &amp; assumptions">…</diagram>
</mxfile>
```

**Style presets** (in `codeviz-drawio/styles.toml`, so users can override them):

| Node kind | draw.io style |
| --- | --- |
| Service, Job | `rounded=1;whiteSpace=wrap;` with a tech badge in the label (`html=1`) |
| Frontend, Screen | `rounded=1;` plus a light fill per kind |
| Database, Cache | `shape=cylinder3;boundedLbl=1;size=12;` |
| Queue / topic | `shape=cylinder3;direction=south;` (horizontal cylinder) |
| ExternalApi | `shape=cloud;` |
| Actor | `shape=umlActor;verticalLabelPosition=bottom;` |
| Decision | `rhombus;` |
| Start / End | `ellipse;` / `rounded=1;arcSize=50;` |
| Edge: sync / async / inferred | solid / `endArrow=open;` / `dashed=1;strokeColor=#999999;` |

Every element carries `codeviz_id` and `evidence` attributes, which draw.io keeps as custom data (Edit Data). The tooltip shows the tech and source location. The **Legend & assumptions** page lists the node kinds, the inferred edges, the answered questions and the `notes`.

**Export:** with `--format svg,png`, the tool calls `drawio -x -f svg -o <out>.svg <in>.drawio` when the desktop CLI is installed. The `.drawio` file itself never depends on draw.io being installed.

## Integrations

One binary covers every harness: `codeviz mcp` serves MCP over stdio (local agents) or streamable HTTP (remote and cloud). The same pipeline is also usable as a Rust crate and as a GitHub Action.

### MCP tools

| Tool | Input | Returns |
| --- | --- | --- |
| `codeviz_system` | `path`, `focus?`, `depth?`, `provider?` | `status` (`done` / `needs_input`), file path, node and edge counts, assumptions, `run_id` |
| `codeviz_workflow` | `path`, `flow?`, `focus?`, `provider?` | Same; if `flow` is omitted and several are found, returns `needs_input` with the candidate flows |
| `codeviz_answer` | `run_id`, `answers{}` | Resumes the run; same result shape |
| `codeviz_extract` | `path`, `kind`, `focus?` | Compressed facts + Graph IR JSON schema (host mode) |
| `codeviz_render` | `path`, `diagram` (Graph IR JSON) | Validation errors, or the written file path |
| `codeviz_inspect` | `path` | `StackProfile` and fact counts; no model call |

Tool results include an SVG preview as an MCP resource link when export is available, so agents that can view images can check the diagram. Tool descriptions are written for agents, e.g. “Use when the user asks for an architecture or system-design diagram of this repo.”

### Install in each harness

```bash
# Claude Code
claude mcp add codeviz -- codeviz mcp

# Codex  (~/.codex/config.toml)
[mcp_servers.codeviz]
command = "codeviz"
args = ["mcp"]

# Any MCP client (Cursor, Windsurf, Claude Desktop): standard JSON config
{ "mcpServers": { "codeviz": { "command": "codeviz", "args": ["mcp"] } } }
```

Ship short wrappers too: `.claude/commands/system-diagram.md` and `workflow-diagram.md` slash commands (later bundled as a Claude Code plugin), plus an `AGENTS.md` snippet for Codex that says when to call which tool. In an agent, the default provider is `host` when no API key is set, so the agent’s own model does the synthesis.

### Distribution

- Release builds with `cargo-dist`: prebuilt binaries for macOS (arm64, x64), Linux (x64, arm64, musl) and Windows, a shell/PowerShell installer, and a Homebrew tap.
- `cargo install codeviz` and `cargo binstall codeviz`.
- An npm wrapper (`npx codeviz`) that downloads the matching binary, because many agent setups assume Node is present.
- Library: `codeviz_core::run(RunConfig) -> RunResult` and the individual stage functions, for embedding in other Rust tools.
- A GitHub Action, `codeviz/action@v1`, that regenerates diagrams on PRs, commits `docs/diagrams/*.drawio`, and posts the SVG diff as a PR comment.

## v2: GitHub links, cloud or local

In v2, a GitHub URL works anywhere a path does. The same pipeline runs either on the user’s machine or on a small hosted service, and both modes give the same `.drawio` output.

```bash
codeviz system https://github.com/acme/shop            # clone locally, run locally
codeviz workflow https://github.com/acme/shop --remote  # run on codeviz cloud, download + open locally
```

### Local mode

- Parse `owner/repo`, plus an optional `@ref`, `/tree/<branch>` or `/pull/<n>`. Shallow-clone (`--depth 1 --filter=blob:none`) into `~/.cache/codeviz/repos/<owner>/<repo>@<sha>` using `gix`, falling back to the `git` CLI.
- Private repos: use `GITHUB_TOKEN`, then `gh auth token`, then a device-flow login (`codeviz login github`).
- Re-runs on the same commit reuse the clone and every cached stage.

### Cloud mode (personal-scale SaaS)

| Piece | Choice |
| --- | --- |
| API + web UI | `axum` service on Fly.io; a minimal UI: paste a URL, answer questions, download or open the result |
| GitHub access | A GitHub App with read-only `contents` and `metadata`. Installation tokens for private repos; public repos need no install |
| Jobs | Postgres table polled with `FOR UPDATE SKIP LOCKED`. States: `queued → cloning → analyzing → awaiting_input → rendering → done/failed` |
| Workers | One ephemeral Fly Machine per job (same binary, `codeviz worker`), with a 2 GB disk, a 5 min timeout, and a 500 MB repo limit |
| Storage | Postgres for jobs, answers and the cache index; S3-compatible object storage (Tigris or R2) for `.drawio`/SVG outputs, with 7-day retention |
| LLM | Bring your own key (stored encrypted), or a free tier on the platform key with a daily quota |
| Auth | GitHub OAuth sign-in. `codeviz login` stores a CLI token for `--remote` |

**Security rules.** Workers never execute repo code: no installs, builds or scripts, only parsing. Clones are deleted when a job ends. Each worker has egress only to GitHub and the LLM provider. Logs never include file contents.

**Results.** The `.drawio` file can be downloaded, opened in diagrams.net through its open-from-URL link (a short-lived signed URL), or pulled by the CLI with `--remote`, which then opens it locally. An optional GitHub App feature can open a PR that adds `docs/diagrams/*.drawio`, and can regenerate the diagrams on pushes to the default branch.

**MCP over HTTP.** The cloud service also exposes the same tools at `https://<host>/mcp` (streamable HTTP with OAuth), so remote agents can call it without installing the binary.

## Testing and evals

Deterministic stages are tested with snapshots. The LLM stage is measured against a hand-labeled eval set, and CI runs it on every prompt change.

- **Unit tests:** one per detector and tree-sitter query, against tiny fixture repos in `tests/fixtures/<lang>-<framework>/`.
- **Snapshot tests** (`insta`): `StackProfile`, `Facts`, the layout output and the final XML for each fixture. Determinism check: two runs must produce byte-identical files.
- **XML validity:** parse every output back with `quick-xml`. In CI, run `drawio -x -f svg` headless (xvfb) and confirm it exits 0.
- **Eval corpus:** about 12 open-source repos covering all v1 languages. The RealWorld (Conduit) app is useful here because it has the same spec implemented in many backends and frontends. Each repo has a hand-written `expected.yaml` listing the components, stores, external services and one or two flows.
- **Metrics per run:** component recall, edge precision (share of edges backed by evidence and judged correct), number of questions asked, wall time, and tokens/cost. A prompt or model change must not lower recall or precision by more than 2 points.

## Milestones

1. **Weeks 1–2: skeleton.** Workspace, `scan`, `infer` for manifests and compose, the Graph IR, the draw.io writer, and a `--no-llm` system diagram that opens in draw.io.
2. **Weeks 3–4: extraction.** tree-sitter extractors for Python, TS/JS and Rust (routes, outbound calls, data access, messaging). Fact cache.
3. **Weeks 5–6: LLM synthesis.** Provider trait with Anthropic and OpenAI-compatible implementations, the system prompt, validation and repair. Clarifying questions in the terminal. `codeviz system` is usable end to end.
4. **Weeks 7–8: workflow.** Screen and UI-action extraction, cross-file route matching, swimlane layout, `codeviz workflow`.
5. **Weeks 9–10: integrations.** MCP server (`rmcp`) with elicitation and the `needs_input` fallback, host mode, Go and Java/Kotlin extractors, Terraform and k8s detectors.
6. **Weeks 11–12: release v1.** Stable re-runs, the eval suite in CI, `cargo-dist` releases, npm wrapper, Homebrew tap, docs, and a demo GIF.
7. **v2 (about 6 weeks):** GitHub URL in local mode, then the cloud service, the GitHub App, `--remote`, and MCP over HTTP.

## Open questions

- [x] Name: check that `codeviz` is free on crates.io, npm and GitHub before publishing.
- [x] License: MIT/Apache-2.0 for the CLI. Decide whether the cloud service is open source too.
- [x] Default synthesis model and the free-tier quota for cloud v2.
- [x] Whether cloud-provider icon sets (AWS/GCP/Azure shapes in draw.io) ship in v1 or come later behind `--icons`.
