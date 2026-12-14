---
name: commander-perf-pass
description: One performance pass on Commander play, start to end - profile the whole-game table set, rank costs by their share over all tables, find one structural cause, prove play is unchanged, measure before and after, open one pull request, and record what was rejected. Use for "make Commander faster", "performance pass", a ranked cost list, or a perf brief whose rows are the cmdr_* tables.
---

# Commander performance pass

One pass removes one structural cause. How a count is taken and what the gate allows is in [measurements](../measurements/SKILL.md); this page is only the pass.

<!-- main-table -->
| Step | Done when |
|---|---|
| 1. Profile | you have the ranked list of all tables at one commit |
| 2. Choose | the candidate is the largest share over the tables that [rejected.md](rejected.md) and open pull requests do not cover |
| 3. Find the cause | you can say what is done again, or done for objects that did not change, and a count proves it |
| 4. Fix | the work is gone, not shaved |
| 5. Prove play | every game is the same game, every slot equals a rebuild from zero at every decision of all tables, and a new test fails without the fix |
| 6. Measure | both builds, all tables and the gated rows |
| 7. Land | one pull request, one line in `rejected.md` for each idea you dropped |

## 1. Profile

```sh
tools/cards/fetch.sh
CARGO_BUILD_JOBS=4 nice -n 10 cargo build --profile profiling -p gx-bench --bin gx-bench
mkdir -p target/bench-scratch && cp target/profiling/gx-bench target/bench-scratch/old
python3 -I tools/bench/cmdr_pass.py profile --bin target/bench-scratch/old --top 20
```

Each table prints instructions per decision and decisions per game. Never mix them: a longer game is not a slower engine. Ranking is by the mean share of a decision over the tables, so one heavy table does not decide alone. Counts do not depend on load; times do, so give no times from a busy machine.

Keep the `old` binary. Every later step needs it.

## 2. Choose

Look at the share *with callees* as well as the own share. A function that costs 5% itself under a refresh that costs 50% is a symptom of the refresh. Prefer, in this order:

1. work repeated because something is marked stale that did not change;
2. work over every object when only a few can have changed;
3. the same question asked once per source, per ability or per layer entry;
4. a slow body.

The `pulls` figure on each table's line counts view pulls a decision and the idle ones: many idle pulls mean that a kept answer is missing or is read too late.

Read `rejected.md` first. Then look for the function in open pull requests: `gh pr list --search NAME`.

## 3. Find the cause

Calls and instructions per decision say which kind it is: few dear calls (the body walks too much) or many cheap ones (the caller asks too often).

```sh
python3 -I tools/bench/cmdr_pass.py profile --bin target/bench-scratch/old --of 'seed_walk|refresh_closure'
```

Then count the reason. Add temporary counters on the branch you suspect (how often, with how many objects, for which of its conditions), run the two tables with the highest share, and remove them. Do not fix from reading alone: the condition you expect is often not the one that fires. Write down the count; it goes into the pull request.

## 4. Fix

- One cause. A second one you notice goes on the list, not into the diff.
- The common path must not pay: keep a fact where it changes, never scan for it ([cost clause](../measurements/SKILL.md#the-cost-clause)).
- If less is recomputed, write the argument for why nothing else can have changed, in the design doc beside the rule it uses. "The tests pass" is not that argument.
- A layout or spec change: stop and ask the owner.

## 5. Prove play is unchanged

```sh
cp target/profiling/gx-bench target/bench-scratch/new
python3 -I tools/bench/cmdr_pass.py compare --old target/bench-scratch/old --new target/bench-scratch/new
cargo test -p gx-scenario
cargo test -p gx-bench --test tests -- stream_hash:: cmdr_set::
```

`compare` must say that all games are the same, for every table. `PLAY CHANGED` means the fix changed an answer or a legal list: it is a bug, or a rules change that belongs in another pull request. Its counts mean nothing.

**Compare with a rebuild from zero. This step is required in every pass**, whatever the change touches:

```sh
python3 -I tools/bench/cmdr_pass.py check --bin target/bench-scratch/new --old target/bench-scratch/old --lists DIR
```

DIR is a directory of deck lists (`*.ids.tsv`), at least 30 of them, other than the set's. They are not in the repository: ask the orchestrator for the path. The check takes seconds. Each is played at all four seats with three seeds, and every slot's characteristics are compared with a rebuild at every decision. Equal games are not enough: a slot that a refresh left out is wrong at once, and may change an answer only in another game. The first run of this check found such a fault on main (#4305) that no test had shown.

If a table fails, run `check` on the old binary too. The same decisions fail there: it is an older fault, file it and go on. They do not: your change is wrong.

Add a small test on a built board that counts the work and fails on the old code.

The same check runs on a schedule, between passes: `python3 -I tools/bench/cmdr_sched.py --lists DIR --out DATA_DIR` plays every list, checks it against a rebuild, takes each list's instructions a decision (`perf stat`) and writes `DATA_DIR/<commit>.json`. It prints the lists whose play or cost changed since the newest earlier file (with the commit range) and one `OPEN ISSUE` line per new rebuild difference (list, seed, decision, range; a cause is named once through `reported.txt`). With no lists it says so and exits 2. `--standins` (also on `cmdr_pass.py check` and `gx-bench --cmdr-table check`) plays a list that has a card which does not compile with a stand-in for it, as training does, and says so on its line; without it that list fails to link. It is report-only: the schedule is operator tooling.

## 6. Measure

Quote `compare` for all tables, not only the ones that improved, and `tools/bench/regress.py` for the gated rows. Say which profile each number comes from; numbers from different profiles do not compare. opsd's bench is the number of record: never add its label yourself.

## 7. Land, and record

The body holds the cause with its count, the argument, the `compare` output, the gated rows, and what is left. Add a line to [rejected.md](rejected.md) for each idea you measured and dropped, with its numbers and the commit. An idea without a number is not rejected, only untried.

To hand a pass to a worker, fill in [brief-perf](../worker-briefs/templates/brief-perf.md) and its section for Commander tables. Give the cause with its count: a worker should not have to find it.

## When to stop

Stop the pass and report when:

- the cause found saves under 1% on every table;
- two fixes for the same cause have failed the proof of play;
- the fix needs a layout change or a rules decision.

Stop making passes when the first ten functions are each under 3% of the mean and none has a cause of kind 1, 2 or 3 above. Then the tables are the problem: look for mechanics they do not reach.
