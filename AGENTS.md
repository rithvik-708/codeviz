<!-- codeviz: copy the section below into your repository's AGENTS.md (Codex and other agents read it). -->

## Diagrams (codeviz)

This repo can be drawn as editable draw.io diagrams with the `codeviz` MCP server (`codeviz mcp`). Use it when the user asks for an architecture, system-design, component, data-flow or user-flow diagram, or wants to see how the services, stores and APIs fit together.

- Architecture of the whole repo or one part: `codeviz_system` (`path` = repo root, optional `focus`).
- One user journey (screens, UI actions, API calls, what they reach): `codeviz_workflow` (`path`, optional `flow`). Without `flow` it may return the candidate flows as a question.
- `status: "needs_input"`: ask the user the `questions` (with their options), then call `codeviz_answer` with the `run_id` and the answers by question id. Never invent answers.
- What the tool detected, without drawing: `codeviz_inspect`.
- No API key is needed: you are the model. Don't pass `provider`. A `done` result is a draft from static analysis plus `host` (facts with file:line, instructions, the draft, the Graph IR schema). Write the Graph IR from it (reuse the draft's ids; every edge needs evidence from the facts or is marked inferred) and pass it to `codeviz_render`. Fix and resend if it returns `status: "invalid"`. Don't fall back to the `codeviz` CLI: it can't use your reasoning.
- Report the output path, counts and assumptions; never write or edit the `.drawio` XML yourself. Re-running keeps boxes the user moved and anything they added in draw.io.
