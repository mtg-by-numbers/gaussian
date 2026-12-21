---
name: confidence-audit
description: Measure how much we know the engine plays the rules right, and what raises that most per unit of work - map every evidence source (ledger, templates, offers, audit, census, lockstep with partner B, line coverage, report job) with its command, what it proves and its blind spot; classify the bug history by finder, layer and the check that missed it; rank generic oracles by historical bugs caught per cost; file the winners as issues. Use for "how confident are we", "what should we test next", a monthly rerun, or before choosing the next proof investment.
---

# Confidence audit

Two halves answer one question. The **evidence map** measures every source that says the engine is right and what each cannot see. The **bug history** asks which check would have caught each past bug first. They meet in one ranked list of investments, each filed as an issue. Rerun both monthly with the same categories so the tallies compare.

![The confidence audit: the evidence map measures each source and its blind spot, the bug history classifies past bugs by finder and missed check; both join by rules area into a ranking by bugs caught per cost, which becomes issues. A skipped or empty run is never evidence.](../../img/skill-confidence-audit.svg)

<!-- main-table -->
| Step | Done when | Time |
|---|---|---|
| 1. Set up | a detached worktree at `origin/main`, card data linked, scratch folder outside the tree | 2 min |
| 2. Build | release templates, offers and audit; a **debug** ledger | 12 min |
| 3. Evidence map | every source in the table below has a number, its command and how it runs | 15 min |
| 4. Bug history | every `bug` issue of the window has finder, layer, symptom and missed check | 2 h, mostly the hand pass |
| 5. Rank | blind spots joined by rules area; oracles ranked by bugs caught per cost; one prototype measured | 45 min |
| 6. File | each investment is an issue with area, milestone, `### PR split` and one status label | 20 min |

## 1. Set up

```sh
git fetch -q origin main
git worktree add .worktrees/conf-MMDD origin/main --detach
cd .worktrees/conf-MMDD
export GX_ORACLE_DIR=<the cached release crates/gx-front/src/ogram.rs pins>
ln -sfn "$GX_ORACLE_DIR" .cards/oracle-grammar
D=<scratch dir outside the worktree, on disk>; mkdir -p "$D"
gh api rate_limit --jq '.resources.graphql'   # the whole audit stays under 400 calls
```

Reuse a cached release; run `tools/cards/fetch.sh` only when none is cached. Without card data the card tests, `offers`, `audit` and `gx-template` skip and say so: **a skip is not a pass**. Keep every output in `$D`; `/tmp` is RAM on the build boxes. Run one heavy command at a time at low priority (`CARGO_BUILD_JOBS=4 nice -n 15`).

## 2. Build

```sh
cargo build --release -p gx-scenario --bins -p gx-front --bin gx-census
cargo build --release -p gx-bench --bin offers --bin audit
cargo build -p gx-scenario --bin gx-ledger      # debug: see the pitfall
```

**The ledger needs a debug build.** `gx_state::mutant::LIVE` is `cfg!(debug_assertions)`, so a release build compiles every engine point out and a release `gx-ledger` exits 2 in every mode that runs mutants. `gx-template --kills` needs debug too; the rest of `gx-template` runs in release.

## 3. The evidence map

For each source write five things: what it proves, what it cannot prove, the number now (with the command), how it runs (pull request check, 2-hourly gate, report job, by hand, never), and how a failure shows. A source that runs nowhere is a finding in itself.

<details>
<summary>Full numbers: evidence sources, their commands and how to read them, 12 rows</summary>

| Source | Command | Read |
|---|---|---|
| CR ledger and scenarios | `GX_RUN_THREADS=4 target/debug/gx-ledger --out $D/ledger.tsv > $D/ledger.out 2> $D/ledger.err` | the summary line gives ids by status (follows, partial, not-impl, n/a, deferred) and how `follows` was earned. In the TSV (`cr status home mechanism pass fail dry four_seat cert scenarios credit`) a `follows` row with `credit` `-` is a kill at a production site, the strong kind. Count `ledger.err` lines `passes, but no mutation` and `passes, but only a mutant row shared`: citations that prove nothing |
| Engine points | `grep -rhoE 'mutant::on\(\s*"[^"]+"' crates/<c>/src \| sort -u \| wc -l` per core crate | a plain `mutant::on\("` regex misses most points |
| Wrong-engine reach | `docs/reports/mutant-reach.tsv` (`tools/coverage/mutant_reach.py`) | columns 2 to 4: reach real cards, invented cards only, unused |
| Red-first history | `docs/hld/spec/strength.json` `rows[]` | count `kind` and `verdict`; sum `red`, `absent`, `vacuous`, `unrevertable`. Its tier: `grep -n red-first tools/gate.sh` |
| Card templates | `target/release/gx-template --all --out $D/template-fail` | one line each: `NAME: X of Y supported passed, Z unsupported, M misfits, F findings`. A finding is a possible engine bug, a misfit a template fault |
| Effect-family pairs | `target/release/gx-template --gaps --top 40` (reads `$GX_DECKS_DIR/precons`) | stderr: pairs held by a compiled card, crossed by a scenario, by a template, uncovered; the table ranks pairs by precon slots |
| Relations | `target/release/gx-template --relations --out $D/relations-fail` | `rotate: X of Y passed, F findings, M misfits, N not eligible`, the same for `pad` |
| Offers, seeded boards | `target/release/offers --boards --first 0 --seeds 2000` | last line `boards= listed= unlisted= findings= ...`; finding lines start `UNDER`, `FAIL`, `ILLEGAL` or `ERROR` with `seed=`; replay one with `--first SEED --seeds 1 --min --trace`. Compare the seed window with the gate's (`crates/gx-bench/tests/offers_complete.rs`) |
| Offers, whole games | `target/release/offers --lists $GX_DECKS_DIR/precons --seeds 64 --every 2 --turns 16 --budget 300` | `offers: decisions= tried= completed= ...`; **count the `table N: SKIP` lines**: a table plays only when all four lists link |
| Game audit | `target/release/audit --seeds 32` | `audit: decisions= ... broken= errors=`; the invariants are in `crates/gx-bench/examples/audit/inv.rs` |
| Census and decks | `python3 tools/cover/cover.py refresh --tree $PWD`, then `status`, then `cover.py --json deck NNN` | `--json` goes before the subcommand; `slots.blocked == 0` is a complete list |
| Line coverage | the newest `coverage-<sha>` artifact of the pins workflow (`gh api repos/{owner}/{repo}/actions/artifacts`), or `python3 -I tools/coverage/coverage.py report --crate NAME` | group the `SF:` and `DA:` lines of `all.lcov` by `crates/<crate>/src/<module>` and list modules by lines never run |

</details>

Also read, without building: the evidence block of `docs/compliance.md` (a cross-check of the ledger), `docs/hld/00-invariants.md` (which invariants run in real games and which only on fixtures), unit tests per crate (`grep -rE '^\s*#\[test\]' crates/<c> --include=*.rs | wc -l`), the scenario shape (seat counts, how many cite a real card), the outside suites' last hand-run numbers with their date, and the lockstep summary of the standing run with partner B (games, matched, diverged, excluded; the build it tests, and `git rev-list --count <sha>..origin/main` for how far behind main that is).

**The report job.** Until #6579 lands, a green `report` conclusion means nothing: the job concluded `success` while its checks ran nothing. Read the job logs, not the conclusion:

```sh
gh run list --workflow report --limit 8 --json databaseId,conclusion,headSha
gh api repos/{owner}/{repo}/actions/runs/RUN/jobs --jq '.jobs[]|select(.name=="checkers" or .name=="mutants" or .name=="coverage")|.id'
gh api repos/{owner}/{repo}/actions/jobs/JOB/logs > $D/rRUN-JOB.log
grep -hE 'checkers: [0-9]|mutants: [0-9]+ tested|mutants: deadline|report: coverage' $D/rRUN-*.log
```

`gh run view RUN --log` can print nothing; use the jobs API. Also check whether the production mutant sweep is scheduled at all: `grep -rn mutants-sweep .github`.

**Where each check runs.** Read it, do not assume: the pull request check's test selection is `tools/ci/scope.py --bazel-tests affected`; the corpus and mutation shards are in `crates/gx-scenario/BUILD.bazel`; how many cases of each card template the pull request check runs is in `crates/gx-scenario/tests/template.rs` (`grep -n 'run_cases(' crates/gx-scenario/tests/*.rs`).

## 4. The bug history

```sh
gh issue list --label bug --state closed --limit 1000 --search "closed:>=YYYY-MM-DD" \
  --json number,title,state,createdAt,closedAt,labels,body,author,milestone > $D/bugs-closed.json
gh issue list --label bug --state open --limit 400 \
  --json number,title,state,createdAt,closedAt,labels,body,author,milestone > $D/bugs-open.json
git log origin/main --since=<window start minus 5 days> \
  --format='@@C %H%x09%cI%x09%s%n%b%n@@F' --name-only > $D/gitlog.txt
```

The window is the last 30 days of closed bugs plus every open one. A search caps at 1,000 results, and a `created:>=` search over all states errors with no output: split by state. `stateReason` and `closedByPullRequestsReferences` are not `gh issue list` fields; the fix comes from the git log. Squash merges end their subject with `(#PR)`. A commit fixes a bug when it names `#N`, is dated after the issue was created and at most an hour after it closed; take the last such commit. Any mention counts: "Part of #N" is the usual form.

Then give every issue four labels of your own, first matching rule wins:

<details>
<summary>Full numbers: the classification rules, 4 rows</summary>

| Field | Categories | Rule |
|---|---|---|
| finder | lockstep, outside-suite, offers, template, mutation, review, soak-games, scenario-writing, census, ci-test, follow-up, owner, other | 1. a parent issue the body names (`Part of`, `Triage of`, `Found by`, `Left by #N` in its first 700 characters) mapped to its finder; 2. words in the title and the first 1,500 characters; 3. hand overrides, a later line winning. Case matters: `UNDER` (the offers tag), not "under"; a bare "owner" also matches a card's owner |
| layer | engine, front-compile, harness-adapter, server-web, tooling-ci, bench-harness, search-bot, scenario-proof, docs | the title prefix (`core:` and `view:` are engine; `front:`, `compile:`, `lowering:` are front-compile; partner-B glue is harness-adapter even under an engine prefix), else keywords; never the area labels, which mix finder and component |
| symptom | wrong-outcome, offer-missing, offer-extra, one-option-question, crash-stall, capacity, stale-view, undo, replay-roundtrip, nondeterminism, redaction, illegal-position, card-data-mismatch, lowering-drop, autopay-choice, copy-relation, proof-weak; non-defects support-gap, rules-gap, question, rollup | what the failure looked like; it decides the backstop |
| backstop | the cheapest automatic check before merge that sees the symptom, with its status: exists and ran, exists but missed (say why: too few seeds, fixed cards, by hand only, report tier, scheduled nowhere), or missing | one per defect. A harness-adapter wrong record is an adapter contract golden test miss; a stop is an adapter round trip miss |

</details>

The hand pass is required: regex symptoms were about half wrong on the first run ("trace", "stops", "loop" and "under" are too common). Read titles in chunks of 200, and the first 300 characters of the body where the automatic finder is `other` or `owner`; budget an hour per 800 issues. Exclude support gaps, known not-implemented rules, roll-ups and questions from "defects"; report engine defects (layer engine or front-compile) separately from all defects.

**How long a bug lived.** Days open is meaningless: issues close within hours. Instead blame, on the fix commit's parent, the lines the fix deleted or rewrote under `crates/*/src`, and take the median age at fix time. Pure additions have nothing to blame, and history starts when the repository was imported, so long ages are cut off.

The first run's scripts (a first-match classifier writing one TSV row per bug, a blame script for ages, an lcov-by-module summary) stay outside the repository: the rules above are what they encode. Keep the categories and their order between runs; add finders and title prefixes, never rename one.

## 5. Rank

1. **Blind spots.** Join three things on rules area (CR rule numbers in bug titles, `\b([1-9]\d\d)\.\d`): bugs closed in the window, ledger strength among live ids (edge kill, weak, open) and line coverage per module. Many bugs under a strong ledger means the bugs are in interactions: weigh it against `--gaps`.
2. **Oracles.** For each generic check (no hand-written expectation: offers both ways, invariants after every decision, views equal a rebuild, every answer leads to a different position, same seed same game, pool-wide data compares, a soak that fails on error, a differential with partner B, a mutant sweep), count the historical defects whose symptom it sees. Give a range: the low end counts only bugs its setup can reach. Divide by its per-PR cost in CPU time.
3. **Prototype the top one** as a local example (`gx-bench` sets `autoexamples = false`, so it needs a `[[bin]]` entry; never merge it). Run a few hundred seeds and report what it finds. A negative control (a mutant that must trip it) needs a build with debug assertions in its own target directory: `CARGO_TARGET_DIR=target-da CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true`. If the mutant leaves the decision count unchanged, the games never reach that point: report "not reached", not "the oracle has no teeth". One fixed deck set reaches few cards; use the precon tables for reach.

Prefer an oracle that catches a class over more single cases.

## 6. Report and file

The report opens with one screen: the evidence table with numbers, the finder and missed-check tables, the top blind spots, the ranked investments. Write every count as "X of Y supported passed, Z unsupported" or "X of Y", never a bare percentage of the whole corpus. Name the commit, the card release and the command of every number; a number not re-measured says so with its date.

Each investment becomes one issue (search open issues first and comment on a match):

- a title with its layer prefix (`ci:`, `core:`, `bench:`, ...), labels `bug` and one area label (`area/pipeline`, `area/bench`, `area/scenario`, `area/core`, `area/oracle`), and a milestone;
- what it adds, the blind spot it closes and the measurement that shows it;
- `### PR split`, each pull request under 600 lines; name protected paths, which need `owner-ok`;
- a done-when that is a measured number in the "X of Y" form;
- a line naming the check that should have caught the bugs it targets;
- exactly one status label: `ready` when the spec is complete, else `needs-spec` (replace it, never only delete it).

A possible engine bug a prototype finds is filed on its own with the rule it breaks, the evidence, a repro and "needs investigation" until a scenario shows it red.

## Pitfalls

<details>
<summary>Full numbers: pitfalls seen on the first run, 9 rows</summary>

| Pitfall | Detail |
|---|---|
| a release ledger | gives no mutant results; build `gx-ledger` in debug |
| a skip | without card data, or a whole-game table whose lists do not link, prints SKIP; it is never a pass, and the SKIP count is a finding |
| the report job's conclusion | green before #6579 meant nothing; read the job logs |
| lockstep error counts | the standing summary's `error_batches` is almost all one old signature; never read it as a current error rate |
| the coverage table of `cover.py` | can be far behind main; `status` says how far; run `refresh` |
| old reach pages | a hand-made reach page is stale; use `cover.py` |
| the outside suites | run by hand outside the repository; quote the last run with its date when not re-run |
| GitHub budget | read `gh api rate_limit` first; the audit needs about 75 calls |
| scope | do not duplicate a running profiling or lockstep agent; cite their reports |

</details>
