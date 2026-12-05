---
name: publish-round
description: Bring the published state up to main on a fixed cadence - roadmap, analytics snapshot and benchmark findings, built from the optimised release build and tagged by commit, with every changed page screenshot and looked at. Use when the orchestrator's publish timer fires or after a batch of merges.
---

# Publish round

A round is one docs-only worker on a fresh worktree of main. It updates what the site publishes, never the baseline, and lands like any other change.

```mermaid
flowchart LR
  P["pub-prep.sh"] --> W["worker: round"]
  W --> R["roadmap"]
  W --> A["analytics row"]
  W --> B["bench findings"]:::key
  R & A & B --> S{"site builds,<br/>shots look right?"}
  S -->|yes| L["landing train"]
  L --> D["pub-prep.sh --done"]
```

## Steps

| Who | Step |
|---|---|
| orchestrator | `tools/orch/pub-prep.sh` (first time: `--since <ISO time>`): makes `pub-HHMM` on main, writes `$ORCH_STATE/pub/merged.txt` (number, merge time, title), `commit`, `next` |
| orchestrator | if `merged.txt` is empty and nothing would change, skip the round and remove the worktree |
| worker | fill [brief-docs](../worker-briefs/templates/brief-docs.md) with the round's goal: roadmap from what merged, the analytics row is the `pins` workflow's, so check its pull request rather than running `snapshot`, the bench compared with the baseline |
| orchestrator | look at the worker's screenshots, then land it with the train |
| orchestrator | after it merges: `tools/orch/pub-prep.sh --done` (moves `next` to `last`) |

## The worker's rules

- Roadmap: never edited to catch up with merges; the site builds it from its sources and from merged pull requests that name a row (`docs/roadmap.md`, "Keeping it current"). Edit `docs/roadmap.json` only to change the plan (a row, an estimate, a gate); regenerate with `python3 tools/site/roadmap.py`; `--check` passes.
- Analytics: the `pins` workflow writes the snapshot row after every merge; confirm its pull request is not stale, and `python3 tools/analytics/analytics.py --check` passes.
- Bench: build and run the optimised release profile (`python3 tools/bench/regress.py`; for the full suite `python3 tools/bench/run.py --compare docs/hld/spec/bench-baseline.json`). Write the comparison (every gated row: baseline, now, percent) to the orchestrator's `pub/bench-<commit>.md`; any row over the gate's tolerance first, with the merged pull request most likely responsible and why. Never edit the baseline or anything generated from it.
- Generated pages are fixed in their generator, never by hand: `python3 tools/bench/page.py --check` must pass.
- Every changed page: build the site and look at a screenshot ([docs-pages](../docs-pages/SKILL.md)).
- Numbers are tagged by commit and come from the optimised build only.

## When a round goes wrong

| Seen | Do |
|---|---|
| main regenerated the same files while the round ran | drop the round; the next one starts from new main (`pub/last` not advanced) |
| a chart label is clipped or a table opens over the fold limit | fix it in the generator, not the page |
| a bench row is over tolerance | it is an alarm for the orchestrator's tick, not something the round fixes |
