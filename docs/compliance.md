# Compliance

How gaussian proves that it follows the Comprehensive Rules, one rule id at a time, and how
it will be checked against other engines. The counts below are generated from the newest
measures row on every site build.

<!-- compliance:tiles -->

## How a rule is proved

![How a rule is proved: a CR id has one home, a scenario cites it, the scenario passes, and its mutant fails it; the rule then follows. A scenario that fails is partial, and a mutant that does not fail it leaves the rule not proven](img/compliance-how-a-rule-is-proved.svg)

1. **One home.** Every CR id at the pin has exactly one row in one rules doc's rule map,
   naming the module that implements it. The rule groups are in the menu, by CR section;
   `tools/spike/check.py` fails a missing or doubled home.
2. **Scenarios.** A scenario is a small game in a text file: a setup, the actions, a tape of
   random results and the expected outcome. It cites the CR ids it proves
   ([Scenarios](hld/16-scenarios.md)).
3. **Mutants.** A mutant is a deliberately wrong engine for one rule. A passing scenario
   counts for an id only when a mutant that breaks that id makes it fail; a pass that no
   wrong engine can break proves nothing.
4. **The CR ledger.** One status per id, computed from the results and never written by
   hand. The gate's scenario corpus test fails when a claimed rule does not fail on its
   mutant.

### Statuses

| Status | Means |
|---|---|
| follows | a passing scenario cites the id, none fails, a mutant proves the pass, and a multiplayer id has a four-seat pass |
| partial | passing and failing scenarios cite it, or a multiplayer id still lacks its four-seat pass |
| not-impl | no proving scenario yet |
| n/a | a definition: nothing to run |
| deferred | its rule group has a landing plan in reserved capacity ([Deferred rules](hld/15-everything-in.md)) |

## Where the ledger stands

Rule ids by CR section and status. The 7xx section, the keyword and card-layout rules, is the
largest; most of 8xx and 9xx, the multiplayer and casual variants, is deferred.

<!-- compliance:chart -->

The history, one row per merge, is on [Measures over time](analytics.md).

## Comparing with other engines

A rule that follows in gaussian is still gaussian's reading of it. Comparing with other
engines tests the reading: every engine plays the same game from the same **state blob**,
and the first place they disagree names the rule to look at
([State blob](hld/12-state-blob.md)).

![Comparing engines in lockstep: every engine plays the same actions with the same random results from blob 0; while the blob hashes agree it goes on, and on the first disagreement it diffs by facet and re-runs from the blob before](img/compliance-lockstep.svg)

| Part | State |
|---|---|
| state blob: canonical order, codec, diff by facet, redaction to a seat (`gx-blob`) | built |
| replay of a game from its start and its log, with a chain hash (`gx-log`) | built |
| exporters for Forge, XMage, phase.rs and gorge, the differ and the lockstep harness (`gx-oracle`: `forge`, `xmage`, `phase`, `gorge`, `differ`, `harness`) | built |
| certification: a result counts as A when two engines outside gaussian's lineage agree with it | planned |

Cross-engine state comparison on the [roadmap](roadmap.md)<!-- roadmap:Cross-engine state comparison -->.
