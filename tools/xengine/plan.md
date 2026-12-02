# Four-seat throughput: gaussian, gorge, dirac, the third-party engine (plan)

Plan only; nothing has been built or run. Pins read: gorge `28d54c578e` (HEAD = origin/main), gaussian origin/main
`b06ac16ec4` (via `git show`), the third-party engine `bf480c7c26` (GitHub API, read as data), four-yay fleet-live `fa9523d4e2`.
Paths are `repo:path:line`. **INFERRED** marks anything not read in code.

## 1. What the existing numbers measure

**gorge/dirac** (`gorge:docs/site/performance/`), harness `gorge:scripts/xengine-bench.sh`:
- **Unit.** Games per core-second = games ÷ process CPU (user+sys, `getrusage`) of the timed window, corpus load excluded
  (`gorge:cmd/enginebench/main.go:66,240`; `gorge:dirac/cmd/dpod/main.go:344-346,461-465`). µs/turn and µs/decision are the
  same CPU over turns/decisions; decisions are counted differently per engine (`methodology.md:28-34`). Peak RSS from
  `/usr/bin/time %M` (`xengine-bench.sh:117`), corpus included.
- **Workload.** Two-seat FDN 17lands pairs A and B, and four-seat `fdc`/`fdc-sub` pods of the five Foundations Commander precons:
  40 life, deck `(g/4)%5` left out, seats rotated `g%4` (`cmd/enginebench/decks.go:149-173`). No mulligans; turn cap 300
  (`cmd/enginebench/play.go:25`, `dirac/cmd/dpod/main.go:64`). Policies are uniform random (gorge `-autopay` or manual taps; dirac
  random, always auto-pay) or each engine's bot.
- **Pinning and statistics.** `taskset` on one core, `GOMAXPROCS=1`, three reps at once on cores 26/28/30 of the owner's shared
  9950X, at a 1-minute load of 7-14. Seeds are `1+1000003*rep` (`xengine-bench.sh:226,358`), so each rep plays *different* games.
  The headline "median of six runs" pools pair A and pair B (`index.md:33`), so it mixes two workloads. Pod rows are the median of
  three (`index.md:187`).
- **Headlines (`e3f21c8fe9`).** Two seats: gorge about 55, dirac about 1,200 random games/core-s. `fdc-sub` pods: gorge 3.19
  (4,490 µs/turn), dirac 83.0 (218 µs/turn) (`index.md:179-181`).
- **One-command rerun on a clean box.**
  `git clone https://github.com/adams-shaun/gorge && cd gorge && make fetch-cards compile-cards dirac-tables && OUT=$PWD/xb CORES="2 4 6" SECS=20 PAIRS="A B fdc fdc-sub" scripts/xengine-bench.sh gorge dirac`
  (`methodology.md:105-119,178-190`; the docs' `/tmp` OUT is replaced).

**gaussian** (`gaussian:docs/bench/README.md`) publishes Callgrind `Ir` per unit, differenced at two counts, not wall time
(`methods.md:5-38`). Its gorge and dirac columns come from untracked driver copies and are "not reproducible from this
repository" (`README.md:100`).

## 2. A common workload (OWNER 12-01: two seats only; the third-party engine seats two decks. Read "four seats" below as a later row.)

**What each engine can run today.**

| Engine | Four seats, Commander | Cards | Driver today |
|---|---|---|---|
| gorge | yes: `-pair fdc` plays precons as printed | most of Forge's corpus | `cmd/enginebench`, `-start` exists via `rules.Config.Start` (`engine/rules/engine.go:108-113`) |
| dirac | yes, `dpod`; refuses 2 FDC copies (`index.md:161`) | its supported list | `dirac/cmd/dpod`; StartSpec via `dirac/zone_start.go` |
| gaussian | yes: `real_cmdr` gives every seat a commander (`crates/gx-bench/src/real_cmdr.rs:1-21`); `gx-bench --decks LIST... --play N` plays any four pasted lists (`bin/gx-bench.rs:9-12`, `real_cmdr/names.rs:422-428`). "Two of four seats" holds only for the search-sim decks (`methods.md:901`) | 6,897 of 31,593 compile (`docs/roadmap.md:61`) | `gx-bench`, `Policy::Commander` (`real_game.rs:21-34`) |
| the third-party engine | in the engine: `deal_with` with `Outside{commander, commanders, variant}` (`crates/$THIRD_PARTY_CRATE/src/lib.rs:56-66,95`); its bench seats two (`$THIRD_PARTY_PKG/src/main.rs:60-74`) | about 8,600 card files plus vanilla cards (exact support INFERRED) | `$THIRD_PARTY_PKG`, random seat |

**Decks: `fdc-common`.** Start from the five FDC precons, which are in gorge's tree and already the four-seat workload of three
engines. Each engine reports the cards it refuses: dirac `dpod -write`; gaussian `gx-bench --decks` (it keeps names in memory only,
which fits gaussian's no-names rule); the third-party engine a `--check` mode in the adapter; gorge none expected. Every refused nonland card is
replaced by its deck's basic land, as `fdc-sub` does already. A deck whose commander is refused anywhere leaves the rotation.
**Accept only if** at least four decks remain and each keeps at least 60% of its nonland cards. Otherwise fall back to gaussian's
four `real_cmdr` decks, exported as name lists outside every repository, and run the same refusal pass.

**Policy: a fixed policy is the fair one.** Each engine's own random policy is not: gorge's manual-tap random player plays about
twice the turns, dirac answers single options in place, and the third-party engine's random seat skips mana abilities (`$THIRD_PARTY_PKG/src/lib.rs:1-3`),
so random games differ in length and work. The primary policy is gaussian's `Policy::Commander`, every engine auto-paying: lowest-slot
land at first main; commander when listed; lowest-slot castable spell at postcombat main; first listed ability at most 4 a turn;
attack with everything at the lowest live opponent; never block; first target, mode or order. A slot is `seat*100 + library position after the deal` (`methods.md:538`), so the order is the cards', not the engine's. gaussian
deals; the others get the same libraries, opening hands and first player as a scripted start (the third-party engine: `shuffle=false`,
`opening_chooser`). Every seat keeps its hand. Each engine's random policy stays as a secondary row, labelled "per-engine price,
not the same game".

**Identity check.** Each driver prints a per-game digest: seed, turns, lands, casts, attackers, life totals, winner. Games whose
digests match on all four engines are "identical". The first divergence is reported, and diverging games are flagged in the row.

**What the comparison does not show.** Card coverage (a deck all four play is mostly simple cards); rules correctness (all four
may agree and be wrong); search or bot quality; start-up and card-database load (excluded from throughput, included in RSS);
two-seat play; stack-heavy play (fixed-policy games are short and creature-heavy, and may rank engines differently). Build
profiles differ: gaussian fat LTO, 1 CGU; the third-party engine release 16 CGUs, no LTO (`Cargo.toml:44-47`); Go `-trimpath`. A the third-party engine
fat-LTO build is a labelled second row.

## 3. Metrics, method, adapters

**Method, every row.** One spot box; each process single-threaded (`GOMAXPROCS=1`) and pinned to one physical core (`lscpu`: 1
thread per core). Each driver plays exactly G games from one fixed seed list, so every run plays the same games. One untimed warm
run per binary; the first 4 games in each process are discarded. 6 sequential runs per row, engine order rotated each round; the
median, min and max of process CPU over the play loop, cross-checked by `/usr/bin/time` user+sys at G and 3G, differenced. Record
load1 and core contention as `xengine-bench.sh` does. `perf stat -e instructions:u` where EC2 exposes the PMU (INFERRED), else
Callgrind for 2 games.

| Metric | gorge | dirac | gaussian | the third-party engine |
|---|---|---|---|---|
| games/s/core; turns/s/core | `enginebench -pair fdc-common -policy fixed -games G` | `dpod -policy fixed -games G` | `gx-bench --decks D/*.txt --play G --autopay --no-record` | adapter `xengine --pod D -games G` |
| games/s at N cores | N pinned processes at once, N = 1, 8, all physical cores; aggregate ÷ N | same | same | same (its `--scaling` threads, `main.rs:171`, as an extra row) |
| µs/decision | per engine only (`methodology.md:28-34`) | same | same | same |
| peak RSS | `/usr/bin/time %M`, plus a 0-game run for the database floor | same | same | same |
| bytes/state | `-row clone` bytes/op on pod roots (adapter) | `Sizeof(State)+len(cold.buf)` (`dirac/statecopy.go:19-33`; adapter test) | `gx-bench --sizes` / store+derived | `--forks` "copy a position" KB (`main.rs:259`) |
| fork µs | `-row clone` (with and without GC) | `BenchmarkCloneEDH4` (adapter) | `fork@4`, wall by two-count differencing | `--forks` state clone |
| undo µs | none (fork and drop) | none | `undo_1`, `search_mark@4` | "answer and come back" (`main.rs:261`) |
| determinism | two processes and 1-core vs N-core runs: digests byte-equal | same | same | same |

**Adapters, owner side and file.**
- **gorge** (agentctl ticket): `-policy fixed -start -games -digest`, `-pair fdc-common`, pod clone row in
  `cmd/enginebench/{play,decks,clone}.go`; `gaussian_run`, `third_party_run`, core sweep in `scripts/xengine-bench.sh`, KINDs in
  `xengine-bench-summarize.py`.
- **dirac** (gorge repo): the same flags in `dirac/cmd/dpod/main.go`; `BenchmarkCloneEDH4` and a state-bytes log in
  `dirac/benchedh_test.go`. Driver and tests only; `dirac.State` untouched.
- **gaussian** (PROTECTED `crates/gx-bench/src/`): `--autopay --no-record --policy random --start-out FILE --digest` in
  `real_cmdr/names.rs`, `playable.rs`; today `play` always records and arms the checking allocator (`playable.rs:529-565`).
- **the third-party engine** (ours, in gorge, as the mtg-kernel precedent `methodology.md:157-176`): `cmd/enginebench/scripts/xengine/third-party/`
  `xengine.rs` + `apply.py`, built as an example inside the the third-party engine checkout on the box. Nothing from the third-party engine is committed.

## 4. the third-party engine isolation (nothing runs until the owner approves this section)

**Do not use the CI spot box:** `gx-spot.sh launch` registers GitHub runners on it (`ops/fleet/remote/gx-spot.sh:18-22,56-58`).
A new verb, `perf-spot.sh`, reuses its launch, cap and watcher pattern with: no `worker.sh`, no gh auth, no credentials; the stock
Ubuntu AMI, not the baked CI image; no instance profile (as `gx-spot.sh:122-128`) and `HttpEndpoint=disabled`; a fresh key pair and
security group per launch (SSH from the owner's IP only, egress 443 only while fetching; both deleted at stop);
`ssh -o ForwardAgent=no -o ClearAllForwardings=yes -o IdentitiesOnly=yes`; hard power-off at 4 h (`gx-spot-user-data.sh:8`).

**Steps.**
1. Owner runs `aws login`. Launch on c7a.32xlarge (no SMT: INFERRED, checked with `lscpu`).
2. As user `bench`: build gorge, dirac and gaussian at their pins, then run all of their rows.
3. Create user `cbench`: no sudo, no `authorized_keys`, home mode 0700. As `cbench`:
   `git clone "$THIRD_PARTY_URL"`, `git checkout bf480c7c26`, then `cargo fetch --locked`. This downloads
   sources and runs nothing. Install the adapter.
4. Before building, verify and save as text (any surprise stops the run):
   - `Cargo.lock`: 189 packages, 175 from crates.io, no git sources; no `.cargo/config*` or `rust-toolchain` file (read 2026-12-01);
   - `cargo tree -p $THIRD_PARTY_PKG -e normal,build --locked --offline` and `cargo metadata`: every `custom-build` and `proc-macro`
     target in the graph. Expected: `build.rs` of the cards, oracle and script crates (read: repo files in, `OUT_DIR` out, no
     network) and serde_json's chain (INFERRED). Must be absent: the ai crate's `build.rs` (runs `git`), `ort` `download-binaries`
     (fetches onnxruntime at build, optional: the ai crate's `Cargo.toml:19`), C builds `ring`, `zstd-sys`, `libmimalloc-sys`;
   - grep each graph `build.rs` for `Command`, `net`, `http`, `env::var`, absolute paths.
5. Revoke all security-group egress. Then, as `cbench`, run
   `cargo build --release --offline --locked -p $THIRD_PARTY_PKG --example xengine` with rustc 1.98.0 (gaussian's pin), and run its rows.
6. Pull results as plain text only:
   `ssh box cat out/results.txt | head -c 1000000 | tr -cd '\11\12\15\40-\176' > /mnt/sata/gorge-training/perf-compare/<date>/`.
   Then stop: terminate the box and delete the key and the security group.
7. Our rows ran before the third-party engine's code existed on the box. They are also checked against the owner-box rows (ratio sanity).

## 5. Where it is reported

**One page in gorge, `docs/site/performance/pods.md`, linked from `index.md`**, next to the cross-engine wall-clock harness and
methodology. Data in `perf.json` (`pod_compare`); `docs_perf_figs.py` draws a log-scale games/core-s chart first, table in a fold.

Table columns: engine, commit and build profile; policy; games/core-s (median, min-max); turns/core-s; games/s at 8 and all cores;
peak RSS and its 0-game floor; bytes/state; fork µs; undo µs; identical-game share; determinism; load1; reproduction command.
The page header gives the instance type, CPU model, kernel and date. The page ends with section 2's "does not show".

**gaussian `docs/bench/`** gets only instruction-count rows on the same game via the manifest (new `real_cmdr_common@4` bench,
PROTECTED) and a link for wall time; its "not reproducible" caveat drops for rows whose drivers are now tracked in gorge.

## 6. Lanes (each under 2 h, in dependency order)

| # | Lane | Repo | Protected | Spot | Owner |
|---|---|---|---|---|---|
| 1 | gorge fixed policy, start, digest and `-games` in enginebench; pod clone row | gorge | no | no | no |
| 2 | dpod fixed policy, start and digest; `BenchmarkCloneEDH4` and the state-bytes log | gorge (dirac) | no | no | no |
| 3 | gx-bench `--autopay --no-record --policy --start-out --digest` | gaussian | **gx-bench/src** | no | review |
| 4 | the third-party engine adapter source (`xengine.rs`, `apply.py`, `--check`), written from its API as data | gorge | no | no | no |
| 5 | `fdc-common` census over gorge, dirac and gaussian; substitution list (needs 1-3) | gorge | no | no | no |
| 6 | Harness: `gaussian_run`, `third_party_run`, core sweep, rotation, summarizer (needs 1-5) | gorge | no | no | no |
| 7 | `perf-spot.sh` quarantine verb plus test in `ops/fleet/land/tests` | four-yay | no | no | approve design |
| 8 | Spot run per section 4, including the third-party engine's refusals feeding back into 5 | - | no | **yes** | **approve + aws login** |
| 9 | gorge page, `perf.json`, figures | gorge | no | no | no |
| 10 | gaussian `real_cmdr_common` bench row and docs link | gaussian | **gx-bench/src, baseline** | no | review |

Owner decisions: approve section 4; the combined page in gorge, instructions only in gaussian; the 60% retention threshold;
the third-party engine's fat-LTO second row.
