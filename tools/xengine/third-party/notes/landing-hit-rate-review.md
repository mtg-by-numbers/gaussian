# Adversarial Review: External Scenario Assessment & Short-Term Landing Hit Rate

## 1. First-Pass Miss Tally (Last 100 Lane PRs: `#822`–`#1018`)

Window: 100 most recent lane PRs (`#822`–`#1018`), excluding `bot/pins` and pure CI/infra/pins/pages/rebaseline PRs.

- **Landed cleanly first time (0 failures, 0 rebases, 0 ejections): 42 / 100 (42%).**
- **Landed without own rework (includes 21 innocent collateral ejections behind another PR's bench, `typebits`, `solo`, or runner failure): 63 / 100 (63%).**
- **Own first-pass misses (rework, conflict, own CI/queue fail, label block, protected hold, or closed superseded): 37 / 100 (37%)** — including 3 still `OPEN` (`#942`, `#947`, `#948`) and 3 `CLOSED` superseded (`#955`, `#920`, `#884`).

*Counts below are non-exclusive (several PRs hit 2+ causes).*

| Cause | PRs (own / collat.) | PR Numbers |
|---|---|---|
| Rebase conflict (`needs-rebase` / `merge_conflict`) | **23** (23 / 0) | `#1015`, `#1009`, `#1005`, `#1004`, `#962`, `#956`, `#955`, `#953`, `#952`, `#950`, `#948`, `#947`, `#942`, `#935`, `#932`, `#921`, `#920`, `#911`, `#904`, `#902`, `#899`, `#886`, `#874` |
| Bench regression (`bench-regress` > 2.0%) | **20** (3 / 17) | Own: `#935` (`derive_dirty1` +2.89%), `#932`, `#920` (+37.18%). Drift cascade: `#1015`, `#1014`, `#1013`, `#1012`, `#1010`, `#1009`, `#1008` (`search_mark@8` +2.08% until `#1016`), `#956`, `#954`, `#952`, `#949`, `#904`, `#899`, `#889`, `#888`, `#886`, `#874` |
| Lane-claims check (`lanes.py` / `lane:cr`) | **11** (11 / 0) | Failed CI: `#984`, `#948`, `#947`, `#942`, `#902`. Blocked pending `lane:cr` label (pre-`#990`): `#993`, `#992`, `#989`, `#988`, `#987`, `#985` |
| Compile break after merge (`E0063` / `E0046` / Bazel) | **6** (5 / 1) | `TriggerRow.filter` (`E0063`): `#1015`, `#1009` (collat. `#1010`). `Program::subtype_types` (`E0046`) + missing `subtypes.txt`: `#948`, `#947`, `#942` |
| Scenario / semantic / mutant / word-claim | **5** (5 / 0) | `#1005` (`no_cost` broke 7 scenarios), `#961` (`word_claims`), `#950` (2 goad mutants survived), `#902` (CR 608.2f batching on rebase), `#899` (`real_commander_c`) |
| File cap / ratchet (`too_many_lines` / `file-length`) | **4 CI** (+3 pre-push*) | CI: `#999`, `#962`, `#958` (`resolve.rs::run`), `#896` (`layout.rs`). *Pre-push 750-line refusals leave no GitHub run, corroborated by `#960` and pure-move splits in `#953`, `#958`, `#962`, `#982`, `#983`, `#992`. |
| New lint / derived pins / alloc install check | **4** (4 / 0; +4 col.) | `typebits`: `#895`, `#947` (collat. `#896`, `#931`, `#941`, `#943`); derived pins: `#934`; `install-check`: `#886` |
| Protected path edited without sign-off | **3** (3 / 0) | `#948`, `#947`, `#942` (`crates/gx-bench/src/*` stack parked `needs-owner`) |
| Closed superseded (stacked on unmerged PR) | **3** (3 / 0) | `#955` (in `#961`), `#920` (in `#921`), `#884` (in `#894`) |
| Infra / `solo` / toolchain / runner flake | **7** (0 / 7) | Runner Bazel flag: `#1002`; `solo` behind `#925`: `#1001`, `#953`; morning toolchain/timeout outage: `#901`, `#900`, `#889`, `#874` |

---

## 2. Attack on the External Scenario Assessment

The assessment inflates yield, misstates corpus structure, and targets the wrong bottleneck.

### Unsupported and double-counted numbers
1. **"One card each" is false.** Across 29,865 third-party scenario files (21,800 citing a CR rule), the mean is **5.25 distinct non-basic cards per scenario**: **96.5%** (28,807) use ≥2 non-basic cards and **87.1%** use ≥3; only 3.5% (1,035) use one. Stand-in authoring cost is ~5× higher than implied.
2. **"26% yields 200–250 gap rule ids" is a unit-mismatch fallacy.** Multiplying a per-scenario sample rate (26% of n=50; 95% CI ±12%) by 910 rule IDs ignores extreme Zipf skew. Against our 3,329-ID pin (`tools/spike/cr-ids.txt`), the corpus cites 1,422 unique IDs: **41 are absent from our CR edition**, leaving 1,381 pinned IDs and **854 gap IDs** (no scenario, or `partial`/`not-impl`). Across those 854 IDs (19,196 citation edges), the **top 10 IDs hold 28.6%** of citations and the **top 50 hold 55.0%**, while **30.6% (261/854) have ≤2 scenarios**. Sampling scenarios hits high-frequency core rules (`608.2b`, `603.2`, `115.1`, `701.21a`, `700.4`), not the tail of 273 `702.x` keyword subrules.
3. **Gap and mutant counts double-count already-covered IDs.** Of the 854 exact-pin gap IDs: **59 already have scenarios and mutants** (7,577 citations of `partial` engine gaps where adding scenarios changes nothing), 18 are `n/a`/`unobservable`, and **0 scenario-less gap IDs have an existing mutant**. The claimed "114" counts already-covered `partial`/title IDs, not gaps ready to prove.

### Real per-scenario cost (audit of the 5 untried sample files)
Checking all five files in `third-party-sample/` against `gx-scenario` and `gx-core`:
- **`702/a-flashback-spell-is-exiled-as-it-leaves-the-stack.scn` (`702.34a`):** **Fails on our engine today.** `cast::origin::leave_to` is called only in `resolve.rs:562`; `Opcode::Counter` (`exec.rs:885-893`) hard-codes `zone::graveyard(owner)`, so countering `@first` fails `zone @first exile`. Lacks a mutant.
- **`701/scry-two-one-to-the-bottom.scn` (`701.22a`) and `701/surveil-two-at-your-upkeep.scn` (`701.25a`):** **Vacuous assertions.** Both fill the library with 7 identical `"Filler Card"` copies, while `observe.rs:322-333` (`library_top`) compares **card IDs**, not slots; `library p1 @b @c` and `library p1 @top` pass even if `SCRY`/`SURVEIL` does no reordering. Neither has a mutant.
- **`113/an-ability-on-the-stack-outlives-its-source.scn` (`113.7a`) and `700/a-sacrificed-creature-dies.scn` (`700.4`, `701.21a`):** `113.7a` and `701.21a` **already have passing scenarios and mutants on `main`** (`scenarios/113/`, `scenarios/602/`); `700.4` lacks a mutant.

**Net ledger gain across all five samples: 0 rule IDs.** Real per-rule cost is re-citing against our pin, authoring 2–5 distinct stand-in defs (avoiding duplicate card-ID bugs), fixing uncovered engine bugs, writing a mutant (`#822`), and surviving `gx-scenario` rebases.

### Verdict
**"Proven" count is NOT the bottleneck for landing new functionality.** Zero of 100 lane misses came from lacking scenario ideas. The 2-lane tooling plan improves only the evidence count, and 55–70 conversion lanes would *increase* `gx-scenario` conflict and mutant churn, **lowering** hit rate. **Spend the effort on the landing-rate fixes below instead.**

---

## 3. Ranked Short-Term Actions (< 1 Week) to Raise Hit Rate

Ranked by **(misses prevented / 100 PRs) ÷ (lane effort)**.

1. **Single local pre-flight check in `prep.sh` & briefs** *(~20–25 misses / 1 lane; protected: **No**)*
   - **Removes:** lane-check (11), cap/ratchet (4+3), pins/typebits/alloc (4), late protected edits (3).
   - **Change:** Add `tools/orch/preflight.sh` (invoked by `prep.sh` and `brief-builder.md`, <15s): `ratchet.py`, 750-line check on changed `.rs` files, `lanes.py` vs `origin/main`, `pins.py --base origin/main`, `typebits.py`, `CODEOWNERS` diff guard (aborting without sign-off), and `gx-alloc --test install`.

2. **Pre-PR gated bench check on all 14 rows + +1.5% main drift alarm** *(~10–20 misses / 1 lane; protected: **No** in `prep.sh`/brief; **Yes** only if `.github/` alert added)*
   - **Removes:** own bench regressions (`#935`, `#932`, `#920`) and queue stalls (`#1008`–`#1015`, `#949`–`#956`).
   - **Change:** Require `python3 tools/bench/regress.py --changed-since origin/main` (all 14 gated rows vs `bench-baseline.json`, replacing 4-row-vs-main checks) when touching `gx-bench`'s graph, plus warn in orchestrator ticks when `main` exceeds +1.5%.

3. **De-collide hot files & make cross-file structs merge-safe** *(~15–20 misses / 2–3 lanes; protected: **No**)*
   - **Removes:** conflicts in `exec.rs` (1,377 lines), `activate.rs` (799), `ce/part.rs` (749), `ce.rs` (743), `layout.rs` (733), `lower.rs` (732); `resolve.rs::run` ratchet (3); `TriggerRow`-style `E0063` breaks (`#1009`/`#1015`).
   - **Change:** Split `resolve.rs::run`, `activate.rs`, `ce/part.rs`, and `exec.rs` arms into per-family child modules with one-line table registration (all <600 lines); add `#[derive(Default)]` + `..Default::default()` (or constructors) to cross-file structs (`TriggerRow`, `Row`, `Def` sub-structs), mirroring `#993`.

4. **Merge-group dry-run compile & scenario-differential check on rebase** *(~8–10 misses / 1 lane; protected: **No**)*
   - **Removes:** post-merge compile breaks (`E0063`/`E0046`: `#1015`, `#1009`, `#942`/`#947`/`#948`) and semantic breaks (`#1005`, `#950`, `#961`, `#899`).
   - **Change:** After `prep.sh` rebases onto `origin/main` (and dry-merges queued PR heads in a scratch ref), run `cargo check --workspace --all-targets` and `cargo test -p gx-scenario --test corpus --test word_claims` when touching core/view/scenario.

5. **Forbid unapproved branch stacking & enforce `lanes.toml` prefixes** *(~5–6 misses / 0.5 lane; protected: **No**)*
   - **Removes:** superseded closes (`#955`, `#920`, `#884`) and non-`agy-*` lane misses (`#942`/`#947`/`#948`).
   - **Change:** Brief clause banning branching from unmerged PRs outside owner stacks and requiring `agy-*` prefixes.

6. **Targeted external-corpus edge-case lookup for active engine lanes (not import)** *(catches silent engine bugs like `exec.rs:885` / 0.5 lane; protected: **No**)*
   - **Removes:** latent rule bugs in newly edited mechanics before PR (as `702.34a` caught `Opcode::Counter` missing flashback exile).
   - **Change:** Read-only lookup script returning 3–5 edge-case summaries for the CR IDs a lane edits as a pre-PR test checklist—no mass import, no 55-lane churn.

---

## 4. Dropped Suspicions

- **External licence risk:** Top-level `LICENSE` is plain Unlicense; legal risk is not why mass import loses.
- **Missing DSL parser words in the 5 samples:** `alt-cost`, `out-of-combat`, `library`, `source import`, and `as flashback` all parse today (`dsl.rs`, `stmt.rs`, `cr2_costs.rs`); the sample bugs are engine/semantic.
- **`multiplayer.txt` or `unobservable.txt` disqualifying the 5 samples:** Checked both files—none of the 5 sample CR IDs require 4 seats or are unobservable.
- **Rust test flakiness driving rework:** Zero non-deterministic Rust test flakes occurred across 100 lane PRs; the 7 infra failures were runner/Bazel-9 flag/toolchain/`solo` issues.
- **`lower.rs` `VERSION` collisions continuing:** `#952` replaced `VERSION` with file hashing, eliminating the `#899`–`#921` conflict class.
- **`Program` trait additions still breaking implementors:** `#993` added neutral default bodies to `Program`, preventing repeat `E0046` breaks.
- **Real-deck bench rows still gating merges:** `#977` moved real-deck rows to report-only; remaining stalls (`#1008`–`#1015`, `#935`) hit synthetic rows (`search_mark@8`, `derive_dirty1`).
- **Rule-map status column still capping `gx-ledger`:** `#1006` decoupled `gx-ledger` from the reference status column (`ledger.rs:58-60`).
- **`op MOVE @x exile` missing third operand:** `ops.rs:155-164` defaults `Slot::Cause` to `Cause::Effect`.
- **Auto-rebase cancelling green runs:** `#964` fixed cancellation; remaining `needs-rebase` hits are real hot-file conflicts.
