---
description: Draw this repo's architecture as an editable draw.io diagram (codeviz)
argument-hint: "[focus: a service, folder or domain]"
---
Draw the system (architecture) diagram of this repository with the codeviz MCP tools. No API key is involved: you are the model that writes the diagram.

1. Call `codeviz_system` with `path` set to the absolute path of the repository root. Do not pass `provider`. If the user gave a focus, pass it as `focus`: $ARGUMENTS
2. If the result has `status: "needs_input"`, ask the user each question in `questions` (show the options and say which is the default), then call `codeviz_answer` with the `run_id` and the answers by question id. Do not guess answers yourself.
3. The `done` result is a draft from static analysis, and its `host` field holds what you need to finish it. Follow `host.instructions`: write the Graph IR JSON matching `host.schema` from the facts in `host.context`, reusing the ids in `host.draft`. Name and group the parts well, and add what the draft misses (for example services reached through config tables). Give every edge `evidence` from the facts, or mark it inferred. Then call `codeviz_render` with `path` and `diagram`. If it returns `status: "invalid"`, fix the listed errors and call it again.
4. Report the output file, the node and edge counts, how many edges are inferred, and the assumptions. Do not paste the XML.

If no `codeviz_*` tools are available, look for them first (they may load on demand). If they are still missing, do not fall back to the `codeviz` CLI: tell the user to run `claude mcp add -s user codeviz -- codeviz mcp` and start a new session.
