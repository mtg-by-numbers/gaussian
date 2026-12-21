---
name: lockstep-round
description: One round of shrinking the disagreement between gaussian and partner B in the standing lockstep run - pin the newest build and freeze its window, replay every diverged game with verbose traces, cluster the games by their first differing decision, attribute each cluster to gaussian, our glue or partner B by the rule and the canonical contract, fix or file gaussian's and the glue's, and log the round. Use for "lockstep round", "drive the delta down", "why do the engines disagree", or when the standing run has a new build with diverged games.
---

# Lockstep round

The standing service plays gaussian against partner B without pause, both engines answering the same canonical decisions, and records one row per game: matched, diverged (with the first decision that differed), excluded (with a reason) or error. A round takes the newest build's diverged games, explains the largest clusters and turns each gaussian or glue cause into an issue or a fix. A round takes 60 to 90 minutes.

![One lockstep round: pin the build and freeze its window, replay every diverged game and check it reproduces, cluster by the first differing decision, attribute each cluster to gaussian, the glue or partner B, then fix or file ours, report partner B's, and log the round.](../../img/skill-lockstep-round.svg)

<!-- main-table -->
| Step | Done when |
|---|---|
| 1. Pin | a detached worktree at the service's built commit and a frozen copy of its driver binary |
| 2. Window | the newest build's rows frozen to a file; "X of Y games matched, Z excluded" for that build |
| 3. Replay | every diverged game replayed on both engines with verbose traces, each reproducing its row's signature and decision index |
| 4. Cluster | every game labelled by its first differing decision, by a rule in code |
| 5. Attribute | each large cluster owned by gaussian, the glue or partner B, with the rule id and the evidence rows |
| 6. Fix or file | gaussian and glue causes fixed red-first or filed; partner B's listed for the orchestrator |
| 7. Log | the round appended to the parity log |

## What lives where

The service, its data and partner B are operator tooling outside the repository; ask the orchestrator for their locations. Know them by role:

| Part | Role |
|---|---|
| the standing service | plays the pinned build in batches, rebuilds gaussian's driver every few hours, writes one row per game into a per-day (UTC) JSONL file with `gx_sha`, `tp_sha`, `glue_sha`, `status`, `sig`, `k` and `gid`, and the decks and seed of each game beside it; a summary file holds the running totals; a state file names the build it plays |
| partner B's driver | one binary per build label, run only as its own system user through a guard wrapper that saves all-thread stacks on a hang; never copy or read its source |
| the shuffle follower | a wrapper that replays a game with gaussian taking partner B's shuffles, so both play the same library order |
| the round tools | replay one game, find the first differing row, cluster, label clusters by rule, show both sides' decisions side by side, show both boards, diff hidden zones; carry them from the last round's folder |
| the parity log | one section per round: window, reproduction count, cluster table, expected gain; private, so it may hold counts |

In the repository: the driver (`cargo build --profile fast -p gx-bench --bin xengine`), the analyzer (`tools/xengine/parity/`), the record formats (`crates/gx-oracle/src/trace.rs`) and the canonical contract (the module comment of `crates/gx-oracle/src/canon.rs`). The glue, our side of the adapter, is ours: `tools/xengine/` and `crates/gx-bench/examples/xengine/`.

## 1. Pin

```sh
git fetch -q origin main
git worktree add --detach .worktrees/lockstep-rNN "$(cat "$STANDING/state/built_sha")"
cp <the service's driver binary> "$R/xe-<short sha>"
```

`$STANDING` is the service's data directory, `$R` the round's scratch folder outside the worktree (on disk), and `$REPLAY` the round's replay tool (`REPLAY GAME_ID TAG`). The worktree gives the analyzer and `canon.rs` at the build's commit. Freeze the binary: the service rebuilds while you work. Never edit, restart or stop the service, and never use the main checkout.

## 2. Window

Read the per-day row files, group the rows by `(gx_sha, tp_sha, glue_sha)` and keep only the newest build. Write its rows to `$R/w/window.json` and the diverged ids to `$R/w/div-ids.txt`: the files keep growing. The date in a file name is UTC, so a local evening is in the next day's file. Count "X of Y games matched, Z excluded (by reason)" for that build only; never sum across builds. An `error` signature from an old build (and the summary's error-batch total, which is mostly one old signature) is history, not a current error rate.

## 3. Replay

```sh
xargs -P 6 -I{} "$REPLAY" {} rNN < "$R/w/div-ids.txt" > "$R/w/res-rNN.txt"
```

The replay script takes each game's decks and seed from the service's deck files, plays gaussian with `--trace-verbose`, plays partner B through its guard wrapper, follows partner B's shuffles, and runs the analyzer. Each game's folder holds both traces, the analyzer's output, the decks and the deal.

- **Every replay must reproduce**: its `sig` and `k` equal the window row. A game that does not reproduce is a replay problem; fix that before clustering.
- **Check the verbose rows survived the shuffle follower.** One version of the wrapper dropped the verbose flag, and a followed gaussian trace then held only `D`, `S`, `R`, `X` and `E` rows. `cut -f1 gx.trace | sort | uniq -c` must show `P`, `L`, `O` and `Y`.

## 4. Cluster

Trace rows are tab-separated: `D game k seat kind purpose n hash choice action` (a decision), `O game k opts` (the sorted canonical options), `P` (the projected board), `Y` (mana pools), `L` (each seat's hand and library refs, verbose only); partner B's side adds glue notes. Decision kinds: 0 priority, 1 mulligan, 2 attack, 3 block, 4 choose, 5 order, 6 arrange, 7 division, 8 unless, 9 replace. An action packs `act<<56 | a<<40 | b<<24 | x<<8 | flags` (the header of `canon.rs`). Object refs: `16 + seat*128 + pos` is a dealt card, `0x4000+n` a created object, `0xFFFF` none.

For each game the cluster tool decodes both sides' decision at the flagged `k` and gives:

- `only_gx` and `only_tp`: options one side lists and the other does not. With different kinds, the side whose kind is not priority usually posed an extra question.
- `pdiff_k`: the first `P` or `Y` row that differs at or before `k`. If set, the boards parted earlier and the flagged decision is a consequence; tapped flags and graveyard members point at a different payment.
- `last`: the last decision both took before `k`; its purpose names the cast or activation in progress.

Look at three games of each cluster, both sides' decisions for the few before `k` and both boards at `k`; `L` rows show what moved where. A permanent on every board of a cluster explains most extra questions. Write a labelling rule for each cluster you prove, so the counts come from code and the next round reuses it.

## 5. Attribute

- **The rule.** Cite the rule id (never its text). The canonical contract in `canon.rs` settles shapes: which optional choices are one pick list, which are yes or no, when an "unless" election applies, how cards ordered on a library end are asked. A side that breaks the contract is wrong whatever the other does.
- **Gaussian's reading of a card.** `grep -a '"<name>"' "$GX_ORACLE_DIR"/lowered-*.jsonl` shows what the front lowered; scan the same file for cards with the same field to size the class. The compile path for moves and destinations starts at `crates/gx-front/src/lower/` and `crates/gx-compile/src/routine/`.
- **Owner.** gaussian (engine, front or compile), the glue (our adapter: a missing record, a wrong answer shape, a payment plan), or partner B (its rules or its card data). Unproven is a valid verdict: say what would prove it.
- **Equal boards, different options.** Compare the hidden-zone `L` rows at the last common decision before guessing at a hand or library difference; a `Y` row difference in restricted mana alone is a tracing artifact.

## 6. Fix or file

Search open issues on the rule id and the behaviour first; comment on a match. A closed issue that still shows: comment with the new repro and tell the orchestrator, never reopen it yourself.

- **Gaussian**: the issue holds the rule id, what gaussian does (game ids and the decisive `D` or `L` rows), why (code pointers), a repro scenario modelled on a neighbour in `scenarios/<CR hundreds>/`, and `### PR split`. Labels `bug` and `area/core` (or the front or compile area), milestone "Cross-engine proof and ledger", and one status label: `ready` only once the repro was seen red, else `needs-spec`. A round with time left fixes the largest gaussian cluster itself: red-first, under 600 lines, the scenario tracked and an engine point it kills where one fits ([worker-briefs](../worker-briefs/SKILL.md)).
- **Glue**: the same, with `area/oracle`. Never change the glue without a filed issue.
- **Partner B**: never filed in this repository; list it, with its evidence, for the orchestrator.

**Public text** (issues, comments, pull requests, commits, scenario stand-in names): no card names (refer to a card by its Oracle id and paraphrase what it does), no rule or card text, no person or account, no match counts or agreement rates ("on lockstep games of build X" is fine), and the other engine is only "partner B". Stand-in names must not echo a card name.

## 7. Log and report

Append "Round NN" to the parity log: the window line ("X of Y games matched, Z excluded" for the build, by reason), "N of M reproduce", where the round's tools and evidence are, and the cluster table:

| Cluster (first differing decision) | Games | Cause and owner | Issue |
|---|---|---|---|
| what both sides did at `k`, decoded | count | gaussian, glue, partner B or unproven, with the rule id | number, new, comment or none |

End with **Expected** (the games each fix should move to matched, by owner) and **Signed**. The round's report to the orchestrator carries the same window line, the issues filed or commented, the partner B items and anything for the owner. Keep the replay folders until the next round, then delete them (about 100 MB per 160 games), and remove the worktree.

## Pitfalls

<details>
<summary>Full numbers: pitfalls seen in earlier rounds, 8 rows</summary>

| Pitfall | Detail |
|---|---|
| a moving window | freeze the row list and the driver binary at the start |
| UTC file dates | an evening's games are in the next day's file |
| old error signatures | history; ignore them and the error-batch total |
| the shuffle follower dropping verbose rows | check `P`, `L`, `O`, `Y` are in every followed trace |
| a replay that does not reproduce | fix the replay; its cluster label means nothing |
| a flagged decision after the boards parted | follow `pdiff_k` back to the first difference; the flagged one is a consequence |
| summing builds | a rate over mixed builds hides a regression; report the newest build alone |
| card names in public text | an earlier round's issue had to be rewritten; check every issue and comment before posting |

</details>
