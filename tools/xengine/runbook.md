# Runbook: four engines, two seats, one quiet box

gaussian, gorge, dirac and the third-party engine play the same two decks at two seats under the same
fixed policy; the runner reports wall ns per game and per decision, CPU ns, `instructions:u` per game
and per decision, median and spread over 6 rounds, in one `results.json`. Background:
`plan.md`; driver contract: `gorge-side/files/docs/site/performance/perf-compare.md`. The gorge half is saved in
`gorge-side/` (plain files under `files/`, or apply `gorge-perf-compare.patch` to a gorge checkout);
the gaussian half is this repository, so step 0 ships archives of both. Box: x86-64 Linux (Ubuntu), 32 physical cores
(16 will do, builds are slower), 2 GB RAM per physical core, 30 GB disk, the PMU exposed, nothing
else running. Total: about 30 minutes from login to results, under 45 with slow downloads.

| Step | Where | Time | Downloads |
|---|---|---|---|
| 0 archives | here | 1 min | 60 MB up |
| 1 toolchains | box | 3 min | Go 75 MB, Rust 1.98.0 about 250 MB, perf |
| 2 cards and builds | box | 6 min | gorge card scripts about 150 MB, gaussian card release 60 MB, third-party clone 320 MB, crates 20 MB |
| 3 deck check | box | 1 min | none |
| 4 settle and run | box | 3 + 8 to 12 min | none |
| 5 copy out, stop the box | here | 1 min | under 1 MB down |

```sh
# 0. Here: package both local branches (COMMIT records the commit) and the substituted names directory (untracked; never committed).
G=~/projects/gorge/.worktrees/perf-compare X=~/projects/gaussian/.worktrees/perf-compare SUBS=~/pc-subs-names
git -C $G archive --prefix=gorge/ --add-virtual-file=gorge/COMMIT:$(git -C $G rev-parse HEAD) HEAD | gzip > ~/pc-gorge.tgz
git -C $X archive --prefix=gaussian/ --add-virtual-file=gaussian/COMMIT:$(git -C $X rev-parse HEAD) HEAD | gzip > ~/pc-gaussian.tgz
tar czf ~/pc-subs.tgz -C "$SUBS" .
scp ~/pc-gorge.tgz ~/pc-gaussian.tgz ~/pc-subs.tgz BOX:

# 1. Box: toolchains.
sudo apt-get update -qq && sudo apt-get install -y -qq build-essential git curl python3 linux-tools-common "linux-tools-$(uname -r)"
sudo sysctl -w kernel.perf_event_paranoid=1
curl -fsSL https://go.dev/dl/go1.26.3.linux-amd64.tar.gz | sudo tar -C /usr/local -xz
curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.98.0
export PATH=/usr/local/go/bin:$HOME/.cargo/bin:$PATH
mkdir -p ~/pc/subs && cd ~/pc && tar xzf ~/pc-gorge.tgz && tar xzf ~/pc-gaussian.tgz && tar xzf ~/pc-subs.tgz -C ~/pc/subs

# 1b. The third-party engine is named only on the box. From the owner's private notes, write
# ~/pc/gaussian/tools/xengine/third-party/local.env with these three lines (values from the notes,
# never from this repository; the file is untracked and never copied back):
#   THIRD_PARTY_URL=   clone URL
#   THIRD_PARTY_PKG=   bench package name
#   THIRD_PARTY_CRATE= engine crate name
# The build and run scripts exit 2 naming any variable still missing.
${EDITOR:-vi} ~/pc/gaussian/tools/xengine/third-party/local.env

# 2. Card data, then all four drivers (bin/manifest.json: commits, toolchains, profiles, sha256).
(cd gorge && make fetch-cards compile-cards)
gorge/scripts/perf-compare-build.sh --out ~/pc/bin --gaussian ~/pc/gaussian --third-party ~/pc/third-party
# (Parity runs on a development box, no third party: gaussian's standing-driver.sh build --gorge DIR instead; README "The standing gorge driver".)
. ~/pc/bin/env.sh

# 3. Four-engine deck check: zero stand-ins; stops unless two decks survive on all four.
gorge/scripts/perf-compare-common-decks.py --out ~/pc/decks --dpod bin/dpod \
  --gaussian bin/gaussian-xengine --third-party bin/third-party-xengine
#    For four-seat parity on the substituted precon lists, check ~/pc/subs instead (zero stand-ins):
# gorge/scripts/perf-compare-decks.sh --out ~/pc/subs-check --seats 4 --decks ~/pc/subs \
#   --min-decks 4 --dpod bin/dpod --gaussian bin/gaussian-xengine

# 4. Wait for load1 per physical core < 0.1 (the run refuses otherwise), then run parity + perf.
timeout 900 bash -c 'until gorge/scripts/perf-compare.sh check >/dev/null 2>&1; do sleep 20; done'
gorge/scripts/perf-compare.sh run --parity --out ~/pc/out --decks ~/pc/decks/check/decks --manifest bin/manifest.json \
  gorge=bin/enginebench dirac=bin/dpod gaussian=bin/gaussian-xengine third-party=bin/third-party-xengine
#    Or four-seat parity on the substituted lists (exits 3 with a subs.py command if any engine refuses any card):
# gorge/scripts/perf-compare.sh run --parity --seats 4 --out ~/pc/out --decks ~/pc/subs --manifest bin/manifest.json \
#   gorge=bin/enginebench dirac=bin/dpod gaussian=bin/gaussian-xengine third-party=bin/third-party-xengine
gorge/scripts/perf-compare.sh report --out ~/pc/out > ~/pc/out/report.md

# 5. Here: copy the results and refusal files out (never into this repository), then stop and delete the box.
ssh BOX 'cd ~/pc && set --; for p in out/results.json out/report.md out/parity-fixed.json out/parity-random.json out/parity-heuristic.json out/excluded.tsv decks/check/report.json decks/candidates/index.tsv subs-check/report.json subs-check/work/refusals out/deck-check/work/refusals bin/manifest.json; do [ -e "$p" ] && set -- "$@" "$p"; done; tar czf - "$@"' \
  > ~/pc-results-$(date +%F).tgz
```

## Parity phase

Step 4 passes `--parity`, which runs before the timed rounds: the runner filters out any card that `--check` or the first parity pass reports as drawing a random result after the deal (replacing it with the deck's basic land and stopping if any deck drops below 60% nonland cards), has gaussian write `start.jsonl` and `facts.tsv`, runs every active engine with `--start start.jsonl --policy canon-fixed --trace`, `canon-random`, and `canon-heuristic` (gaussian, gorge, and dirac with `facts.tsv`), and compares each policy with `tools/xengine/parity/parity.py compare`. The heuristic row compares gaussian, gorge, and dirac under `canon-heuristic`, where the first-divergence class `botview` names the bot-input fields that differ (the third-party engine is skipped for `canon-heuristic` until it has a bot view). Timed rounds then play the same start in perf mode (rolling hash only); a perf row is valid only when its `trace_hash` equals the parity run's for that engine and policy, else it is marked `different game` and left out of every comparison. For decision-by-decision lockstep, pass the leader trace to the gorge driver as `-script <leader.trace> -lslog ls.tsv`; add `-pay-min` to force the canonical-minimum payment through the CR 601.2g window (both are off by default, so a run without them is byte-identical). Measured outputs stay on the box and in the owner's results directory, never in this repository.

## Payment parity (`--payment`)

Which sources pay a locked cost is a player's choice (CR 106.4, 107.4, 601.2b, 601.2f-h, 605.3a), so two
engines that pay the same cost differently show up as first differences in every census and hide the
rules differences behind them. `--payment follow` compares the payment itself: each leader records
every window it paid (gaussian `--pay-trace`, gorge `-pay-trace`; one `M` record per window) and each
follower pays that record back (gaussian `--pay-follow`, gorge `-pay-follow`), so a payment can only
differ when the follower could not repeat it. `--payment both` keeps the own pairs beside the
followed ones; `--payment own` (the default, and every number measured before it) is today's run.

```sh
# one command, both directions, the four substituted lists, three policies
gorge/scripts/perf-compare.sh run --parity-only --payment both --seats 4 --out ~/pc/pay \
  --decks ~/pc/subs --seed-list ~/pc/seeds20.txt --manifest bin/manifest.json \
  gorge=bin/enginebench dirac=bin/dpod gaussian=bin/gaussian-xengine
gorge/scripts/perf-compare.sh report --out ~/pc/pay > ~/pc/pay/report.md

# the same, a batch at a time (one invocation per batch, one game process at a time)
gorge/scripts/perf-compare.sh run --parity-only --payment both --batch-games 20 --out ~/pc/pay ...
```

A direction is one `parity.py` comparison: `gorge-lead` compares gorge, dirac and gaussian-f
(`dirac~gorge`, `gaussian-f~gorge`, `dirac~gaussian-f`), `gaussian-lead` compares gaussian and
`gorge-f` (dirac's adapter pays its own plan on an announced cast, so it is not a follower). Every
pair in `parity-<policy>.json` carries its `direction`; the summary table prints one row per
(direction, pair, policy) with the classes, the follower's `X follow` details and its
`pay_policy_diff` — how often its own canonical pick was not the leader's, the noise the mode
removes, a statistic and never a difference. `pay_offer_diff` (report-only, XPAY5) counts the
windows whose `(ref, mana type)` offered-source set differs from the leader's; each policy's first
20 are written to `parity-<policy>.offer.tsv` with their `g k seat` keys. A `payment` class in a followed pair is printed as a
**driver defect**: the follower failed to report a follow gap it should have written as `X follow`
(`parity.py` marks that field `after-follow`), and there must be none.

## Substituted precon lists

For four-seat parity on the substituted precon lists, step 0 packs the untracked substituted names directory generated outside the repository and copies it to the box, and step 3 checks it with zero stand-ins. Passing `--decks ~/pc/subs` to `perf-compare.sh run --parity` re-runs the zero-stand-in check across every active engine and skips the card-dropping chance filter (chance cards are already out of the substitute pool, and any random draw after the deal is excluded by `parity.py` and counted per engine in `results.json`). If any engine refuses any card (including any data row in dirac's `substitutions.tsv`), the runner prints per-engine refusal counts and a `subs.py` command and exits before playing any game; copy the `work/refusals/*.tsv` files back, run the printed `subs.py` command here, repack and copy the substituted names archive to the box, and repeat for at most three rounds. Refusal files come back with step 5's archive.

| Output (under `~/pc/out/`) | Contents |
|---|---|
| `start.jsonl` | Shared deal lines emitted by gaussian (`--start-out`) |
| `facts.tsv` | Static card facts emitted by gaussian (`--facts-out`) for `canon-heuristic` |
| `excluded.tsv` | Cards dropped by the chance filter (`deck`, `card`, `engine`, `reason`) |
| `parity/<engine>.fixed.trace` | Full `canon-fixed` trace per engine (a follower is `<engine>-f`) |
| `parity/<engine>.random.trace` | Full `canon-random` trace per engine |
| `parity/<engine>.heuristic.trace` | Full `canon-heuristic` trace for gaussian, gorge, and dirac |
| `parity-fixed.json` | Pairwise and all-engine `canon-fixed` parity summary (one entry per direction in `--payment follow` or `both` runs) |
| `parity-random.json` | Pairwise and all-engine `canon-random` parity summary |
| `parity-heuristic.json` | Pairwise and all-engine `canon-heuristic` parity summary |
| `results.json` | Timed perf rows (`trace_hash`, validity status) plus `parity` (`canon-fixed`, `canon-random`, `canon-heuristic`) |
| `report.md` | Rendered Markdown tables for perf, chance filter, and parity |

Notes. The run sizes each engine's game count so G games take about 3 s, then plays G and 3G per
round and differences them, so card loading cancels (`--target-secs`, `--rounds`, `--sweep`). If the
box hides the PMU, `results.json` says so and the instruction columns are empty. `--third-party-lto`
on the build adds a fat-LTO row for the third-party engine (about 5 min more). Decks: no published
list is fully supported by all four engines, so step 3 builds five mono-colour 40-card decks from
the cards all four play and keeps only those the check passes unmodified. Local smoke results and
the third-party engine's own-bench numbers: `third-party/third-party-local.md`.
