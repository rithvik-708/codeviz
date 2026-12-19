# Evals

The eval corpus (about 12 open-source repos, each with a hand-written `expected.yaml` listing
components, stores, external services and flows) arrives with LLM synthesis in phase 3. Metrics:
component recall, edge precision, questions asked, wall time and tokens/cost. A prompt or model
change must not lower recall or precision by more than 2 points.
