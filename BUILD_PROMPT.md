You are building **codeviz**, a Rust tool that turns a codebase into editable draw.io diagrams. The full spec is in `SPEC.md` in this folder. Read all of it before writing any code. Where this prompt and SPEC.md disagree, follow this prompt.

## Scope: the local version (v1) only
Build everything in SPEC.md except the "v2: GitHub links, cloud or local" section and the `codeviz-cloud` crate. No GitHub cloning, no `--remote`, no web UI, no HTTP MCP auth. Do keep the `run_id` pause/resume design, so v2 can be added later without a rewrite.

## Hard rules
- The LLM never writes XML or coordinates. It returns Graph IR JSON, validated against a `schemars` schema. Layout and rendering are deterministic Rust.
- Every edge carries evidence (`file:line`). An edge without evidence is rendered dashed and marked inferred.
- Never execute code from the analyzed repo. Static parsing only.
- Output must be deterministic: same input + same cached LLM response gives byte-identical `.drawio` files.
- `--no-llm` must always produce a usable diagram, so the whole pipeline works with no API key.
- Keep crates small, put stages behind traits (`LlmProvider`, `Layouter`, detectors, extractors), use `thiserror` in libraries and `anyhow` only in the binary. No `unwrap()` outside tests.
- Stable Rust, edition 2021 or newer. `cargo clippy -- -D warnings` and `cargo fmt --check` must pass.

## Workspace layout
`crates/codeviz-core`, `codeviz-scan`, `codeviz-infer`, `codeviz-extract`, `codeviz-llm`, `codeviz-layout`, `codeviz-drawio`, `codeviz-mcp`, `codeviz-cli` (binary `codeviz`), plus `tests/fixtures/` and `evals/`. Use the dependencies listed in SPEC.md's Architecture table. Check the current crate versions (`cargo add`) instead of guessing them. For MCP, use `rmcp`, the official Rust SDK.

## How to work
Follow the SPEC.md milestones in order. Each phase ends with a working, tested build and a git commit (`feat(phase-N): ...`). At the end of each phase, stop and give me a short report: what works, a demo command I can run, and anything you changed from the spec and why. Then wait for my go-ahead before starting the next phase.

1. **Skeleton.** Workspace, `scan`, `infer` (package.json, pyproject/requirements, Cargo.toml, go.mod, pom/gradle, docker-compose, .env.example), the Graph IR types, the draw.io writer with style presets and a legend page, the pure-Rust layered layout, and `codeviz system --no-llm` writing `docs/diagrams/system.drawio` and opening it in draw.io (with the fallbacks from the spec). Also `codeviz inspect`.
2. **Extraction.** tree-sitter extractors with `.scm` query files for Python (FastAPI, Django, Flask), TS/JS (Express, Nest, Next.js, React), and Rust (Axum, Actix): routes, outbound calls, data access, messaging, auth. Every fact has a `Span`. blake3 fact cache in `.codeviz/`.
3. **LLM synthesis.** The `LlmProvider` trait with Anthropic, OpenAI-compatible and Ollama implementations. Versioned prompts, structured output, validation, one repair turn, fallback to `--no-llm`, response cache. Clarifying questions in the terminal via `dialoguer`, with answers saved to `codeviz.toml`. `codeviz system` works end to end.
4. **Workflow.** Screen and UI-action extraction, matching frontend calls to backend routes, flow detection (list the candidates and ask which to draw), swimlane layout, `codeviz workflow --flow <name>`.
5. **MCP and remaining languages.** `codeviz mcp` over stdio with the six tools in the spec. Elicitation when the client supports it, otherwise a `needs_input` result plus `codeviz_answer`. Host mode via `codeviz_extract` + `codeviz_render`. Go (Gin, Echo, gRPC) and Java/Kotlin (Spring Boot) extractors, plus Terraform and k8s detectors.
6. **Polish.** Stable re-runs (keep geometry the user moved, plus a "Removed since last run" layer), `--format svg,png` via the drawio CLI, `--json`, `--non-interactive`, the `insta` snapshot suite, an XML round-trip check, a README with install steps for Claude Code (`claude mcp add codeviz -- codeviz mcp`) and Codex (`~/.codex/config.toml`), `.claude/commands/system-diagram.md` and `workflow-diagram.md`, an `AGENTS.md` snippet, and a `cargo-dist` release config.

## Testing as you go
- For each framework, add a tiny fixture repo under `tests/fixtures/<lang>-<framework>/` and snapshot `StackProfile`, `Facts`, and the final XML.
- Unit-test each detector and query file.
- Open at least one generated `.drawio` by parsing it back with `quick-xml`. If the drawio CLI is installed, also export it to SVG to prove it is valid.
- LLM tests use recorded responses (a fake provider). Never call a real API in `cargo test`. Put real-model smoke tests behind `--ignored`.

## When you're unsure
If the spec is ambiguous or a dependency doesn't behave as the spec assumes, choose the simplest option that keeps the hard rules, note it in `DECISIONS.md`, and mention it in your phase report. Ask me only if a choice would be hard to undo.

Start by reading SPEC.md, then propose the Phase 1 file tree and the main types in one short message. After that, build Phase 1.
