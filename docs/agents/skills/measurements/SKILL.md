---
name: measurements
description: Take and read gaussian's numbers - the instruction-count bench and its regression gate against the committed baseline (tolerance, who may refresh it), the card census and its floors, the rule ledger (follows, scenarios, mutants), the per-commit analytics rows, and the cost clause every fix carries. Use whenever a brief, handoff, pull request or page needs a number, and when a bench row moves.
---

# Measurements

Every number here is read from a file or a tool at the moment it is needed: this page holds commands, not values. A number quoted in a handoff, pull request or page names the commit and the build it came from.

![Where numbers come from: bench rows are checked by regress.py against the baseline; the census floors and the ledger join them in one analytics row, which the site pages read.](../../img/skill-measurements.svg)

<!-- main-table -->
<details>
<summary>Full numbers: measurements table, 8 rows</summary>

| Measure | Command | Source of truth |
|---|---|---|
| gated bench rows vs the baseline | `python3 tools/bench/regress.py` | `docs/hld/spec/bench-baseline.json`, plus `tools/bench/gate-rows.json` |
| any bench rows, compared | `python3 tools/bench/run.py --only ROW@SEATS,... --compare docs/hld/spec/bench-baseline.json` | the run's JSON (`--out FILE`) |
| the gate's mode, tolerance and rows | `python3 -c 'import json; g = json.load(open("docs/hld/spec/bench-baseline.json"))["gate"]; print(g["mode"], g["tolerance_pct"], g["rows"])'` | the baseline's `gate` object; a row may carry its own `tolerance_pct` |
| census: cards that lower and compile | `cargo test -p gx-compile --test tests -- --exact census::census_ratchet --nocapture` | `crates/gx-compile/tests/census.counts` |
| rule ledger: ids that follow | `cargo run -q -p gx-scenario --bin gx-ledger` | `.spike/ledger.tsv` (generated, never committed) |
| which stage refuses a card; what a new release changes | `cargo run -q -p gx-front --bin gx-census -- --release $R --out $O && python3 -I tools/cards/origin.py --release $R --verdicts $O/verdicts.tsv --compiled crates/gx-compile/tests/census.ids` (`$R` the pinned release in `.cards/oracle-grammar/`; add `--prev-release OLD --prev-verdicts OLD_VERDICTS [--ids-out DIR]` for the diff, `--set CODE` for one set, `--json` for a record) | the funnel's last three lines equal `crates/gx-compile/tests/census.counts` |
| what stops each card of one set, in the pool or not (a set in preview is in no pool) | `tools/cards/setq.sh $R nau,nac [--prev OLD] [--verdicts $O/verdicts.tsv]` (`$R` a release of the pinned schema version; the codes are the set's) | none: `X of Y supported`, then each unsupported card's stage and reasons by Oracle id |
| analytics row for this commit | `python3 -I tools/analytics/analytics.py snapshot` | `docs/hld/spec/analytics.json` holds committed rows up to 2026-12-01; since then the `pages` workflow measures a row each time it publishes and does not commit it; `--check` in the gate |
| stream and store hashes | `cargo test -p gx-bench --test tests stream_hash::` checks the pins; the pins workflow re-pins the file after an intended change to the event stream (`GX_STREAM_PIN=1` writes it); a feature pull request never edits it | the pins in `crates/gx-bench/tests/stream_hash.pins` |

</details>

## The bench

Counts are instructions per unit under Callgrind on the optimised release profile (`perf stat` is a fallback; results from two backends are never compared). A row is `bench@seats`. What each row holds steady is listed in `docs/hld/14-speed-alloc.md` ("Regression gate"); the gated list is whatever the baseline and `gate-rows.json` name today.

| Rule | Detail |
|---|---|
| one-sided | a row over its tolerance fails the gate; a cheaper row passes and needs no edit |
| measure on one machine | before and after on the same machine and worktree; quote both numbers |
| the baseline is the owner's | `python3 tools/bench/regress.py --refresh` writes a new one; it goes in its own pull request, opened and not queued, for the owner to approve |
| report mode | `gate.mode = "report"` prints the table and passes; `enforce` fails |
| rows that cannot run | a row needing card data prints `not run` locally (run `tools/cards/fetch.sh`) and fails under CI |

**Whole Commander games.** The `cmdr_*` rows replay whole games of pinned Commander lists (most are preconstructed decks with some cards replaced by stand-ins): read them as instructions per decision, and only between builds that played the same game ([commander-perf-pass](../commander-perf-pass/SKILL.md)).

**Finding a regression.** Measure main's tip; if a gated row is over, make one detached worktree and run `python3 tools/bench/regress.py` at each merge since the last clean measurement, oldest first. The first commit over tolerance is the cause; its handoff's cost section says what it expected. Fix forward with a perf brief, or revert if the cause is unclear.

## The census

The front end lowers every pool card of the pinned card release and compiles what it can. `census.counts` pins the counts as floors: lowered and compiled may only rise; a compiled card whose IR holds a member no lowering read fails the census, listed by Oracle id with its paths, with no ceiling (#6229), so `unread` is always 0. A branch that raises them never re-pins: the `pins` workflow raises the floors on main after merges, and the gate fails a feature that edits `census.*` (`tools/ci/pins.py`). Quote the before and after counts the test prints in the pull request; the top refusing kinds it prints rank the next front-end work. Without the card data the test skips and says so: that is not a pass.

**Which stage refuses a card.** `tools/cards/origin.py` reads the release and the census's `verdicts.tsv` (no engine code runs) and prints the funnel (population, pool, refused, lowered, compiled), the refused pool cards by the origin of each refusal word (`grammar`, `generic`, `layout`, `kind`, `shape`, `engine`: counted as cards with a word of it, cards with only it, cards with exactly one word) and the top words of each origin. With an older release it also prints what changed: cards that lowered before and now refuse (`lost`), cards whose reading changed and that lowered both times (`changed`: review whether the meaning moved), and cards that lower now and did not (`gained`). Card names are never printed. Its prefixes are checked against the front end's strings by `tools/cards/test_origin.py`.

**A set in preview.** Its cards are legal in no format until the set releases, so the pool leaves them out and no census counts them. `tools/cards/setq.sh RELEASE CODES` names them as the pool of one run (`cards --ids`, the producer real games use) and prints `X of Y supported` and, for each of the others, the stage that stops it (`lower`, `compile`) with its reasons; `--verdicts` adds how many pool cards each reason is on, which ranks the work, and `--prev` lists the ids an older release did not have. A release of a newer schema than the pin is refused with the pin move it needs (exit 3), its ids still listed. The diff of two releases compares readings without their `schema_version` stamp.

## The ledger

A rule id `follows` only when a passing scenario cites it, none fails, a four-seat pass exists where the id is multiplayer-sensitive, and **a mutant (a deliberately wrong engine) fails that scenario** (`docs/hld/16-scenarios.md`, "Decisions"). A scenario that passes on a wrong engine shows nothing. Every handoff reports `follows` before and after; a change that builds a rule without a scenario and a mutant leaves it at `not-impl`.

## Analytics

`docs/hld/19-analytics.md` defines one row per merge: ledger by status and section, scenarios, mutants, census counts and top kinds, bench rows against the baseline, findings by severity. `snapshot` measures the tree and writes the row, the page and its charts; `backfill --git-log main` rebuilds history from tracked sources. The `pages` workflow runs `snapshot` when it publishes the site and commits nothing, so the committed page stops at 2026-12-01; no feature pull request or publish round writes the row (`tools/ci/pins.py` refuses it). Run `snapshot` by hand only to look at a number, and do not commit the result.

## Published numbers

Only from the optimised release build, tagged with the commit (`git rev-parse --short HEAD`) and the backend. Re-audit every page that quotes a number when fresh data lands. Generated pages change through their generator (`tools/bench/page.py`, `tools/analytics/analytics.py`, `tools/site/roadmap.py`), never by hand.

## The cost clause

Fixes add cost. Every fix brief and every handoff says, for each path added per event, per decision or per slot: what it costs on the common path, why it is zero when the feature is absent (a count or flag kept by the fold that changes it, never a scan), and the before and after of the brief's rows. A fix that adds more than the gate's tolerance (read it with the command above) must say how the cost is recovered structurally, even if it does not build that. Every review and audit carries the longer clause in [wave-end](../wave-end/SKILL.md).
