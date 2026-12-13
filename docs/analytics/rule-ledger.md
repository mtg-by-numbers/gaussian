# Analytics: the rule ledger

A rule id follows only when a passing scenario cites it and a deliberately wrong engine fails
that scenario ([16](../hld/16-scenarios.md)). The trend of the ids that follow is on
[analytics](../analytics.md#trends).

## Rule ledger

The rule ids by status and CR section, and the burndown of the open ids (partial and not-impl) by day,
are on [Where the ledger stands](../compliance.md#where-the-ledger-stands): one page, one source, so
that two pages never show different numbers.

---

*Provenance.* Measured at `56138f5e70` on 2026-12-01 11:03. Counters and tools: counts from gx-ledger, the card census test and the review reports at that commit; instruction counts copied from the bench baseline measured at `921ff6e8f4`. Every number on this page with its source file, row and counter: [`bench-manifest.json`](../hld/spec/bench-manifest.json). Re-make it: `python3 -I tools/analytics/analytics.py snapshot`.
