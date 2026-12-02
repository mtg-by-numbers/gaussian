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
# 0. Here: package both local branches (COMMIT records the commit).
G=~/projects/gorge/.worktrees/perf-compare X=~/projects/gaussian/.worktrees/perf-compare
git -C $G archive --prefix=gorge/ --add-virtual-file=gorge/COMMIT:$(git -C $G rev-parse HEAD) HEAD | gzip > ~/pc-gorge.tgz
git -C $X archive --prefix=gaussian/ --add-virtual-file=gaussian/COMMIT:$(git -C $X rev-parse HEAD) HEAD | gzip > ~/pc-gaussian.tgz
scp ~/pc-gorge.tgz ~/pc-gaussian.tgz BOX:

# 1. Box: toolchains.
sudo apt-get update -qq && sudo apt-get install -y -qq build-essential git curl python3 linux-tools-common "linux-tools-$(uname -r)"
sudo sysctl -w kernel.perf_event_paranoid=1
curl -fsSL https://go.dev/dl/go1.26.3.linux-amd64.tar.gz | sudo tar -C /usr/local -xz
curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.98.0
export PATH=/usr/local/go/bin:$HOME/.cargo/bin:$PATH
mkdir -p ~/pc && cd ~/pc && tar xzf ~/pc-gorge.tgz && tar xzf ~/pc-gaussian.tgz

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
. ~/pc/bin/env.sh

# 3. Four-engine deck check: zero stand-ins; stops unless two decks survive on all four.
gorge/scripts/perf-compare-common-decks.py --out ~/pc/decks --dpod bin/dpod \
  --gaussian bin/gaussian-xengine --third-party bin/third-party-xengine

# 4. Wait for load1 per physical core < 0.1 (the run refuses otherwise), then run.
timeout 900 bash -c 'until gorge/scripts/perf-compare.sh check >/dev/null 2>&1; do sleep 20; done'
gorge/scripts/perf-compare.sh run --out ~/pc/out --decks ~/pc/decks/check/pair --manifest bin/manifest.json \
  gorge=bin/enginebench dirac=bin/dpod gaussian=bin/gaussian-xengine third-party=bin/third-party-xengine
gorge/scripts/perf-compare.sh report --out ~/pc/out > ~/pc/out/report.md

# 5. Here: copy the results out, then stop and delete the box.
ssh BOX 'cd ~/pc && tar czf - out/results.json out/report.md decks/check/report.json decks/candidates/index.tsv bin/manifest.json' \
  > ~/pc-results-$(date +%F).tgz
```

Notes. The run sizes each engine's game count so G games take about 3 s, then plays G and 3G per
round and differences them, so card loading cancels (`--target-secs`, `--rounds`, `--sweep`). If the
box hides the PMU, `results.json` says so and the instruction columns are empty. `--third-party-lto`
on the build adds a fat-LTO row for the third-party engine (about 5 min more). Decks: no published
list is fully supported by all four engines, so step 3 builds five mono-colour 40-card decks from
the cards all four play and keeps only those the check passes unmodified. Local smoke results and
the third-party engine's own-bench numbers: `third-party/third-party-local.md`.
