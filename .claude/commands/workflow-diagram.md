---
description: Draw one user flow of this repo (screens, actions, API calls, stores) as a draw.io swimlane diagram (codeviz)
argument-hint: "[flow name or entry path, e.g. checkout or /orders]"
---
Draw a workflow diagram of one user journey in this repository with the codeviz MCP tools.

1. Call `codeviz_workflow` with `path` set to the absolute path of the repository root. If the user named a flow, pass it as `flow`: $ARGUMENTS
2. If the result has `status: "needs_input"`, the first question is usually which flow to draw: show the user the candidate flows (`questions[].options`) and ask. Then call `codeviz_answer` with the `run_id` and the answers by question id. Do not pick a flow for the user unless they named one.
3. If `warnings` say no model API key was found and the user wants a richer diagram, use host mode: `codeviz_extract` with `kind: "workflow"` and the same `flow`, follow its `instructions` to write the Graph IR (reuse the `draft` ids, cite evidence on every edge or mark it inferred), then `codeviz_render` with `path`, `diagram` and `flow`. Fix and retry if it returns `status: "invalid"`.
4. Report the output file, the flow drawn, the other flows available (`flows`), the counts and the assumptions. Do not paste the XML.

If the codeviz MCP server is not available, run `codeviz workflow . --flow <name> --non-interactive --no-open --json` in the shell instead (without `--flow` it lists the flows).
