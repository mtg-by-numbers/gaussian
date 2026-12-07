# Architecture, Representation (`rows/3`), and Offline Experiment Design

*Companion design note to [Commander Bot Iterations](./commander-bot-iterations.md). For the completed 18-model empirical benchmark validating this design, see [Offline Net & Architecture Benchmarks](./offline-net-architectures.md). See also [MCTS Matrix & Deep-Search Scaling](./mcts-matrix.md) and [Literature & Citations](./literature-and-citations.md).*

**Goal:** Eliminate the card-blind policy bottleneck (`prior=net` lost ~5 pp win share vs `prior=uniform`), push Turn 1–12 Brier below `0.750`, and establish a fast, strictly out-of-sample offline experiment loop (2–5 min/model on 4 vCPU) before launching new self-play rounds.

---

## 1. Exact Codebase Audit: Why `mlp/1` + `rows/2` Hit a Ceiling

### 1.1 `gx-encode` (`rows/2`) vs `gx-infer` (`mlp/1` Front End)

`rows/2` (`crates/gx-encode/src/rows/v2.rs`) emits 4 state blocks (`game[1×7]`, `seats[≤8×21]`, `objects[≤512×30]`, `targets[≤S/2×4]`) plus `options[≤LIST×12]`. Auditing `crates/gx-encode/src/view/object.rs` and `crates/gx-infer/src/mlp/front.rs` reveals **six concrete information bottlenecks**:

1. **Off-battlefield creatures have `power = 0, toughness = 0` (`view/object.rs`):**
   ```rust
   power: ch.filter(|_| on_bf).map_or(0, |e| e.power),
   toughness: ch.filter(|_| on_bf).map_or(0, |e| e.toughness),
   ```
   A creature card in **hand**, **command zone**, or **graveyard** has zeroed P/T in `rows/2`. The policy head cannot tell a 1/1 mana dork from a 6/6 finisher when deciding what to cast.
2. **Zero card-effect / functional-role metadata in `rows/2`—even though `CardFacts` already exists (`crates/gx-encode/src/facts.rs`):**
   `CardFacts::build(&prog, cards)` already precomputes `FaceFacts` (`mv`, `pips[5]`, `x`, `kind` bits `[CREATURE, INSTANT, FLASH, BASIC, COUNTER, TRICK, REMOVAL, LAND]`, printed `power`/`toughness`, `produces` WUBRGC, `produces_any`, `face_damage`, and up to `MAX_ABILITIES` `AbilityFacts` `[cost, mana, loyalty, attach, grant]`) once per program, with zero-allocation `O(1)` lookup (`CardFacts::get(card, face)`). `Pending<'a>` already carries `facts: Option<&'a CardFacts>`. `rows/2` never reads it.
3. **Option rows drop `ability`, `face`, `mode`, and `topic` (`mlp/front.rs`):**
   `front::OPTION` emits only 16 `u7` features: 10 coarse class buckets (`0x00..0x0f` conflates `PASS`, `KEEP`, and `MULLIGAN`), 4 subject/target kind flags, `value * 8`, and `decision_kind * 16`.
   - Two activated abilities on the same permanent (e.g., planeswalker `+1` vs `-3`, or mana ability vs sac ability) produce **100% identical option rows**.
   - Modal choices and MDFC/Adventure faces are indistinguishable.
   - No option-level mana/affordability or tactical context (`target_is_own`, `target_is_leader`, `instant_speed`, `attacker_is_lethal`).
4. **Object & edge fields recorded in `rows/2` but silently dropped by `mlp/1` (`mlp/front.rs`):**
   - `counter0..2_kind` dropped (`+1/+1`, loyalty, lore, charge counters are summed into one scalar).
   - `keywords` bits `12..31` and all of `keywords_hi` (`32..47`) dropped (only first 12 keywords read).
   - `targets` edge block (`source → target`), `attacks` (`attacker → seat/planeswalker`), and `blocking` (`blocker → attacker`) are dropped beyond raw counts.
   - `SeatFacts::commander_casts` (CR 903.8 commander tax) is computed in `view/facts.rs` but never written into `SEAT_COLS`. Untapped-land mana potential (`gx-view::mana_potential`) is not exposed.
5. **Sum-pooling saturation & coarse zone buckets (`mlp/front.rs`, `mlp/model.rs`):**
   - `mlp/1` pools all objects into `PLACES = 3` buckets per seat: `Battlefield`, `Hand`, and `EverythingElse` (lumping **Stack + Command Zone + Graveyard + Exile** into one vector).
   - `pool_sum` sums all `EMB=32` object embeddings on a player's battlefield (often 15–35 permanents in T13+ Commander, mixing lands, mana rocks, tokens, and threats) and shifts by fixed `pool = 3` (`>> 3`). The global `board` pool sums across **all 4 seats** (50–120 permanents) with the **same** `pool = 3`, saturating activations at `127`.
   - **`gx_simd::pool_max` already exists** (`crates/gx-simd/src/lib.rs`) and was unused.
6. **Tiny capacity & independent option scoring (`mlp/model.rs`, `gx-train/src/param.rs`):**
   - `mlp/1` has only **39,778 parameters** (`EMB=32`, `HID=64`, `41,216 B` as `i8` `gxnet/2`):
     `Obj(48→32: 1,568) + Seat(224→64: 14,400) + Trunk(128→64: 8,256) + Value(64→1: 65) + Option(240→64: 15,424) + Policy(64→1: 65)`.
   - Policy and Value share `Obj`, `Seat`, and `Trunk`.
   - Each legal option is scored **independently** (`Option(240→64) → Policy(64→1)`) with no cross-option context (cannot compare "cast 5-drop vs cast 2-drop" or "attack leader vs attack weakest seat" directly across the legal set).

### 1.2 Hidden Signal Already Inside Existing `iter0..iter4` `.gxtrain` Logs

Inspecting `crates/gx-log/src/train.rs` and `crates/gx-encode/src/rows.rs` reveals **two offline accelerators** (zero new self-play needed for the entire offline experiment suite):

1. **`rows/2` `.gxtrain` records already store `o.card`, `a.ability`, `a.face`, `a.mode`, `a.topic`, `keywords_hi`, `counter_kind`, `attacks`, `blocking`, and the `targets` edge block.**
   - For the fixed Commander deck pool used in `iter0..iter4`, joining `(o.card, a.face, a.ability)` against `CardFacts` offline tests ~90% of `rows/3` on `iter0..iter4` before touching `gx-encode` or running new self-play.
2. **Rich auxiliary targets already sit in `.gxtrain` frames (`crates/gx-log/src/train.rs`), previously discarded by `gx-train`:**
   - `Ending.place2: Vec<u8>` — exact 4-seat placement rank (1st/2nd/3rd/4th, doubled for ties).
   - `Ending.left: Vec<u32>` and `Ending.turn: u32` — exact elimination turn per seat and final turn.
   - `Sample.cands[].q: i64` — MCTS root Q-value for every searched candidate option.
   - Sequential `Game.samples` — chronological samples with `sample.turn` and full `seats` + `objects` cells, allowing exact computation of **short-horizon (`+K` turn) life-delta and board-power-lead targets** per seat.

---

## 2. `rows/3` Representation Design (Zero-Alloc, `#![no_std]`-Clean)

### 2.1 Extending `CardFacts` (`crates/gx-encode/src/facts.rs`)

`CardFacts::build(&dyn Program, cards)` runs once at startup (outside the core `#![no_std]` crates; `gx-prog` and `gx-view` remain 100% `#![no_std]` and zero-alloc). Extend `FaceFacts::kind` from `u8` to `u32` (`effect_bits`) by scanning `Spell.ops`, `Ability.effect.ops`, and `Program::trigger(card, face, i)` opcodes already defined in `crates/gx-prog/src/op/code.rs`:

| Bit | Flag | Compiled-IR Detection Rule (Exact, No Text Heuristics) |
|---|---|---|
| 0..7 | Existing `kind` | `CREATURE`, `INSTANT`, `FLASH`, `BASIC`, `COUNTER`, `TRICK`, `REMOVAL`, `LAND` |
| 8 | `DRAW` | `Opcode::Draw` in spell, activated ability, or trigger |
| 9 | `RAMP` | `Opcode::AddMana`, or `Search`/`PutOntoBattlefield` with land filter, or mana ability |
| 10 | `WIPE` | `ForEachObj` + (`Destroy` / `DestroyNoRegen` / `Exile` / `DealDamage` / `Sacrifice`) |
| 11 | `TUTOR` | `Opcode::Search` (non-land or any) |
| 12 | `TOKEN` | `Opcode::CreateToken` or `CreateTokenCopy` |
| 13 | `LIFE_GAIN` | `Opcode::GainLife` |
| 14 | `LIFE_DRAIN` | `Opcode::LoseLife` or `DealDamage` targeting opponent/player |
| 15 | `BUFF_PUMP` | `Opcode::AddCounters` (`+1/+1`) or `AddEffect` targeting own creature |
| 16 | `DISCARD_MILL` | `Opcode::Discard` or `Mill` |
| 17 | `RECURSION` | `Move`/`PutOntoBattlefield`/`Cast` from graveyard (`zone_code` GY) |
| 18 | `EXTRA_TURN_COMBAT` | `Opcode::AddTurn` or `AddStep` |
| 19 | `HAS_TRIGGER` | `p.trigger(card, face, 0).is_some()` (ETB / dies / attack / cast trigger) |
| 20 | `HAS_ETB` | Any trigger with `On::Enter` |
| 21 | `HAS_ACTIVATED` | `n_abilities > 0` (non-mana activated ability) |
| 22 | `HAS_STATIC` | `!p.statics(card, face).is_empty()` |
| 23 | `PROTECTION_HEX` | `kw::HEXPROOF \| kw::SHROUD \| kw::WARD \| kw::INDESTRUCTIBLE` |

Also extend `AbilityFacts` (per activated ability `i`) with `effect_bits: u16` (subset: `DRAW`, `RAMP`, `REMOVAL`, `TOKEN`, `BUFF`, `RECURSION`, `TAP_COST`, `SAC_COST`, `LIFE_COST`).

**Deck-independence guarantee:** Because `rows/3` writes these compiled-IR functional flags (not raw `CardId`s), a net trained on one set of Commander decks generalizes zero-shot to unseen cards and decks.

### 2.2 Concrete `rows/3` Feature Deltas (over `rows/2`)

1. **`seats` (+8 features → 28 `u7` features/seat):**
   - `commander_casts` (already in `SeatFacts`), `untapped_lands_count` (1 pass over `objects` with `place==BF && types&LAND && !tapped`), `untapped_mana_sources` (lands + untapped permanents with `produces != 0`), `board_power_sum`, `board_toughness_sum`, `creature_count`, `relative_life_rank` (127 if highest life, 0 if lowest), `relative_board_rank` (127 if highest total power+permanents).
2. **`objects` (+24 features → 72 `u7` features/object):**
   - **Printed P/T fallback for non-BF known cards** (`power`/`toughness` filled from `FaceFacts` when `place != BF && known`).
   - **16 functional `effect_bits`** (`REMOVAL`, `COUNTER`, `TRICK`, `DRAW`, `RAMP`, `WIPE`, `TUTOR`, `TOKEN`, `LIFE_GAIN`, `LIFE_DRAIN`, `BUFF_PUMP`, `DISCARD_MILL`, `RECURSION`, `HAS_TRIGGER`, `HAS_ETB`, `HAS_STATIC`).
   - **Mana production**: `produces_any` + popcount of `produces` colours (2 features).
   - **Counter-kind split** (4 features replacing the single summed counter cell): `+1/+1` count, `-1/-1` count, `loyalty` count, `other` counter count.
   - **Expanded keywords** (2 summary bits from `keywords` 12..47: `evasion/unblockable/menace/trample/flying` + `hexproof/ward/indestructible/shroud`).
3. **`options` (+16 features → 32 `u7` features/option):**
   - Split `0x00..0x0f` into distinct bits: `PASS`, `KEEP`, `MULLIGAN` (3 bits instead of 1 conflated bucket).
   - `ability_idx` one-hot (`0, 1, 2, 3+`), `face_is_back`, `mode_idx` (scaled), `topic` bucket (`Target`, `Announce`, `YesNo`, `Mana`, `Library`, `Plain`).
   - **From `CardFacts` for `(subject.card, a.face, a.ability)`:**
     - `opt_mana_cost` (spell MV or `AbilityFacts.cost`), `opt_net_mana_left` (`clamp(untapped_mana_sources + pool - opt_mana_cost)`), `opt_is_instant_speed` (`INSTANT | FLASH | ACTIVATE`), `opt_ability_is_mana`, `opt_ability_loyalty_pos`, `opt_ability_loyalty_neg`, `opt_is_removal_or_counter`, `opt_is_draw_or_ramp`.
   - **Tactical relation flags:**
     - `target_is_own_perm_or_self`, `target_is_leader` (target seat or controller of target permanent is the highest-life/board opponent), `subject_power_ge_blocker_toughness` / `block_kills_attacker` (for combat options).

**Memory & speed impact:** `rows/3` adds ~24 bytes/object and ~16 bytes/option in `u7` representation (~1.4× RAM of `rows/2`: <4 GB RSS for `iter4` and ~15 GB for a 4-round window). Fused `eval_view` reads `Pending::facts` in `O(1)` per object/option (~2–3 ns lookup).

---

## 3. Model Architecture Roadmap & CPU Latency Budget

All architectures preserve **`gxnet/2` format compatibility** (new `ARCH` major/name, zero changes to `gx-infer/src/file.rs`) and **100% bit-exact `i8` SIMD inference (`exact: true`)** via `gx_simd::{gemm, requant, narrow, pool_sum, pool_max}` and `gx_infer::fixed::softmax_q16`.

### 3.1 Track 1 — `mlp/2` (Set-Aware Option Context + Multi-Bucket Pooling)

1. **Dynamic dimensions from `LAYR`** (`EMB`, `HID`, `POL_HID` read at load time instead of hardcoded constants).
2. **`pool_sum` + `pool_max` pooling across 6 explicit place buckets** (`Battlefield`, `Hand`, `Stack`, `Command`, `Graveyard`, `Exile`) instead of 3 coarse buckets.
3. **Residual 2-layer Trunk + Separate Value & Policy Trunks** (decouples policy gradient noise from value trunk).
4. **Cross-Option Context in Policy Head (Set-Aware Scoring):**
   - `oh1[j] = clamp(Opt1(opt_in[j]))` for each legal option `j ∈ 0..M`
   - `opt_ctx = [narrow(sum_j oh1[j]), max_j oh1[j]]` (sum + max over all legal options)
   - `oh2[j] = clamp(Opt2([oh1[j], opt_ctx]) + oh1[j])` → `Policy(oh2[j])`

*(Empirical note from [Offline Net & Architecture Benchmarks](./offline-net-architectures.md): `mlp/2`'s option-set context gave the best Policy XEnt `0.6652` and Q-Regret `0.177 pp`, but its wide unnormalized `24*EMB` seat pooling overfit value on 1,024 games—so `opt_ctx` should be paired with `Perceiver`'s softmax-normalized encoder or `mlp/1`'s compact pools.)*

### 3.2 Track 2 — `attn/1` (Tiny Entity / Token Transformer in Exact `i8` SIMD)

Two CPU-budgeted designs tailored to Commander's variable board size (`N = 40..120`, worst-case `512`):

| Design | Token Sequence | Attention Mechanism | Params | MACs / Eval (`N=60, M=8`) | Est. AVX2 `i8` Latency |
|---|---|---|---:|---:|---:|
| **`mlp/1` (baseline)** | Pooled (`3` buckets) | None | `39.8k` | `~0.16M` | `~3–5 µs` |
| **`mlp/2-M` (`32/64`)** | 6 buckets (`sum+max`) | Option-set ctx | `~75k` | `~0.28M` | `~5–8 µs` |
| **`mlp/2-L` (`64/128`)** | 6 buckets (`sum+max`) | Option-set ctx | `~245k` | `~0.75M` | `~12–18 µs` |
| **`attn/1A` (Entity-Compressed)** | `4` seats + `N_act` (~24 non-lands; lands pooled per seat) | 1× Entity Self-Attn (`d=64, H=4`) + Option Cross-Attn w/ edge bias + Option Self-Attn | `~135k` | `~0.95M` | `~16–25 µs` |
| **`attn/1B` (Perceiver / ISAB)** | `K=4..8` learned latent board slots + `4` seats (`8..12` tokens) | Cross-Attn (`K ← N` all objs, `O(N·K)`) → Self-Attn (`d=32..64, H=4`) → Option Cross-Attn (`M ← tokens + [subj, tgt, att]`) | `49k–145k` | `~0.35–0.55M` | `~10–16 µs` |

**Why `attn/1B` (Perceiver / ISAB) won the offline benchmark:**
1. Strictly **`O(N·K)`** linear in object count `N` (never blows up on 150-token Commander boards).
2. **`K=4` latent slots + `4` seat tokens = `8` tokens** keeps self-attention virtually free (`<1 µs`) while remaining strictly **scale-invariant in `N`** across `T1–12` (`15–30` objects) and `T13+` (`90–140` objects).
3. **Exact `i8` integer attention:** `Q, K, V` via `Dense` (`u7`), `scores = Q K^T` via exact `i32` dot products, attention weights via `softmax_q16` (already in `gx-infer::fixed`) right-shifted to `u7`, and `A V` via exact `i32` accumulate + `narrow`. Zero floating point at inference.

---

## 4. Training Signal & Auxiliary Heads (Fixing Turn 1–12 Brier `0.75`)

Why was T1–12 Brier stuck at `0.752–0.761` (worse than uniform `0.750`)?
1. Terminal winner `shares` (`[1, 0, 0, 0]`) is a sparse binary outcome 15+ turns away; in T1–12, unseen library draws dominate, so the net either overfits noise or regresses toward flat `0.25`.
2. `gx-train`'s value head trained only on `shares` (or `mix:0.5` with noisy 20-sim root value), ignoring intermediate & rank information already stored in `.gxtrain`.

### Four Zero-Self-Play Auxiliary Heads (All Computable From Existing `.gxtrain` Files)

| Aux Head | Target Source (in `gxtrain/1`) | Loss | Weight `λ` | Why It Helps |
|---|---|---|---:|---|
| **1. Placement Rank (`aux_place`)** | `Ending.place2[s]` → soft target `softmax(-place2 / 2.0)` (4 seats) | Softmax XEnt | `0.5` | Dense 4-way ordering signal (1st > 2nd > 3rd > 4th); 3× more supervision bits per game than winner-only `shares`. |
| **2. Survival Horizon (`aux_surv`)** | `(left_turn[s] - sample.turn) / (end.turn - sample.turn + 1)` (1 if winner) | BCE / MSE per seat | `0.25` | Teaches early-game life/defense preservation and identifies who is falling behind before T13. |
| **3. Short-Horizon `+4T` Board/Life Lead (`aux_lead4`)** | Computed on the fly when streaming `Game.samples`: first sample `k` with `turn >= t + 4`; normalized share of `life[s] + 4 * bf_power[s] + 2 * bf_lands[s]` | Softmax XEnt (4 seats) | `0.3` | **Direct attack on T1–12 Brier**: low-variance 4-turn lookahead target teaching ramp, mana curve, and board development in early turns. |
| **4. Option Advantage / Q-Delta (`aux_opt_q`)** | `Sample.cands[].q - Sample.value[seat]` (scaled by `1 / one`) for visited options (`visits > 0`) | Huber / MSE | `0.25` | Supervises the policy trunk with *move quality* (Q-value), not just noisy 20-sim visit counts. |

All auxiliary heads are **training-only** (dropped at `gxnet/2` export—zero inference overhead).

---

## 5. Implementation Sequence (Post-Benchmark Promotion Path)

With the offline benchmark ([Offline Net & Architecture Benchmarks](./offline-net-architectures.md)) having validated **`M4e` (`mlp/1` + `rows/3` + aux + mix)** and **`M4b` (`Perceiver K=4, d=32` + `rows/3` + aux + mix)**:

1. **Step 1:** Extend `CardFacts` (`crates/gx-encode/src/facts.rs`) with the 16 compiled-IR `effect_bits` and formalize `rows/3` in `gx-encode` + fused `eval_view` in `gx-infer`.
2. **Step 2:** Add the 4 zero-self-play auxiliary heads (`place2`, `surv`, `+4T` lead, `opt_q`) + value regularization (`val_drop=0.35`, `val_smooth=0.15`, `val_mix=0.25`) to `gx-train`.
3. **Step 3:** Ship `M4e` (`mlp/1` + `rows/3`, `~9 µs` AVX2 `i8`) into live `pair` testing (`max_n=true`, `sims=200`, `prior=net` vs `prior=uniform`).
4. **Step 4:** Implement `attn/1B` (`Perceiver K=4, d=32, H=4` + option-set context `opt_ctx`, `~15 µs` AVX2 `i8`) in `gx-infer` and `gx-train` for the next self-play generation.
