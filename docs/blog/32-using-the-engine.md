# Using the engine

This is part 2 of three. [Part 1](31-talking-to-the-engine.md) was what crosses the
boundary between gaussian and its players. This part is how to run it: setup, the build
profiles, the binaries, run files and the scripts, with one command per job and the
profile that command builds. [Part 3](33-extending-the-engine.md) is how to change it.

Read from gaussian `origin/main` at `a4b6c7f91` (2026-12-06). Where the tree still has
two or more ways to do a job, the table names the one to use and the open issue that
removes the others.

## 1. Set up once

```sh
bash tools/cards/fetch.sh        # the pinned card release, cached and linked at .cards/oracle-grammar
tools/toolchain.sh fetch         # the pinned Python, Node and bazelisk, linked from .bin/
```

Rust comes from `rust-toolchain.toml` on the first `cargo` run. The card release is the one
pinned in `crates/gx-front/src/ogram.rs`. `fetch.sh` caches it under
`~/.cache/gaussian/oracle-grammar/` and links it.

One variable names the card release directory: `GX_ORACLE_DIR`. `GX_CARD_DATA` still works
for one release as an alias, with a warning, and then goes
([#2694](https://github.com/mtg-by-numbers/gaussian/issues/2694)). Without card data, the
servers and the run drivers cannot build a real-card game, and Cargo tests that need it skip.

## 2. Four build profiles

<figure class="strip"><ol>
<li><b>dev</b><span>tests, lint, the ledger</span></li>
<li class="hi"><b>fast</b><span>a binary that only has to run</span></li>
<li><b>release</b><span>any number you publish</span></li>
<li><b>profiling</b><span>a profiler, nothing else</span></li>
</ol><figcaption>Pick the cheapest profile the job allows: most local work is dev or fast; only published numbers need release.</figcaption></figure>

| Profile | Command | Output | Use it for |
|---|---|---|---|
| `dev` | `cargo build -p <crate>`, `cargo test -p <crate>` | `target/debug/` | tests, clippy, `gx-ledger`, anything that runs mutants |
| `fast` | `cargo build --profile fast -p <crate>` | `target/fast/` | a game you only need played: local servers, repro, coverage, cross-engine correctness, the eval panel, research tools |
| `release` | `cargo build --release -p <crate>` | `target/release/` | the bench gate and its baseline, published play numbers, profile-guided builds, the container image |
| `profiling` | `cargo build --profile profiling -p <crate>` | `target/profiling/` | a profiler that needs line tables; never a published number |

`release` is fat LTO with one codegen unit: the fastest binary and the slowest build.
`fast` inherits it with no LTO, many codegen units and incremental builds, so a warm
rebuild after a small edit takes seconds
([#2682](https://github.com/mtg-by-numbers/gaussian/issues/2682), merged as
[#2714](https://github.com/mtg-by-numbers/gaussian/pull/2714)). A `fast` binary plays the
same games but runs slower, so never quote its timings or counts as a result.

Two details matter. In `dev`, `gx-front` and `gx-blob` are optimised anyway, so a card-data
test stays inside its time budget. And engine mutant points are live only with debug
assertions: a `release` or `fast` build compiles them out, which is why the ledger runs in
`dev`.

**Bazel** runs CI's tests (`.bin/bazelisk test //...`) at its default `fastbuild`, with
`gx-front` and `gx-blob` optimised to match Cargo's `dev`. Its binaries are compile checks;
nothing runs them except the census table's build. Use Cargo for every binary you run.

## 3. One command per job

<!-- main-table -->
| Job | Command | Profile | Others, and the issue that removes them |
|---|---|---|---|
| play one game | `gx-server` with `gx-play`, or `gx-web` (part 1) | `fast` locally; `release` in the image | none |
| play a batch of games | `cargo run --release -p gx-bench --example play -- runs/smoke.toml` | `release` for a published run; `--profile fast` otherwise | `play` is an example, not a binary ([#2692](https://github.com/mtg-by-numbers/gaussian/issues/2692)) |
| compare two bots | `cargo run --profile fast -p gx-run --example pair -- --candidate <name> --field hbot --seeds 1..10 --commit $(git rev-parse --short HEAD)` | `fast` (the eval panel builds it so) | same issue, #2692 |
| replay one seed | `bash tools/repro/seed.sh SEED` | `fast` | none |
| a test that fails under load | `bash tools/repro/flake.sh CRATE TEST 20` | `dev` | none |
| the rule ledger | `cargo run -p gx-scenario --bin gx-ledger` | `dev`, always | none |
| the card census | `cargo test -p gx-compile --test census -- --nocapture` | `dev` | none |
| a gated bench row | `python3 tools/bench/regress.py` | `release` | none |
| where a bench row's instructions go | `bash tools/repro/cost.sh ROW@SEATS` | `release` | none |
| the fastest `play` binary | `bash tools/repro/fast.sh` | `release` plus profile-guided optimisation | `tools/bench/pgo.sh` builds the same thing ([#2697](https://github.com/mtg-by-numbers/gaussian/issues/2697)) |
| cross-engine traces | the `xengine` example, `tools/xengine/gaussian/README.md` | `fast` for correctness, `release` for a speed comparison | the gorge half moves out ([#2689](https://github.com/mtg-by-numbers/gaussian/issues/2689)) |
| the container image | push a `v*` tag; `image.yml` builds `deploy/docker/Dockerfile` | `release` | none |

Each script prints one verdict line at the end. Long output goes to a file under `.spike/`
(gitignored); read its tail. Nothing is written under `/tmp`.

## 4. Run files

A run file is a TOML table of games: four decks, seat orders, a seed range, the policy at
each seat and what must hold at the end. The `play` driver plays every (order, seed) pair
on worker threads and writes one JSON row per game.

```toml
[run]
name = "smoke"
decks = ["001", "002", "004", "005"]
lists = "ids"
standins = true
orders = "cyclic"
seeds = [1, 16]
cap = 20000
out = "out/smoke.jsonl"

[[seat]]
policy = "commander"

[expect]
loops = 0
panics = 0
same_at_workers = [1, 4]
```

That is `runs/smoke.toml` as it stands. Every table is strict: an unknown key or a wrong
type is refused with its file and line. `play --check FILE` checks a file and plays
nothing. The output is byte-identical at any worker count, rows carry the commit they were
played at and no wall time, and a false `[expect]` line makes the run exit 1. The keys,
the search settings and the match keys are in [`runs/README.md`](../../runs/README.md).

A run file seats bots by their registry names, so a new bot plays in a batch the moment it
is registered (part 1, section 5).

## 5. The repro kit

`tools/repro/` answers one question per verb, each in under ten minutes.

<details>
<summary>Full table: the repro verbs, 6 rows</summary>

| Verb | Question |
|---|---|
| `build.sh` | build the bench binary, the `play` example and every test binary once for this commit |
| `seed.sh SEED` | what does one four-seat game of this seed do? |
| `flake.sh CRATE TEST N` | does this test fail under load? |
| `cost.sh ROW@SEATS` | where do a bench row's instructions go? |
| `cpu.sh` | where does a four-seat Commander game spend its CPU? |
| `fast.sh` | what is the fastest `play` binary this commit builds, and does it play the same games? |

</details>

Binaries are cached per commit and profile under `~/.cache/gaussian/repro/`, and every verb
but `build` builds what it needs first. The verbs are in
[`tools/repro/README.md`](../../tools/repro/README.md).

## 6. How many cores a build takes

Today the CI gate reads `GX_JOBS`, while the repro kit, the preflight check and the
cross-engine scripts each set `CARGO_BUILD_JOBS` with their own default. On a shared box,
set `CARGO_BUILD_JOBS` yourself and run builds at `nice -n 19`.
[#2695](https://github.com/mtg-by-numbers/gaussian/issues/2695) makes `GX_JOBS` the one
variable every script obeys.

## 7. What not to do

- Do not publish a number from a `fast`, `dev` or `profiling` binary. Published numbers
  name the commit, the profile (`release`) and the counter they came from.
- Do not run the ledger's mutant modes in `release`; the points are compiled out and
  `gx-ledger` exits 2 rather than read them as missing.
- Do not build `release` when you only need a binary that runs.
- Do not commit run output, a bench report or a census count. The pins bot writes the
  derived files on main (part 3, section 6).

The mistakes behind these rules, with the pull requests that show them, are in
[Do not](../agents/do-not.md).
