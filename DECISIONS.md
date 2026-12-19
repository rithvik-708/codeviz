# Decisions

Choices made where SPEC.md was ambiguous or a dependency behaved differently than assumed.
Newest phase last.

## Phase 1

1. **Crate layering.** SPEC puts both the Graph IR and `run()` in `codeviz-core`, but every stage
   crate needs the IR, so core cannot depend on them. `codeviz-core` owns the types, the stage
   traits (`Scanner`, `StackInferrer`, `FactExtractor`, `Layouter`, `Renderer`) and
   `run(&RunConfig, &Stages)`; callers (the CLI now, MCP later) pass in the concrete stages.
   The library entry point is therefore `codeviz_core::run(cfg, stages)`, not `run(cfg)`.
2. **YAML crate.** `serde_yaml` is deprecated upstream; using `serde_norway`, a maintained fork with
   the same API.
3. **MSRV 1.88, edition 2024.** Current `ignore`, `globset` and `quick-xml` need Rust 1.88.
4. **Phase-1 facts are stack facts.** Until the tree-sitter extractors land, every fact is a
   `FactKind::Stack` derived from a detector signal (manifest dependency, compose service,
   `depends_on`, env host, port, image). Fact ids are content-derived: `f` + 11 hex chars of
   blake3(kind, value, detail, scope, file:line). Evidence lists put the declaration (compose
   service or manifest) first, then sort by file and line.
5. **Line numbers.** serde parsers do not report positions, so detectors parse with serde and then
   locate the line with deterministic text scans (`codeviz-infer/src/lines.rs`). `pom.xml` uses
   quick-xml byte offsets.
6. **Default output** is `<repo root>/docs/diagrams/system.drawio` (from `output_dir` in
   codeviz.toml); `--out` is relative to the current directory. The scanner skips `*.drawio` and
   `.codeviz/` so outputs never feed back into the analysis.
7. **Secrets.** The scanner never reads `.env`, `.env.*`, `*.env`, `*.pem`, `*.key`, `*.p12`, `*.pfx`
   or SSH keys; only example env files (`.env.example`, `.env.sample`, ...) are indexed. Unreadable
   files are skipped instead of failing the scan.
8. **What is left off a depth-1 diagram, always with a legend note:** library packages (no
   framework, entrypoint, Dockerfile or compose service) and dev/ops helper containers (adminer,
   zookeeper, kafka-ui, observability, localstack, ...).
9. **Questions without a prompt yet.** Low-confidence externals (an unknown `*_API_KEY`, an unknown
   `https://` host, `boto3`/`aws-sdk`) become `what-is-<id>` questions with the options
   third-party / internal / ignore. Phase 1 has no terminal prompt, so defaults are applied and each
   one is written to the legend as an assumption; saved answers in `[answers]` of codeviz.toml are
   honoured. At most 5 questions per run; extra ones become assumptions.
10. **No provider yet.** Without `--no-llm`, `system` warns and draws the facts-only diagram, which is
    SPEC's final provider fallback.
11. **`--depth 2/3`** is accepted but needs code-level facts; it warns and draws depth 1.
12. **Tiers** follow SPEC order: actors, frontends, gateways (nginx/traefik/...), services,
    jobs and queues, data stores, external APIs. Containers sit in the column of their leftmost
    member.
13. **Groups.** One deployment container per compose-file directory; containers with fewer than two
    members are dropped.
14. **User actor.** Added when there is a gateway (otherwise when there is a frontend). Its edge cites
    the published compose port as evidence; with no published port it is drawn as inferred.
15. **run_id** = the first 16 hex chars of blake3(kind, repo fingerprint, focus, depth, config). It is
    returned now; run state is persisted with the clarify step in phase 3.
16. **Self-check.** The draw.io renderer re-parses its own XML with quick-xml (unique ids,
    `parent`/`source`/`target` resolve) before anything is written.
17. **Opening** defaults to on when stdout is a terminal and `--json` is off. `--non-interactive`
    turns on automatically when stdin is not a terminal.
18. `tests/fixtures/` is excluded from the Cargo workspace because the `rust-axum` fixture has its
    own `Cargo.toml`.
19. **Skipped directories** besides vendored/build output: `.devcontainer`, `fixtures`,
    `__fixtures__`, `testdata`, `__mocks__`. Found by running `inspect` on real repos, where test
    fixtures and dev-container compose files showed up as units.
20. **Repos without manifests.** `services/*` and `apps/*` directories without a manifest, and a repo
    with no manifest, Dockerfile or compose file at all, become one unit built from their source files
    (evidence: the first file of each language). An empty repo still gets a valid file, plus a warning
    and a legend note saying nothing was found.
21. **Compose override files.** When a service appears in several compose files, how it is built
    (`build`, then `image`) decides whether it is a unit or a store, whichever file comes first.
22. **External naming.** An unknown URL host is named after its variable (`NVIDIA_NIM_BASE_URL` gives
    "Nvidia Nim", with the host as the tech), so the matching `NVIDIA_NIM_API_KEY` lands on the same
    box. API keys named after the repo's own units (`ROUTY_API_KEY` in the Routy repo) are not
    treated as vendors.

## Phase 2

1. **tree-sitter 0.26.13, not 0.27.** tree-sitter 0.27 needs Rust 1.90; 0.26.13 builds on the
   1.88 MSRV. Grammars: python 0.25, typescript 0.23 (TypeScript and TSX), javascript 0.25,
   rust 0.24. The parser crates are built with `opt-level = 3` even in dev builds, because query
   compilation in the C core dominated test time without it.
2. **One generic interpreter, data-only query files.** Each `.scm` file says what it found with
   `#set!` properties (`fact`, `method`, `protocol`, `store`, `system`, `direction`, ...) and a fixed
   set of capture names (`@fact`, `@path`, `@method`, `@router`, `@target`, `@sql`, `@topic`, ...).
   `engine.rs` turns any match into a fact; adding a framework means adding a query file, no Rust.
   Header lines gate files: `;; requires:` (file text must contain a token), `;; unit_framework:`
   (unit must use the framework, for Next.js file routing), `;; grammars:` (JSX-only patterns are
   not compiled for plain TypeScript). A `requires` property gates a single pattern.
3. **What counts.** Routes (method, path as written, normalized pattern `/orders/{}`, handler,
   framework), router mounts, outbound calls (HTTP when the target is a URL or a path; vendor SDKs by
   client constructor or module), data access (ORM calls, raw SQL parsed for read/write and the first
   table, store clients), messages (produce/consume with topic), auth (OAuth2, JWT, sessions,
   guards, NextAuth, Clerk, Passport, Firebase/Supabase Auth). Frontend pages are routes with method
   `PAGE` (Next.js pages, React Router routes), so the workflow phase can use them as screens.
4. **Prefixes are joined within a file only.** `APIRouter(prefix=)`, `Blueprint(url_prefix=)`,
   Nest `@Controller('x')`, and a router mounted in the same file (`app.use('/api', router)`,
   `include_router(router, prefix=)`) are applied. Mounts across files (`app.use('/x', require(...))`,
   Django `include()`, Actix `web::scope`, Fastify `register(..., {prefix})`) are recorded as `mount`
   facts and resolved in Phase 4, where frontend calls are matched to backend routes.
5. **Next.js file routing** comes from paths: `app/**/route.ts` exports (`GET`, `export const POST`,
   `export { handler as GET }`), `pages/api/**` default exports (`ANY`), and `page.tsx` / `pages/**`
   default exports (`PAGE`). Route groups `(x)`, slots `@x` and private folders `_x` are dropped.
6. **Not part of the running system:** test files and folders, `benchmarks/`, `bench/`, `examples/`,
   `scripts/`, stories. Their routes and calls are not extracted.
7. **One node, one fact.** When several patterns match the same node, a mount beats a route and a
   route beats a call (`path("api/", include(...))` is a mount, not a route). The same fact twice on
   one line (`tx.execute(sql`...`)`) is kept once.
8. **Code facts feed the profile** (`codeviz_core::enrich`): SDK calls and absolute-URL calls link the
   unit to an external (an existing one by tech or host, else a new one named after the host); a URL
   whose host is another unit links the two units; data access adds evidence and entity labels to
   the unit's database or cache link; messages link unit → queue ("publishes t") and queue → unit
   ("consumes t"). When code shows a unit consuming, a config-only unit → queue link is turned
   around, so arrows follow the data. Relative calls (`fetch('/api/orders')`) stay facts until
   Phase 4.
9. **Stores only code mentions are drawn**, with an assumption on the legend page (a Next.js app that
   uses Prisma but names no database gets a "Database" box with tech "Prisma"). A generic store
   (SQL, an ORM) goes to the unit's only database, else the repo's only database.
10. **Evidence on a link is capped** at 8 code facts (the first by file and line); every fact is
    still in `inspect --json`. Without the cap one Drizzle app put 120 spans on one edge.
11. **Fact cache.** `.codeviz/facts/<key>.json`, key = blake3 of extractor version, query sources,
    grammar, file path, file content hash, and the queries enabled for the file. Facts are cached
    without a scope and stamped with the unit after loading, so a unit change never needs a re-parse.
    Cached files are not parsed and queries are compiled only for grammars with a miss, so a warm
    run does no tree-sitter work (1030-file repo: 0.52 s cold, 0.03 s warm). A cache that cannot
    be written only costs time. `--no-cache` skips it; `CODEVIZ_CACHE_DIR` moves it (the tests use
    this so fixtures stay clean).
12. **Fastify** was added beside Express, Nest, Next.js and React: it is the framework of one of the
    real repos used for checking, and it is one query file.
13. **Edge labels** come from code: entity names on data links (`order`, `orders`), topics on queue
    links. Node tooltips add route, page and auth counts.
14. **Guarding against look-alikes.** Framework gates match import specifiers (`"express"`), not bare
    words (`expression`), and Express/Fastify route paths must start with `/` or `*`. Model-class
    calls (`Order.find`) count only in files that import an ORM or a models module, and never create
    a store on their own. SQL keywords count only at the top level, so `extract(epoch from x)` or a
    subquery never supplies the table name. Each of these came from a false fact on a real repo.

## Phase 3

1. **Raw HTTP with `reqwest`, not the official Anthropic Rust SDK.** SPEC lists `reqwest` and
   `tokio` for `codeviz-llm`, the same crate also talks to OpenAI-compatible servers and Ollama, and
   the SDK needs Rust 1.94 while the workspace MSRV is 1.88. TLS is rustls, so no OpenSSL.
2. **Structured outputs instead of a forced tool call (Anthropic).** SPEC says the schema goes in
   as a tool definition. Current Claude models (Opus 5.5, Sonnet 5.5) reject a forced
   `tool_choice`, so the schema goes in `output_config.format` (`json_schema`), which also
   guarantees schema-shaped JSON. Requests use API version `2026-10-21`, send no `temperature` or
   `thinking` (adaptive by default), set `effort: high` (Opus 5.5 defaults to `medium`), and read
   only `text` blocks. `stop_reason` `refusal` and `max_tokens` are errors that trigger the
   fallback. On models that support it, `fallbacks: "default"` (beta
   `server-side-fallback-2026-07-01`) lets the API retry a refused request on another model;
   it is only sent to `api.anthropic.com`, not to a custom `ANTHROPIC_BASE_URL`.
   OpenAI-compatible servers get `response_format: json_schema` (not strict: strict mode demands
   every property be required); Ollama gets the schema as `format`.
3. **Default models.** Anthropic: `claude-opus-5-5`; OpenAI: `gpt-5` (override with
   `--model openai:<model>` or `OPENAI_MODEL`); Ollama: `qwen3`. `max_tokens` is 32k (room for
   thinking plus a 40-node diagram) with a 10-minute HTTP timeout instead of streaming. Rate
   limits, 5xx and connection errors are retried twice (2 s, 8 s); a timeout is not retried.
4. **The schema is reduced before sending.** `schemars` emits `oneOf`, `minimum`, `format: uint32`,
   `type: [T, "null"]`, `$schema` and objects without `additionalProperties: false`, which
   structured-output APIs reject. `schema::for_structured_output` rewrites them (unit-tested
   against that list). Validation still runs on the parsed result.
5. **Where the loop lives.** `codeviz-core` stays synchronous and owns the deterministic part:
   parse, normalize, validate, one repair turn, fallback (`core::synth`). The `Synthesizer` trait
   only proposes JSON. `LlmSynthesizer` (in `codeviz-llm`) blocks on a current-thread tokio
   runtime. Phase 5 (MCP, async) must call the pipeline from `spawn_blocking`.
6. **Normalize before validating, so a trivial slip does not burn the repair turn.** Labels are
   capped at 40 characters, whitespace trimmed, duplicate evidence removed and the diagram kind
   forced; ids that are not slugs are slugged everywhere they appear. Unknown fact ids, unknown
   nodes, missing stores, an empty diagram, a diagram with nothing matching `--focus`, and ids
   that could collide with draw.io's own cells (`0`, `1`, `legend…`) go to the repair turn. The
   repair turn is one user message (context, rejected output, errors), not a replayed assistant
   turn, so it works the same on every provider. A second failure falls back to the facts-only
   diagram, and the warning quotes up to five errors. A provider error (HTTP, timeout, refusal,
   truncation, bad JSON) falls back at once.
7. **The model gets the draft.** The context ends with the facts-only diagram as JSON, and the
   prompt asks the model to reuse its ids. That keeps `--focus`, `[names]` overrides and the
   "every store is drawn" check working on model output. With `--focus` the draft is already
   narrowed, only the focused units' facts are listed, and the model's output is narrowed again
   the same way. `[names]` keys that are detected names are matched through the draft's node ids,
   so they still apply after the model renames a node.
8. **Context compression is deterministic and has no map step yet.** Units, infrastructure and
   links with their fact ids, code facts per unit (each line cites `[fact id] … (file:line)`),
   answered questions, analysis assumptions, at most five merged excerpts (±4 lines) around
   outbound calls no draft edge explains, then the draft. Lists are capped per unit and the caps
   shrink (60 → 4) until the text fits about 30k tokens. Real repos from phase 2 come to 0.5k–16k
   characters. The cheap-model map step for repos over 2000 files is deferred: deterministic
   capping covers what we have seen, and BUILD_PROMPT's phase 3 list does not name it.
9. **Response cache.** Key = blake3(prompt version, hash of all prompt files, provider:model, the
   full request: context, answers, focus, depth, repair turn and schema), stored under
   `.codeviz/llm/`. When the first response fails validation and the repair succeeds, both are
   kept, so a re-run replays the same path without a call. When both fail, both are removed, so
   the next run asks the model again instead of replaying the failure. Provider errors are never
   cached.
   `--no-cache` skips it. Same inputs and a cached response give byte-identical `.drawio` files
   (tested).
10. **Provider selection.** `--provider`/`--model`, then `provider` in `codeviz.toml`, then
    `ANTHROPIC_API_KEY` (or `ANTHROPIC_AUTH_TOKEN`), `OPENAI_API_KEY`, a reachable Ollama
    (`OLLAMA_HOST`, 500 ms probe), else facts-only with a warning. A flag or config entry that
    cannot work (say, `--provider anthropic` without a key) is an error rather than a silent
    fallback. `--model claude-…` implies anthropic; other bare models need a provider prefix.
11. **`replay:<file>` provider.** Serves recorded responses from a JSON file (an array is served in
    order). It is how the CLI tests exercise the LLM path with no network, and it is usable in CI.
    `host` exists and explains that host mode runs through MCP (phase 5).
12. **Clarify.** Profile questions are asked before synthesis; model-raised questions after it,
    within what is left of the five-question budget. Malformed model questions (default out of
    range, kind/default mismatch, duplicate or already answered id) are dropped. The model draws
    as if each default were the answer, so only an answer that differs from the default costs a
    second synthesis, which is told not to ask again. In a terminal (stdin and stderr are TTYs)
    `dialoguer` prompts on stderr with evidence above each question; otherwise, or with
    `--non-interactive`, defaults are used and written to the legend.
13. **Saving answers.** Answers given in the terminal or via `codeviz answer` are saved to
    `codeviz.toml` (`[answers]`) once the diagram is written; `--answers <file>` applies to one
    run and is not saved. The file is re-read before saving, but it is rewritten as plain TOML, so comments in it are lost.
    Answers to model questions are saved as text ("question → answer"), because the question
    itself is not stored anywhere and the next model needs to read it. Answer files may use option
    text (`what-is-partner: Internal service`) as well as indices.
14. **Pause and resume.** A run that pauses (a clarifier returns `Pause`, as MCP will) or that used
    defaults records itself under `.codeviz/runs/<run_id>.json`. `codeviz answer <RUN_ID> [PATH]`
    asks those questions (or reads `--answers`), saves the answers and draws again; the fact and
    response caches make that cheap. SPEC shows `codeviz answer <RUN_ID>` without a path; the
    optional `PATH` (default `.`) is there because records live in the repo's `.codeviz/`. The
    terminal CLI never pauses itself.
15. **Fixed a phase 1 bug found by driving the prompts in a pseudo-terminal:** answering
    "Internal service" for an external API drew it as a service, and the "every store and
    external is drawn" check then failed the run. A node of any kind that cites the component's
    evidence now counts as drawing it.
16. **No real model was called while building this phase.** The provider wire formats are
    unit-tested against the documented request/response shapes, but none has been run against a
    live server. The recorded responses in `crates/codeviz-cli/tests/llm/` are hand-written from
    the facts-only draft, not captured from a model. `cargo test -p codeviz-cli --test llm --
    --ignored` runs a real-model smoke test with whatever provider the environment selects.

## Phase 4

1. **Four new fact kinds, all links between facts.** `navigation` (`router.push("/x")`,
   `<Link href="/x">`, `redirect("/x")`), `ui_action` (`onClick`/`onSubmit`/`onPress` handlers and
   `<form action={...}>`, with the button or form label), `component` (a capitalized function that
   returns JSX: what it renders and what runs on render), and `function` (a named function or a
   route handler: the facts it leads to and the repo functions it calls). `Mount` gained the module
   the router came from. Components are reported even when empty, because a screen's actions are
   found through its component. `EXTRACTOR_VERSION` is now 2, so fact caches rebuild; only the
   `inspect-*` snapshots changed, and `inspect --json` also lists the candidate `flows`.
2. **Cross-file resolution follows import specifiers only.** Relative imports (with the usual JS
   extensions and `index.*`), `@/`, `~/` and `#` aliases matched by a unique path tail, and Python
   dotted or relative modules. No `tsconfig` paths, no `node_modules`, no re-exports through
   barrel files. When more than one file fits, the link is dropped instead of guessed. Calls are
   followed three levels deep.
3. **Module-level clients count where they are used.** `const stripe = new Stripe(...)` is a fact
   at the constructor; a handler calling `stripe.paymentIntents.create(...)` now leads to that
   fact, as does `cache.lrange(...)` for `cache = redis.Redis(...)`. Only module-level bindings
   are followed. Class fields (`this.stripe`) are not.
4. **Matching frontend calls to backend routes.** Only HTTP calls are matched. A leading base-URL
   placeholder (`${API}`) is stripped, the method must match (or the route accepts any method),
   and a cross-file mount prefix is applied through the mount's module. An exact path match wins.
   Otherwise a whole-segment suffix match is accepted when it is unique and contains at least one
   literal segment (`/api/orders/${id}` never matches `/api/orders`), and the legend says so. A
   relative call that matches no route becomes an API node with a legend note.
5. **Screens are page routes:** Next.js `app/` and `pages/`, plus React Router (`path` +
   `element={<X/>}` or `Component: X`). A screen covers its page component and the components it
   renders. A component rendered by more than one screen (a navbar) is shared, and its links do
   not extend flows. Vue Router, Angular and SvelteKit screens are deferred.
6. **Flow candidates.** There is one candidate per screen that does something, walking
   navigation (an action's navigation first, then links in the screen's own components) two
   levels deep, up to six screens. The home page `/` is a hub: reached from another screen, it is
   drawn as where the flow ends instead of leading everywhere. A flow is named after its entry
   path (`/` → `home`, `/orders/[id]` → `orders-id`). Flows are ranked by screens × 3 +
   actions × 2 + calls, then by name. A repo with routes but no screens gets one API flow per
   resource (the first path segment after `api` and version prefixes); health and metrics
   probes are dropped when anything else is found.
7. **Choosing the flow.** `--flow` (a name or an entry path) wins. Otherwise a single candidate is
   drawn as is, and with several, one single-choice question lists up to eight, counted in the
   five-question budget; `--non-interactive` draws the first and lists the rest. The choice is
   not saved to `codeviz.toml`. It is part of the run id (for workflows only, so system run ids
   are unchanged), and a run record keeps the candidate names, so `codeviz answer` turns the
   answer into `--flow`.
8. **No flow is an error, not an empty diagram.** With nothing to trace (for example, Go or Java
   until phase 5 adds their extractors), `codeviz workflow` exits with the reason and points to
   `codeviz system`. An unknown `--flow` lists the candidates. Whenever a flow exists, `--no-llm`
   draws it.
9. **Lanes come from node kinds, not the model.** User: start, end, actor, action. Frontend:
   screen, frontend, decision. Backend: service, job, queue, database, cache. External:
   external API. They are assigned to the draft, during normalization of model output, and after
   synthesis, so model `groups` are ignored and the prompt tells the model to leave them empty.
10. **Drawing a flow.** Start → entry screen cites the page fact. Edges into End cite the last
    action or screen, so no workflow edge is inferred unless the model adds one. A flow has at
    most 5 actions per screen, 6 effects per step and 2 backend levels. The 40-node cap keeps a
    slot for End, and dropped steps are counted on the legend. Stores, externals and services
    reuse the system diagram's ids, so `[names]` and saved answers apply to both diagrams;
    `[names]` also wins over a model's labels, as in system diagrams.
11. **LLM path.** A workflow gets `workflow_v1.md` (rewritten before its first use; it was never
    sent) and a context with the units, stores and the traced flow, one fact id per step, plus the
    facts-only draft. No code excerpts are sent. Model output is checked with the workflow rules
    (one Start, an End, everything reachable) without the focus and profile checks of system
    diagrams. The prompt fingerprint in the response cache key now covers only the prompts a
    kind uses, so cached system responses miss once and editing one prompt no longer invalidates
    the other kind.
12. **Swimlane layout.** Lanes sit side by side as columns. Rows come from the longest path from
    Start, with back edges ignored, and End sits on the last row; barycenter sweeps order each
    cell. The `lane` style is a plain `swimlane` with its header on top. `DefaultLayouter` picks
    layered or swimlane layout by diagram kind.
13. **Deferred, from SPEC's workflow scope:** state transitions (SPEC's "state changes"),
    extracting branches from code (decisions come only from the model, and their unsupported
    branches are inferred), and using call→route matches to add web → api links to system
    diagrams (that would change every system snapshot).
14. **Fixture `ts-fullstack`:** Next.js pages with a form, buttons, `router.push` and `<Link>`,
    and an Express API mounted across files (`require` and `import`) with Prisma, Stripe and
    Kafka. The recorded workflow response in `crates/codeviz-cli/tests/llm/` is hand-written from
    the facts-only draft, as in phase 3.
15. **`--focus` means something narrower on `workflow`.** On `system` it cuts the diagram down to
    the focused units. On `workflow` it filters the candidate flows: it keeps flows that touch a
    unit or path, or whose name or entry contains the text. The chosen flow is drawn whole, and
    a focus that matches no flow is an error.
16. **A workflow run asks no stack questions.** Saved answers in `codeviz.toml` still decide how
    stores and services are drawn, but questions answered with their defaults are not listed on
    the workflow legend (`codeviz system` asks them and records the defaults). The only
    questions a workflow run asks are the flow choice and any the model raises. No fixture flow
    reaches a node that depends on an unanswered question.
17. **Module-level client linking (item 3) only covers SDK, data-store and messaging facts.** A
    module-level `const boot = fetch(...)` is one request, so `boot.then(...)` elsewhere is not
    linked to it.

## Phase 5

1. **Questions over MCP go through the run's pause and resume, by one of three routes.**
   SPEC asks for elicitation when the client supports it, else a `needs_input` result plus
   `codeviz_answer`. rmcp 3.16 implements MCP 2026-07-28, where a server may no longer send
   requests to the client during a call. So:
   - on 2026-07-28 with form elicitation, the tool returns an input-required result and the
     client calls again with the answers (`request_state` carries the run id and repo root);
   - on an older protocol with form elicitation, the server asks during the call
     (`elicitation/create`) and draws again in the same call;
   - otherwise, or when the user declines, the result is `needs_input`.

   In every case the run is recorded first, so a declined form can still be answered with
   `codeviz_answer`. One form holds all of a run's questions. Questions the model raises after
   the answers take their defaults, as with `codeviz answer`, so each call asks at most once.
2. **`codeviz_answer` takes an optional `path`.** SPEC's signature is `(run_id, answers)`, but
   run records live under each repo's cache directory. The server remembers the repo of each
   run it paused; after a restart, or for a run started from the CLI, pass `path`.
3. **No API key under MCP means the facts-only diagram plus a pointer to host mode.** SPEC says
   the default provider in an agent is host when no key is set. The server cannot make the host
   agent write a graph, so it draws the facts-only diagram (always usable) and says how to do
   better: `codeviz_extract`, then `codeviz_render`. `provider: "host"`, or `provider = "host"`
   in `codeviz.toml`, does the same; `provider: "none"` draws facts-only with no hint.
4. **Host mode is strict.** `codeviz_render` normalizes and validates the host's diagram exactly
   like model output (same focus handling, same `[names]` overrides, same lanes), but with no
   repair turn and no fall back: it returns `status: invalid` and the errors, and writes
   nothing. Questions inside the host's diagram are dropped with a warning; the host can ask
   the user itself. Results say `synthesis: "host"`.
5. **Host-mode workflow flows.** `codeviz_extract` with `kind: workflow` and no `flow` drafts
   the first candidate, lists all of them, and says so in `notes`. `codeviz_render` takes the
   same `flow` (default: the first again), which picks the draft the diagram is checked against
   and names the output `workflow-<flow>.drawio`.
6. **`codeviz_extract` returns** the compressed context a model would get
   (`codeviz_llm::context::build`), the versioned instructions for the kind, the facts-only
   draft, and the Graph IR JSON schema. It runs no model and writes nothing.
7. **The pipeline wiring moved into `codeviz-mcp::app`**, which the CLI now uses, so the CLI and
   the server pick providers, record runs and resume them the same way. The server runs each
   pipeline call on a blocking thread and builds and drops the stages there, since the model
   client owns a runtime. `codeviz mcp` writes only JSON-RPC to stdout; one test spawns the
   real binary and checks every line.
8. **Deferred: the SVG preview resource link** (it needs `--format svg`, phase 6). Done in phase 6, item 6.
9. **Go: Gin, Echo, Chi, Fiber, net/http and gRPC.**
   - Gin, Echo and Fiber route groups (`api := r.Group("/api")`) are prefixes, nested groups
     included. Chi `Route("/api", func(r) {...})` is a scoped prefix and `Mount` is a mount.
   - Go 1.22 mux patterns (`"GET /orders/{id}"`) give the method.
   - A gRPC `RegisterOrdersServer` call is a route `RPC /Orders`: one route per service, not
     per method. Its effects are what the registration call reaches (the server's constructor),
     not the RPC methods, which nothing links to the registration without types.
     `grpc.Dial` and `grpc.NewClient` targets are outbound `grpc` calls; a bare `host:port` or
     `dns:///host:port` target links to the unit of that name.
   - MongoDB: `Collection("x")` names the collection; driver-only method names (`InsertOne`,
     `UpdateOne`, `FindOne`, …) are reads and writes. GORM's `Find`/`First` are not taken.
   - Handlers given as method values (`h.getOrder`) link to the method of that name in the same
     file, else to a function or method of that name in any `.go` file of the same directory
     (Go's package). Plain calls to names not defined in the file (`notify(o)`) resolve the same
     way; Go builtins are skipped. Methods are matched by name only, so a name defined more
     than once in the directory (`Create` on two handler types) links to neither. Handlers
     from another package (`handlers.GetOrder`) are not followed.
   - Echo takes the handler from the second argument (middleware may follow). An empty path in a
     group (`g.POST("", h.create)`) is the group's own path.
   - Kafka topics count only when they are string literals: a helper's `topic` parameter names
     no topic.
10. **Java and Kotlin: Spring Boot.**
    - Class-level `@RequestMapping` is a prefix, and `@GetMapping` and the other mappings
      (string, `value =`, `path =`, arrays: the first path) are routes.
      `@RequestMapping(value, method = RequestMethod.X)` is supported; on a method with no
      `method` it means any method.
    - Calls: RestTemplate, WebClient/RestClient (`get().uri(...)`), `@FeignClient(url = ...)`
      and `java.net.http`.
    - Data: Spring Data repository interfaces (JPA, Mongo) give the entity. Calls on a variable
      or field named `…Repository`/`…repo` are `Spring Data` reads and writes. Also JdbcTemplate
      SQL and `RedisTemplate`.
    - Messaging: `KafkaTemplate.send`, `@KafkaListener`, `RabbitTemplate`/`@RabbitListener`,
      and JMS. Auth: `@PreAuthorize`, `@Secured`, `@RolesAllowed`, OAuth2 resource server, jjwt.
    - Only the same-file call graph is followed (private helpers, as in the fixtures). A
      controller that calls a repository directly is fine: the repository call is itself a data
      fact, in the controller. A controller that calls a `@Service` bean in another file does
      not reach that service's effects; they count for the unit, not for the route. Following
      them needs field types, which a static name match cannot give safely.
11. **Kotlin grammar: `tree-sitter-kotlin-sg` 0.4.1 (MIT).** `tree-sitter-kotlin-ng` parses
    `@RequestMapping("/x") class C` as an expression followed by a separate class, which loses
    the class prefix. `tree-sitter-kotlin` 0.3.8 requires tree-sitter below 0.23. The
    `-sg` fork attaches annotations to the class and works with tree-sitter 0.26.
12. **Gradle units are named by `rootProject.name`** in `settings.gradle(.kts)`, as Maven units
    are named by `artifactId`.
13. **Kubernetes: workloads only, merged by name.**
    - Deployments, StatefulSets, DaemonSets, Jobs, CronJobs, ReplicaSets and Pods give a unit
      (or a component, for a known image such as `postgres`), plus their image, container ports
      and env.
    - A workload with the name of an existing unit or component (a compose service, a package)
      is merged into it, so a service deployed with both compose and Kubernetes is drawn once.
      Workloads are not merged by image: an api and its worker often run one image with
      different arguments, and stay two units.
    - Env hosts resolve to workloads of that name. Kubernetes Services are not read, so a host
      that is a Service name differing from its workload is not resolved.
    - Helm templates (any file containing `{{`) are skipped, never rendered. Nothing runs
      `helm` or `kubectl`.
14. **Terraform: line-based, components only.**
    - `resource "<type>" "<name>"` lines for managed datastores, caches and queues on AWS,
      Google Cloud and Azure. For RDS, Cloud SQL, ElastiCache and Amazon MQ, the `engine` or
      `database_version` line inside the block gives the technology.
    - SPEC lists no HCL parser among the infer crate's dependencies, so this is a line scan, not
      a parse. Terraform is never run.
    - A resource is evidence for a component of that technology (merged with one found
      elsewhere), but it is never linked to a unit: infrastructure says what exists, not who
      uses it. Compute resources (Lambda, ECS, Cloud Run) are not read.
15. **`EXTRACTOR_VERSION` is 3.** New fixtures: `go-echo` (Echo, SQL, Redis, a gRPC dial),
    `go-grpc` (a registered gRPC service on MongoDB), `kotlin-spring`, and `compose-k8s`
    (compose, Kubernetes, Terraform and a skipped Helm chart describing the same services).
    Workflow snapshots were added for `go-echo`, `go-gin`, `go-grpc`, `java-spring` and
    `kotlin-spring`.
16. **A route's handler is linked even when the routes file does nothing else.** Before, a file
    with routes but no effects of its own (a Go `main.go`, a Django `urls.py`, an Express
    `index.ts` that only wires handlers) never got its route-to-handler links. Now it does, so
    the `python-django`, `ts-fullstack` (login) and `go-gin` snapshots gained the edges they
    were missing.
17. **`codeviz_render` takes `(path, diagram)` as in SPEC.** `kind` is optional and defaults to
    the diagram's own `kind`. If both are given and differ, the result is `invalid`.
18. **If the question form cannot be built as an MCP elicitation schema, the tool returns
    `needs_input`** instead of failing, so `codeviz_answer` still works.
19. **Ollama is still auto-detected under MCP.** With no API key, a reachable Ollama at
    `OLLAMA_HOST` is used before host mode, as on the CLI. Pass `provider: "host"` or
    `provider: "none"` to skip it.
20. **A gRPC dial to a host that is no unit of the repo is not drawn**, the same rule as HTTP
    calls: a bare host with no dot that matches no unit names no known service or vendor. In
    `go-echo` the dial to `inventory:50051` is dropped for that reason (the inventory service
    is another repo, `go-grpc`); in a repo that has an `inventory` unit it becomes a link.

## Phase 6

1. **Stable re-runs: what is kept.** Before writing, the output file is read back.
   - A box (node or container) whose drawn position or size differs from the
     `codeviz_auto_pos`/`codeviz_auto_size` written last time was moved by the user and keeps its
     geometry, if it is still in the same container. `codeviz_auto_size` is new: SPEC only names
     `codeviz_auto_pos`, but without it a resize would be lost. Containers now carry both too.
   - Boxes the user did not touch take their place in the fresh layout (SPEC's rule), so an
     unchanged repo gives byte-identical output. Moving a box back exactly to codeviz's place
     hands it back to the layout.
   - The attributes always record codeviz's own placement, never the kept one, so a moved box
     stays kept on every later run.
   - "Placed next to its nearest existing neighbour": a new box with an edge to a moved box in the
     same container goes to its right. Then boxes that overlap a kept one move down, in diagram
     order, and containers grow to hold their boxes. With nothing moved, none of this runs.
     The box placed beside a moved one records its fresh-layout place in `codeviz_auto_pos`, so
     on the next run it counts as moved and stays put; it does not jump back once its neighbour
     is no longer new.
   - An edge whose ends did not change keeps its `<mxGeometry>` if the user bent it (see
     "After phase 6", item 3).
   - Cells the user added (anything whose `id` is not its `codeviz_id`, including a copy of a
     codeviz box) and pages the user added are copied through as written. Labels and styles of
     codeviz's own cells are regenerated; `[names]` in `codeviz.toml` is the way to rename.
   - The legend page is regenerated.
2. **Removed since last run.** Cells no longer drawn move to a layer with that name,
   `visible="0"`, placed where they were on the page. The layer is written only when it has
   something, and its cells carry over to later runs until their id comes back. Removed edges
   whose ends are gone are dropped, so the file always passes the reference check. The legend
   says how many boxes are on the layer.
3. **Reading files draw.io saved.** Attribute order, extra attributes, `UserObject`, missing zero
   coordinates, fractional positions (rounded) and compressed pages (base64 + deflate + URL
   encoding; `base64` and `flate2` were added to `codeviz-drawio`) are handled. A file that
   cannot be read as a diagram is copied to `<file>.bak` and replaced, with a warning.
4. **Where it lives.** The reader is `codeviz-drawio::previous` (behind `Renderer::read_previous`),
   the merge is `codeviz-layout::stable` (behind `Layouter::stabilize`), and `pipeline::finish`
   calls both. So the CLI, `codeviz answer`, the MCP tools and `codeviz_render` all get it. Both
   trait methods have defaults that keep nothing.
5. **`--format drawio,svg,png`** runs `drawio -x -f <fmt> -o <out>.<fmt> <in>.drawio` once per
   image format, after the `.drawio` is written, with output captured (never on stdout). A
   missing app or a failed export is a warning and exit 0. The exported paths are in the result
   as `exports`. `CODEVIZ_DRAWIO` points at the binary (also used by the tests, with a stand-in
   script). The finder moved from the CLI to `codeviz-mcp::export` so the server can use it.
   `codeviz answer` takes `--format` too. Each export is stopped after 120 seconds and reported
   as a failed export, so a hung draw.io (no display, a modal dialog) cannot hang the run.
6. **MCP SVG preview.** When the draw.io app is found, tool results that draw a diagram add a
   `resource_link` (`image/svg+xml`, a `file://` URI) to an SVG written under the cache
   directory (`.codeviz/preview/`), not next to the diagram, so agents do not add files the user
   did not ask for. The path is also in the result as `preview`.
7. **`--json`, `--non-interactive`, the insta snapshot suite and the XML round-trip check** were
   built in earlier phases; this phase adds the re-run tests (`tests/rerun.rs`) and the export
   tests (`tests/export.rs`). Every snapshot changed only by the new `codeviz_auto_*` attributes.
8. **Docs and wrappers.** `README.md` (install from source; Claude Code, Codex and generic MCP
   config; host mode; re-run rules; config; coverage), `.claude/commands/system-diagram.md` and
   `workflow-diagram.md`, and `AGENTS.md`, which holds the snippet for Codex users to copy into
   their own repo's `AGENTS.md`. The slash commands fall back to the CLI when the MCP server is
   not installed.
9. **Releases: `dist-workspace.toml` (cargo-dist 0.34.0)**, generated by `dist init`: macOS
   arm64/x64, Linux x64/arm64/musl and Windows x64, shell and PowerShell installers and a
   Homebrew formula, built with a `dist` profile (release, thin LTO). Not done, because they need
   things only the owner can supply: the `repository` URL (there is no git remote), the
   Homebrew tap, and so `.github/workflows/release.yml`, which `dist generate` writes once the
   URL is set. `dist generate` and `dist plan --tag v0.1.0` were run on a scratch copy with a
   placeholder URL and listed all six archives and the three installers. The npm wrapper is one
   installer away (`installers = [..., "npm"]`) but needs an npm package name and token.

## After phase 6: layout fix (arrows through boxes)

Opening a generated diagram in draw.io showed arrows running through boxes, stacked on one line,
and labels covering boxes. Boxes were placed correctly; the arrows were not routed at all.

1. **codeviz routes the edges (changes SPEC, which leaves routing to draw.io).** draw.io's
   orthogonal connector takes the shortest elbow between two boxes and goes straight through
   anything between them. `codeviz-layout::route` now routes every edge: it leaves the source by
   the side facing the target, ends sharing a side are spread along it in the order of their far
   ends (so they do not cross at the box), and the path between is an A* search over lanes (lines
   16 px outside every box and container, the middles of gaps, a ring around the diagram) with
   costs for length, bends (48) and running along a lane another edge already uses. Boxes
   (with 8 px clearance) and container title bars are obstacles, and no lane runs within 12 px
   along a container border. An end alone on its side lines up with the other end, so neighbours
   connect straight. Shapes that do not fill their box (clouds, ellipses, actors, rhombi) and the
   rounded caps of cylinders take edges only at the middle of the side. The route is written as
   `exitX/exitY/entryX/entryY` in the style (with `exitPerimeter=0` where the box edge is the
   shape's edge) and the turning points as waypoints, every two consecutive points sharing an x or
   a y, so draw.io has nothing left to choose. Integer arithmetic and fixed tie-breaks keep it
   deterministic. An edge with no free path, or a diagram whose lane grid exceeds a million
   points, is left to draw.io as before. Workflows are routed the same way, flowing top to bottom.
   Routing runs after `stabilize` (new `Layouter::route`), so it also avoids boxes the user moved.
2. **Columns follow the edges.** A node's kind gives its earliest column (actor, frontend,
   gateway, service, job/queue, store, external), and an edge into it pushes it right of its
   source. Kind alone put the web app left of the nginx gateway that serves it. Edges out of
   databases, caches and external APIs do not push (a webhook should not drag its receiver past
   the stores). Cycles are cut at back edges found depth-first in (kind column, id) order.
3. **Re-runs and routes.** Each edge records the waypoints codeviz wrote in `codeviz_auto_route`
   (another new attribute). On a re-run an edge whose waypoints differ from that record was bent
   by the user: its geometry is kept and its ends are left to draw.io. Any other edge, including
   every edge of a file written before this change, gets a fresh route, so a moved box's arrows
   are re-routed and old files upgrade (a re-run of an old file gives the same bytes as a fresh
   run).
4. **Labels.** Edge labels get `labelBackgroundColor=default` (readable over lines in light and
   dark mode). Each label goes to the middle of a horizontal segment long enough to hold it, else
   the longest segment, skipping spots that would cover a box or an earlier label (estimated at
   7 px a character, kept 4 px from boxes); its place is written as the geometry's relative `x`.
   The gap between two neighbouring columns of a system diagram widens to fit the labels of the
   edges between them (workflow rows do not). Containers got 32 px of padding (was 24) so lanes
   inside them stay clear of the border. A label the user dragged along an arrow is reset on a
   re-run unless the arrow was bent too (before, any edge with unchanged ends kept its whole
   geometry); keeping it would need its own record, like `codeviz_auto_route`.
5. **Checked by tests, not by draw.io.** Every system and workflow fixture is read back from the
   file and every edge path is checked to be orthogonal and clear of every box (a mutation that
   ignored obstacles fails it). Rendering was checked with codeviz's own SVG preview of the
   routes, not with draw.io, which is not installed here. A user style override that changes a
   node's shape (say a cloud into a rectangle) keeps the anchor rules of the built-in shape.
   Every label is also read back at its written position and checked clear of every box.
6. **Known limits.** Several arrows into the top or bottom of a cylinder (database, cache) meet
   at its middle, because the cap is curved. Boxes the user added in draw.io are not avoided.
   Diagrams are wider than before (columns follow edges, gaps fit labels). Routing a synthetic
   150-box, 300-edge diagram took about 1.5 s in a release build; above the grid cap edges fall
   back to draw.io's router without a warning.
