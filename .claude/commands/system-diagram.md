---
description: Draw this repo's architecture as an editable draw.io diagram (codeviz)
argument-hint: "[focus: a service, folder or domain]"
---
Draw the system (architecture) diagram of this repository with the codeviz MCP tools.

1. Call `codeviz_system` with `path` set to the absolute path of the repository root. If the user gave a focus, pass it as `focus`: $ARGUMENTS
2. If the result has `status: "needs_input"`, ask the user each question in `questions` (show the options and say which is the default), then call `codeviz_answer` with the `run_id` and the answers by question id. Do not guess answers yourself.
3. If `warnings` say no model API key was found (facts-only diagram) and the user wants a richer diagram, use host mode: call `codeviz_extract` with the same `path` and `kind: "system"`, follow its `instructions`, write the Graph IR JSON (reuse the ids in `draft`, and give every edge `evidence` from the facts or mark it inferred), then call `codeviz_render` with `path` and `diagram`. If it returns `status: "invalid"`, fix the listed errors and call it again.
4. Report the output file, the node and edge counts, how many edges are inferred, and the assumptions. Do not paste the XML.

If the codeviz MCP server is not available, run `codeviz system . --non-interactive --no-open --json` in the shell instead and report from its JSON.
