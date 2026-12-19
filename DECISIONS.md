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
