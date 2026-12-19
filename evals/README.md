# Evals

Not built yet. The plan from SPEC: an eval corpus of about 12 open-source repos, each with a
hand-written `expected.yaml` listing components, stores, external services and flows, scored on
component recall, edge precision, questions asked, wall time and tokens/cost. A prompt or model
change must not lower recall or precision by more than 2 points.

What exists today: per-framework fixtures under `tests/fixtures/` with snapshot tests, and
recorded model responses under `crates/codeviz-cli/tests/llm/` that `cargo test` replays.
