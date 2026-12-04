# How players and bots talk to an engine

Every rules engine stops, lists what a player may do and waits for an answer. This
page surveys how that exchange looks in gaussian, gorge and three other open interfaces, then covers the harness that lines gaussian up with gorge decision by
decision: every interface difference it has to bridge, what bridges it on main today,
what is still open and what is planned.

<figure class="strip"><ol>
<li><b>Engine stops</b><span>lists what is legal</span></li>
<li><b>Prompt</b><span>options with ids or codes</span></li>
<li class="hi"><b>Answer</b><span>a client or bot picks an id, an index, a list</span></li>
<li><b>Server check</b><span>seat, prompt, legal</span></li>
<li><b>Engine applies</b><span>rules, one store</span></li>
</ol><figcaption>Every interface runs one loop: the engine poses a prompt, one seat answers, the server checks it, the engine applies it.</figcaption></figure>

The three engines differ in the unit of the exchange and in what the client sees of the
rest of the table, not in the loop. A page on [gaussian's wire](10-wire-protocol-and-clients.md)
and one on [its reference server](11-anatomy-of-a-reference-server.md) cover gaussian in depth.

<div class="stats cols3"><a class="stat" href="#5-how-close-the-two-engines-play"><span class="stat-q">Identical games, canon-fixed</span><span class="stat-v">17</span><span class="stat-u">of 200 seeds, end to end</span><span class="stat-c">gaussian vs gorge, 9c41c8e36</span></a><a class="stat" href="#5-how-close-the-two-engines-play"><span class="stat-q">Identical games, canon-heuristic</span><span class="stat-v">2</span><span class="stat-u">of 200 seeds</span><span class="stat-c">same run</span></a><a class="stat" href="#5-how-close-the-two-engines-play"><span class="stat-q">Identical games, canon-random</span><span class="stat-v">0</span><span class="stat-u">of 200 seeds</span><span class="stat-c">same run</span></a><a class="stat" href="#4-what-is-planned-and-what-is-open"><span class="stat-q">Planned bridge briefs</span><span class="stat-v">5</span><span class="stat-u">queued, none merged</span><span class="stat-c">read 12-04</span></a><a class="stat" href="#3-the-bridge-difference-by-difference"><span class="stat-q">Canonical decision kinds</span><span class="stat-v">9</span><span class="stat-u">priority, mulligan, attack, block, choose, order, arrange, division, unless</span><span class="stat-c">docs/hld/26-policies.md</span></a></div>

Read from gaussian `origin/main` at `1193a218d` (2026-12-04) for the code, tooling and
design pages. Agreement numbers are from the 12-04e cross-engine run at gaussian
`9c41c8e36`: four seats, the four substituted decks, 200 seeds per policy, gaussian
leading, optimized (release) builds on both sides. The gorge and cantrip-rs sections read
their sources and documentation on 12-04 and ran nothing.

## 1. How each engine is driven

A **decision** is a moment the engine hands one seat a list of options. Five interfaces
compared: gaussian, gorge, a two-seat Rust kernel built for training (mtg-kernel),
cantrip-rs, and SpellBench v2, a published agent protocol gorge speaks. ManaBrew, a
published client protocol for humans, is a sixth way in to gorge.

<details>
<summary>Full table: how each engine is driven, 6 rows</summary>

| | gaussian | gorge | mtg-kernel | cantrip-rs | SpellBench v2 |
|---|---|---|---|---|---|
| Unit | one decision, 6 kinds | one decision, 13 kinds | one `Action` per step | one typed request | one candidate id per step |
| Multi-picks | one pick each | a set of indices | one pick each | a set | substeps, then finish |
| Option identity | action code | index plus `seq` | index plus stable id | request id | dense id plus echo |
| Paying | autopay or window | plans or window | at priority | pay window | engine autopay |
| Seats | 2 to 4 | 2 to N | 2 | 2 to 8 | 2 |
| Wire | JSON lines, HTTP | HTTP, stdio | JSONL, WASM | stdio, WebSocket | NDJSON |

</details>

<details>
<summary>Full table: 16 aspects by engine and protocol (column order: gorge, SpellBench v2, mtg-kernel, cantrip-rs, gaussian)</summary>

| Aspect | gorge | SpellBench v2 (as gorge speaks it) | mtg-kernel | cantrip-rs | gaussian |
|---|---|---|---|---|---|
| Entry points | Go: `game.Engine`/`game.Game` (`New`, `Pending`, `Submit`, `Fork`, `Replay*`); `seat.Seat.Decide(ctx, view.View, decision.Decision)`; `bots.Register` | NDJSON roles: engine (`hello`, `reset`, `step`, `validate_deck`), agent (`hello`, `game_start`, `choose`, `game_over`) | Rust: `engine::step(&mut GameState, Action)`, `advance_until_decision`; JSONL `reset`/`step` binaries (`kernel_rl_env`, `kernel_limited_env`); `agent_bridge_v1` (SpellBench v1); WASM reactor | Rust: `deal_with(...) -> Game`, `Game::run`, `pending`, `answer(request, player, Answer)`; native host JSON over stdio (`NewGame`, `Answer`, `Check*`, `View`); C# server over WebSocket | Rust: `gx_core::control` `step`/`apply`; `gx_policy::Policy::choose`; JSON lines over TCP (`gx-server`); HTTP+SSE (`gx-web`) |
| Unit of interaction | prompted decision, answered by an `Intent` of option indices (pull: `Pending` then `Submit`) | prompted decision, one `candidate_id` per `step`/`choose` | prompted decision; `Action` value in-process, `selected_index` + `stable_id` on the wire | prompted request (several may be outstanding), typed `Answer` | prompted decision, one action code (core); several ids for a declaration (wire) |
| Decision vocabulary | 13 kinds + option-kind words (`engine/decision/decision.go`) | 29 candidate kinds, closed `vocab_*` words | 33 `Action` variants; ~25 neutral semantics in v1 bridge | 29 `RequestKind`, 21 `Answer` variants | 6 `DecisionKind` x 10 `Topic`; canon: 9 kinds |
| Grain of multi-picks | one decision, set answer (`choices[]` within `min`/`max`; `rest` for arrange) | split into a group of substeps, one pick each, `finish_*` to stop | one pick per step (`remaining`, `can_finish`); groups of substeps on the wire | set answers (`Cards`, `Targets`, `Attack`, `Block`), partial selections judged by `Check` | one pick per decision in the core (D16); a declaration may be answered all-or-none on the wire |
| Option identity | index into `options`, guarded by `seq` | `candidate_id` (dense index) + `semantic_echo`, guarded by `expected_step` | `selected_index` + `stable_id` hash, guarded by `expected_step` | `RequestId`; `OptionId` for priority/payment rows | engine action code (stable across lists), guarded by `tag` |
| Mana payment | auto-pay plans (`PaymentActions`, `Intent.Payment`/`Announce`) or a manual mana window | `engine_autopay`, or `activate_mana_ability` candidates | mana abilities offered at priority; pool-based | `PayCosts` prompt, X/kicker by `AnnounceAnswer`; unpayable announce is taken back (CR 601.2h, 733.1) | autopay, or a mana window (`Topic::Mana`, `DONE`) |
| State a client sees | `view.View` per seat (+ omniscient/public visibilities); event log redacted per seat | `observation` of the acting seat only, at its decisions; no events | `ObservationV5` (redacted, versioned per card family); v1 bridge sends counts only + raw extension | `PlayerView` per seat each step, `Events` per seat; optional public view | `view` + `defs` (card definitions once per seat) + per-seat `update` events |
| Hidden info | `view.ProjectFor`, `RedactEvents` (state-aware) | per-viewer HMAC object ids that change on zone change and on every look; hidden candidates sorted by (name, id) | redacted observations; native arena ids leak identity, so the upstream v2 adapter re-mints ids | per-seat handles; a cast in progress is told to nobody until done (CR 601.2i) | one rule, `view::visible` over the `known` mask; slot only for a hidden object |
| Randomness / replay | `Config.Seed`; event log + accepted intents replay to a golden hash chain | `game_secret` seeds the engine; host computes a SHA-256 digest chain over the engine channel | `env_seed`, SplitMix64 in state; same-seed transcripts byte-identical | seed + answers; "nothing in it is a snapshot" | setup seed + answers (`export`); session event hash chain |
| Undo / fork | `Fork()` (engine clone); undo = rewind by `ReplayTo` | `rewind: false` (gorge); HTTP seat has `undo` | `GameState::snapshot`/`restore` (full clone, copy-on-write arena) | `fork_for_search`, `checkpoint`/`goto`/`rollback` tree, `reseed`, `rebind_hidden` + `ask_again` | journal marks (`UndoTarget`), `gx-search::fork`, `determinise::Redeal`; no undo on the wire |
| Bots and search | `seat.Seat` in-process; registry with caps (`Env`, `Search`, `NeedsAutoPay`, `MaxSeats`); out-of-process via HTTP, SpellBench, `gorge-agent/1` | an agent is a process per seat | Python RL client over JSONL; native trainer in-process | `cantrip-ai-host` mirrors games, searches forks; C# bots via `GameClient` | `Policy` trait over `SeatView`; `ClairvoyantPolicy` separate; `gx-search` |
| Timing / priority | stops at every priority window; ManaBrew `pass until` rule is server-side auto-pass | whatever the engine poses | schema 1 suppresses priority windows; schema 2+ engine windows | every window; client-side `AutoPass` presentation | every window; single-option decisions elided only in canon traces |
| Transport | in-process Go; HTTP+SSE; ManaBrew HTTP+SSE; SpellBench stdio and HTTP; `gorge-agent/1` stdio/unix socket | stdio NDJSON (HTTP extension in gorge) | stdio JSONL; WASM `engine_call` | in-process Rust; native host stdio JSON; WebSocket + MessagePack (C#) | in-process Rust; TCP JSON lines; HTTP/1.1 + SSE |
| Versioning | `protocol.Version` 1, closed kinds, golden files; Go API unversioned | protocol string + `protocol_minor`; `x_` extensions | `schema_version` 1..6 chosen by process flag; nested policy V5 | protocol version integer (230+ in docs), handshake refuses older clients | `v` 1; action-code layout and IR schema not on the wire |
| Seats | 2..N; Commander 4 | exactly 2 (`p0`, `p1`) | exactly 2 (`players: [PlayerState; 2]`) | 2..8 (`MAX_SEATS`), Commander flag | four-seat store headline; 2 or 4 in the xengine driver |
| Card data | Forge scripts compiled to IR (corpus outside the repo) | card names, NFC; `card_pool_identity` | hand-written registry (`KERNEL_CARDDB_HASH`) | hand-written card crates (`cantrip-cards`) | IR from the oracle-grammar front end; names only at the edge (`defs`) |

</details>

Pins read, all read-only: gorge `28d54c578e`, mtg-kernel `15f551ce0a`, cantrip-rs
`bf480c7c26`, gaussian `e11d4d05b`. ManaBrew is a protocol published by someone else: gorge
serves a seat over it (`gorged -manabrew`), with one `prompt` per open decision and a full
`gameView` each time, never a patch. Gaussian does not speak it.

## 2. What every engine shares, and where they split

All of them run the shared loop in the picture above: setup, the engine poses a closed
list to one answerer, the client answers with a reference into that list plus a guard against a
stale answer, and a refused answer changes nothing. Each client sees a redacted per-seat
projection and never the store. A whole game is (setup, seed, ordered answers), which every
engine replays.

Where they split, and why it matters to a bot, a human client or a lockstep run:

- **Grain.** Neutral and search engines pose one pick per step; human-facing ones answer a whole
  declaration at once. Lockstep needs the first, so the canonical form forces it.
- **Option identity.** A stable code lets traces and bot features carry across engines; a bare
  index needs a staleness guard.
- **Payment** is the least portable part. Each engine hides it behind autopay or poses its own
  window, and two legal payments leave different states.
- **Seats.** Neutral surfaces are two-seat; gorge, cantrip-rs and gaussian are N-seat.
- **Hidden identity** is where interfaces leak: a stable id lets an observer follow a card
  across a shuffle, so SpellBench mints ids per viewer.
- **Undo and forks** matter to search and are absent on gaussian's wire.

SpellBench v2 is close to a minimal common interface, with the two-seat limit lifted: a session
with a capability profile, a decision of a kind with candidates, a per-seat projection and a digest.
Gaussian's canonical form is the lockstep subset of it. It lacks a handshake, names and
per-viewer ids; those are a front end away, not an engine change.

## 3. The bridge: difference by difference

The harness plays the same deal on both engines and compares each side's trace. Both
engines translate every decision into one **canonical** form: a sorted list of 64-bit
actions naming objects by deal id, a fixed set of decision kinds, and a hash of the visible
state at each sync point. One shared policy picks an index. The first line where the traces
differ is the first difference, and it gets a class.

![Of nine interface differences, five are bridged on main, two are planned and two are open.](img/19-bridge.svg)

Green is on main, blue is planned, amber is open. Each row is a place the two engines would
disagree with no harness at all.

### What is bridged by construction

- **Object identity.** A dealt card is `16 + seat * 128 + position`; a created object is
  `0x4000 + n` in creation order. Gorge's driver mints created refs in its own id order
  (merged, #1677); the created-ref class is 0 at the newer driver.
- **Randomness.** Gaussian deals once into a start file and every engine plays that deal. A
  random result after the deal is logged as a `chance` exception and excluded.
- **Grain.** A one-option decision is elided and counted, and `k` counts only posed
  decisions, so the two engines' different internal asks never shift the numbering.
- **Hidden cards.** A shared facts file and one bot view feed the heuristic policy. Policies
  see only canonical options, never the engine.
- **Game over.** When a seat leaves, the projection hides everything it owns (CR 800.4a),
  even though gaussian's store keeps it. Merged (#1967); it turned 19 games into identical games.

### Payment, in one paragraph

Two legal payments for one locked cost are both correct, so a payment difference is noise.
The canonical rule picks the set with fewest creature sources, then fewest sources, then
lowest refs. Gaussian's adapter pays that set. Gorge's driver, with `-pay-min`, announces the
cast and drives the mana window to the same set, instead of taking the engine's plan. A
`--payment follow` mode instead replays the leader's payments exactly. Residue is still open:
20 / 1 / 69 first differences in the newer run, which a diagnosis brief (XE-P1) will read.

## 4. What is planned and what is open

Another team is implementing these briefs now. None is merged on origin/main at the commit above.

| Brief | What changes | State |
|---|---|---|
| XE-D1 | One verb builds the gorge driver from main's gorge-side files and stamps the commits; the runner defaults to it | planned |
| XE-A1 | Gaussian poses scry and surveil as `ARRANGE` (a destination per card, then the order), not a pick and done (CR 701.22, 701.25) | planned |
| XE-A2 | "Unless you pay" as `UNLESS` (`PAY` / `DECLINE`) and divided damage as `DIVISION` (CR 118.12, 601.2d) | planned, after XE-A1 |
| XE-N2 | Report only: does the 7-cost cast gorge offers and gaussian omits still show a closed conditional-mana issue (CR 605.3a)? | in progress |
| XE-P1 | Report only: bucket the payment and projection residue by rule | in progress |

The adapter side of `ARRANGE` is the largest open gap. The contract in `canon.rs` already
defines it and gorge's driver speaks it, so gaussian is the side that changes.

Open and not planned here, all on gorge's side and handed back to its owner: a cast with an
alternative cost that gaussian offers and gorge omits (CR 107.1b, 601.2f), `{X}` casts that
gorge's planner prices differently, creatures leaving combat at the start of the end-of-combat
step (CR 511.3), and the commander zone while an ask is pending (CR 903.9a).

## 5. How close the two engines play

Counted over the first difference in each game, at the newer gorge driver (200 games per
policy, none excluded). A game with no difference is identical. Tagged `9c41c8e36`.

![Sequence differences lead under fixed and random play; under the heuristic, bot-view fields lead with 104 of 200.](img/19-classes.svg)

Three things stand out. Under `canon-heuristic` most first differences are bot-view fields
(104 of 200), mostly combat state and the command zone, so the heuristic reads a slightly
different board. Under `canon-random` payment is large (69) because those games run about
61 turns. Under `canon-fixed` the sequence class (92) is mostly a different decision kind posed for
scry, surveil, unless and division, which XE-A1 and XE-A2 target; 57 are the kind field alone.

<details>
<summary>Full numbers: the like-for-like run, same older gorge driver</summary>

| Policy | Compared | Excluded | Identical | Mean first-difference depth |
|---|---:|---:|---:|---:|
| canon-fixed | 155 | 45 | 17 | 0.454 |
| canon-heuristic | 175 | 25 | 2 | 0.338 |
| canon-random | 133 | 67 | 0 | 0.193 |

"Excluded" is a game the gorge driver stopped at its first scry, division or unless because
that driver had no encoder. The newer driver has the encoders (#1644, #1739, #1823); its identical counts are 19 / 2 / 0 with
200 games compared per policy.

</details>

## 6. Other engines

- **gorge's own second engine, dirac**, is gorge's machine-learning engine. It is compared
  alongside gorge in the same harness and speaks the same canonical form.
- **cantrip-rs**, a public-domain Rust engine, is the third-party engine of the harness: a
  two-seat driver and canonical adapter live under `tools/xengine/third-party/`. It builds only in
  a quarantine box, never on a development machine, and it accepts the fixed and random policies
  but not the heuristic. A pair run against it is open and quarantine-only.
- **mtg-kernel and SpellBench v2** are surveyed above from their sources. Main's tooling does not
  drive either in lockstep; gorge speaks SpellBench v2, and gaussian does not yet.
- **Forge and XMage** appear only as gorge's own oracles, which gorge's documentation
  describes. Main's tooling does not drive them.

## Where it lives

<details>
<summary>Where it lives: files</summary>

- Canonical contract: `crates/gx-oracle/src/canon.rs`, `trace.rs`; design `docs/hld/26-policies.md`.
- Gaussian adapter: `crates/gx-bench/examples/xengine/canon_adapter.rs`, `canon_decisions.rs`, `canon_mana.rs`.
- Gorge driver: `tools/xengine/gorge-side/files/cmd/enginebench/canon_decide.go`, `paymin.go`.
- Comparer: `tools/xengine/parity/parity.py`; run flags in `tools/xengine/README.md`.

</details>
