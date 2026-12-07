# CR <group> <Title>

<!-- Template for docs/rules/<group>-<slug>.md. Small adjacent groups may share one doc
named <first>-<last>-<slug>.md. Model: docs/rules/120-damage.md. Lead = where these rules
live in gaussian, in one or two sentences, with links to the core topics that hold the
mechanism. Terms from docs/glossary.md only. -->

## Mechanism

<!-- Only when this group has a mechanism no core topic draws. A diagram first, then a
facet table (read, written) and the cost per transition. Omit the section otherwise. -->

## Rule map

Reference status is the reference engine's status for the rule (informational only; never read by the ledger and not for gaussian's notes); this engine's own status is in the CR ledger ([Compliance](../compliance.md)). A count of those statuses on the page (the gorge row, a figure's alt text and title) is never typed: it equals the count over the rule map, and `tools/site/rule_status.py --check` (run by `tools/spike/check.py`) fails a page where it does not.

<!-- Every CR id of the group exactly once: a row per id or per range (601.2a-601.2c).
Home = a module from docs/hld/00-overview.md#module-map. Mechanism = one glossary
mechanism. Reference status = the reference engine's status, with the note's point (tools/spike/refs.py). -->

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|

## How the reference engines do it

<!-- A chart when numbers compare; a verdict table always. Verdicts: correct, partial,
wrong, absent, not established. Evidence = a pinned link plus what the code does. -->

| Engine | Where | Verdict | Evidence |
|---|---|---|---|

## Scenarios

| Scenario | Proves |
|---|---|

<!-- New terms go to docs/glossary.md, one row each; a rules doc has no glossary section. -->
