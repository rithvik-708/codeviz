# codeviz

Turn a codebase into editable [draw.io](https://www.drawio.com) diagrams: a **system** diagram (services, data stores, queues, external APIs) or a **workflow** diagram (one user journey: screens, actions, API calls and what they reach, in swimlanes).

- **Static analysis only.** codeviz parses the repo with tree-sitter and reads manifests (package.json, pyproject, Cargo.toml, go.mod, pom.xml/Gradle, docker-compose, Kubernetes YAML, Terraform, `.env.example`). It never runs code from the repo.
- **Every arrow cites its source.** Each edge carries `file:line` evidence (in draw.io: select it, then Edit Data). An edge without evidence is drawn dashed and listed as inferred on the legend page.
- **The model never draws.** An optional LLM only groups and names things, returning JSON that is checked against a schema. Layout and the `.drawio` XML are deterministic Rust: the same input and the same cached model answer give the same bytes.
- **Works with no API key.** `--no-llm` (and any run without a key) draws a facts-only diagram.
- **Your edits survive.** Re-running keeps boxes you moved, waypoints you added, and cells and pages you drew yourself.

## Install

From source (Rust 1.88 or newer):

```bash
cargo install --locked --path crates/codeviz-cli   # installs the `codeviz` binary
```

Release builds (prebuilt binaries, shell and PowerShell installers, Homebrew) are configured with cargo-dist in `dist-workspace.toml`; see [Releasing](#releasing).

To export SVG or PNG, or to open diagrams directly, install the [draw.io desktop app](https://github.com/jgraph/drawio-desktop/releases). codeviz looks for `drawio` on PATH, then `/Applications/draw.io.app` on macOS, then `%LOCALAPPDATA%\Programs\draw.io` on Windows. Set `CODEVIZ_DRAWIO` to point at another location. The `.drawio` file never depends on it.

## Quick start

```bash
codeviz system .                    # docs/diagrams/system.drawio
codeviz workflow .                  # lists the user flows found and asks which to draw
codeviz workflow . --flow checkout  # docs/diagrams/workflow-checkout.drawio
codeviz inspect .                   # what was detected, with evidence; no model call
```

Useful flags (for `system` and `workflow`):

| Flag | What it does |
| --- | --- |
| `--no-llm` | Facts-only diagram: no model call, fully deterministic |
| `--out <file>` | Output path (default under `docs/diagrams/`) |
| `--focus <name or path>` | Limit to a subsystem, e.g. `--focus services/billing` |
| `--format drawio,svg,png` | Also export images through the draw.io desktop CLI |
| `--non-interactive` | Never prompt; take defaults and list each assumption on the legend page |
| `--answers <file>` | Answers to clarifying questions (YAML `id: answer`) |
| `--json` | Machine-readable result for scripts and CI |
| `--no-open` / `--open` | Open the result in draw.io (default: when stdout is a terminal) |
| `--provider`, `--model` | Pick the model, e.g. `anthropic:claude-opus-5-5`, `openai:gpt-5`, `ollama:qwen3` |

When codeviz has questions (what is `ACME_API_KEY`, which flow to draw), it asks in the terminal and saves the answers to `codeviz.toml`. In scripts, a paused run prints a `run_id`; answer it later with `codeviz answer <run_id>`.

## Models

On the command line, the model is chosen by `--provider`, then `provider` in `codeviz.toml`, then the environment: `ANTHROPIC_API_KEY` (default model `claude-opus-5-5`), then `OPENAI_API_KEY` (or `OPENAI_BASE_URL` for any OpenAI-compatible server), then a reachable Ollama at `OLLAMA_HOST` (default model `qwen3`). With none of these, codeviz draws the facts-only diagram.

What is sent is a compressed summary of the extracted facts (units, routes, calls, stores, each with its `file:line`), never whole files. Responses are cached in `.codeviz/`, so a re-run with no code changes costs nothing. `--no-llm` keeps everything local.

## Use it from an agent (MCP)

`codeviz mcp` serves six tools over stdio.

```bash
# Claude Code
claude mcp add codeviz -- codeviz mcp
```

```toml
# Codex: ~/.codex/config.toml
[mcp_servers.codeviz]
command = "codeviz"
args = ["mcp"]
```

```json
// Cursor, Windsurf, Claude Desktop and other MCP clients
{ "mcpServers": { "codeviz": { "command": "codeviz", "args": ["mcp"] } } }
```

| Tool | Use it to |
| --- | --- |
| `codeviz_system` | Draw the architecture of a repo (`path`, `focus?`, `depth?`, `provider?`) |
| `codeviz_workflow` | Draw one user flow (`path`, `flow?`, `focus?`, `provider?`) |
| `codeviz_answer` | Answer a paused run's questions (`run_id`, `answers`, `path?`) |
| `codeviz_extract` | Host mode, step 1: get the facts, instructions, a draft and the Graph IR schema |
| `codeviz_render` | Host mode, step 2: validate a Graph IR diagram and draw it (`path`, `diagram`) |
| `codeviz_inspect` | See the detected stack, fact counts and flows; no drawing |

How questions reach the user: clients that support MCP forms (elicitation) get a form. Otherwise the result has `status: "needs_input"` with the questions and a `run_id`, and the agent asks the user and calls `codeviz_answer`.

**Host mode, the default over MCP: the agent is the model.** No API key is read or needed. `codeviz_system` and `codeviz_workflow` write a draft from static analysis and return `host`: the facts (each with file:line), the instructions, the draft and the Graph IR schema. The agent writes the Graph IR itself (reusing the draft's ids) and passes it to `codeviz_render`, which checks it as strictly as model output and writes nothing if it is invalid. `codeviz_extract` returns the same `host` data without drawing. Pass `provider: "none"` to stop at the facts-only draft, or `anthropic`, `openai` or `ollama` to have codeviz call that model itself; a `provider` in `codeviz.toml` applies too. API keys in the environment are never used over MCP unless one of those is named.

When the draw.io desktop app is installed, tool results also link an SVG preview (a `resource_link`), so agents that read images can check the diagram.

Ready-made wrappers:

- **Claude Code slash commands:** copy [`.claude/commands/system-diagram.md`](.claude/commands/system-diagram.md) and [`.claude/commands/workflow-diagram.md`](.claude/commands/workflow-diagram.md) into your repo's `.claude/commands/` (or `~/.claude/commands/`), then run `/system-diagram` or `/workflow-diagram checkout`.
- **Codex:** add the snippet in [`AGENTS.md`](AGENTS.md) to your repo's `AGENTS.md`.

## Editing and re-running

Open the `.drawio` in draw.io and edit freely. When you run codeviz again over the same file:

- A box you moved or resized keeps its place and size. Boxes you did not touch follow the new layout, so an unchanged repo gives the same file. Moving a box back exactly where codeviz put it hands it back to the layout.
- A new box connected to one you moved is placed beside it, and boxes that would overlap a kept one are moved down.
- codeviz routes arrows around the boxes, and re-routes them when you move a box. An arrow you bent yourself (added or dragged its waypoints) keeps your bends, and draw.io picks its ends. A label you dragged along an arrow you did not bend goes back to codeviz's place.
- Cells you added (notes, arrows, your own layers) and pages you added are kept as they are.
- Boxes that are no longer in the code move to a hidden layer, **Removed since last run** (Edit → Layers), instead of being deleted. They come back if the code does.
- Labels and styles of codeviz's own boxes are regenerated. To rename a box for good, use `[names]` in `codeviz.toml`.
- If the file cannot be read as a diagram, it is copied to `<file>.bak` before it is replaced.

## Configuration

`codeviz init` writes a `codeviz.toml` with the detected defaults. Every key is optional:

```toml
provider = "anthropic:claude-opus-5-5"   # or openai:…, ollama:…, host
output_dir = "docs/diagrams"
ignore = ["legacy/**"]
styles = "codeviz-styles.toml"           # override the draw.io style presets

[names]          # rename diagram nodes by id
svc-api = "Orders API"

[answers]        # saved answers to clarifying questions (written for you)
```

The cache lives in `.codeviz/` (or `$CODEVIZ_CACHE_DIR`); `codeviz cache clear` deletes it.

## What it understands

| Language | Frameworks and libraries |
| --- | --- |
| Python | FastAPI, Django, Flask; SQLAlchemy, Django ORM, MongoDB, Redis; requests and HTTP clients; Celery, Kafka, RabbitMQ, NATS; boto3, Stripe, OpenAI and other SDKs |
| TypeScript / JavaScript | Express, Fastify, NestJS, Next.js, React and React Router (screens, actions, `fetch`/axios calls); Prisma, TypeORM, Drizzle, MongoDB, Redis; Kafka, BullMQ, RabbitMQ, NATS; common SDKs |
| Rust | Axum, Actix Web; sqlx, Diesel, Redis, MongoDB; reqwest; Kafka, NATS, RabbitMQ |
| Go | Gin, Echo, Chi, Fiber, net/http, gRPC; GORM, database/sql, go-redis, MongoDB, Kafka, NATS, RabbitMQ |
| Java / Kotlin | Spring Boot: routes, RestTemplate/WebClient/Feign, Spring Data (JPA, MongoDB), JdbcTemplate, Redis, Kafka, RabbitMQ, Spring Security. Java also: JMS, and the AWS, Stripe and Twilio SDKs |
| Infrastructure | docker-compose, Dockerfiles, Kubernetes workloads, Terraform (managed stores and queues), `.env.example` |

Known limits: calls are followed within a file and, in Go, within a package. A Spring controller's calls into a `@Service` in another file are not followed. Kubernetes Services, Helm templates and Terraform compute resources are not read. See `DECISIONS.md` for every such choice.

## Development

```bash
cargo test --workspace                        # fixtures, snapshots (insta), XML round-trips, MCP
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

Tests never call a real model: LLM tests replay recorded responses. A real-model smoke test exists behind `--ignored` (`cargo test -p codeviz-cli --test llm -- --ignored`) and needs an API key.

### Releasing

`dist-workspace.toml` configures [cargo-dist](https://github.com/axodotdev/cargo-dist) for macOS (arm64, x64), Linux (x64, arm64, musl) and Windows, with shell and PowerShell installers and a Homebrew formula. Before the first release, add `repository` to `crates/codeviz-cli/Cargo.toml` and, for Homebrew, the `tap` and `publish-jobs` in `dist-workspace.toml` (the comments there say how), then run `dist generate` to write `.github/workflows/release.yml`. Pushing a `v*` tag then builds and publishes the release. `dist plan` lists what a release would contain.

## License

MIT OR Apache-2.0.
