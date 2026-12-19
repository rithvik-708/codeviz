---
description: Draw one user flow of this repo (screens, actions, API calls, stores) as a draw.io swimlane diagram (codeviz)
argument-hint: "[flow name or entry path, e.g. checkout or /orders]"
---
Draw a workflow diagram of one user journey in this repository with the codeviz MCP tools. No API key is involved: you are the model that writes the diagram.

1. Call `codeviz_workflow` with `path` set to the absolute path of the repository root. Do not pass `provider`. If the user named a flow, pass it as `flow`: $ARGUMENTS
2. If the result has `status: "needs_input"`, the first question is usually which flow to draw: show the user the candidate flows (`questions[].options`) and ask. Then call `codeviz_answer` with the `run_id` and the answers by question id. Do not pick a flow for the user unless they named one.
3. The `done` result is a draft from static analysis, and its `host` field holds what you need to finish it. Follow `host.instructions` to write the Graph IR matching `host.schema` from `host.context` (reuse the `host.draft` ids, cite evidence on every edge or mark it inferred), then call `codeviz_render` with `path`, `diagram` and `flow`. Fix and retry if it returns `status: "invalid"`.
4. Report the output file, the flow drawn, the other flows available (`host.flows`), the counts and the assumptions. Do not paste the XML.

If no `codeviz_*` tools are available, look for them first (they may load on demand). If they are still missing, do not fall back to the `codeviz` CLI: tell the user to run `claude mcp add -s user codeviz -- codeviz mcp` and start a new session.
