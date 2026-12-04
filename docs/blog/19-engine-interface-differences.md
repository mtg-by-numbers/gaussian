# How players and bots talk to a rules engine: a survey, and the bridge between two

Every rules engine stops, lists what a player may do and waits for an answer. This
page surveys how that exchange looks in gaussian, gorge and one other open-source
Rust engine, then covers the harness that lines gaussian up with gorge decision by
decision: every interface difference it has to bridge, what bridges it on main today,
what is still open and what is planned.

![The shared shape of an engine interface](img/19-shape.svg)

The three engines differ in the unit of the exchange and in what the client sees of the
rest of the table, not in the loop. A page on [gaussian's wire](10-wire-protocol-and-clients.md)
and one on [its reference server](11-anatomy-of-a-reference-server.md) cover gaussian in depth.

<div class="stats cols3"><a class="stat" href="#4-how-close-the-two-engines-play"><span class="stat-q">Identical games, canon-fixed</span><span class="stat-v">17</span><span class="stat-u">of 200 seeds, end to end</span><span class="stat-c">gaussian vs gorge, 9c41c8e36</span></a><a class="stat" href="#4-how-close-the-two-engines-play"><span class="stat-q">Identical games, canon-heuristic</span><span class="stat-v">2</span><span class="stat-u">of 200 seeds</span><span class="stat-c">same run</span></a><a class="stat" href="#4-how-close-the-two-engines-play"><span class="stat-q">Identical games, canon-random</span><span class="stat-v">0</span><span class="stat-u">of 200 seeds</span><span class="stat-c">same run</span></a><a class="stat" href="#3-what-is-planned-and-what-is-open"><span class="stat-q">Planned bridge briefs</span><span class="stat-v">5</span><span class="stat-u">queued, none merged</span><span class="stat-c">read 12-04</span></a><a class="stat" href="#2-the-bridge-difference-by-difference"><span class="stat-q">Canonical decision kinds</span><span class="stat-v">9</span><span class="stat-u">priority, mulligan, attack, block, choose, order, arrange, division, unless</span><span class="stat-c">docs/hld/26-policies.md</span></a></div>

Read from gaussian `origin/main` at `1193a218d` (2026-12-04) for the code, tooling and
design pages. Agreement numbers are from the 12-04e cross-engine run at gaussian
`9c41c8e36`: four seats, the four substituted decks, 200 seeds per policy, gaussian
leading, optimized (release) builds on both sides. The gorge and cantrip-rs sections read
their sources and documentation on 12-04 and ran nothing.

## 1. How each engine is driven

A **decision** is a moment the engine hands one seat a list of options. Engines differ in how
big that unit is.

| | gaussian | gorge | cantrip-rs |
|---|---|---|---|
| Unit | one decision, 6 kinds, `Choose` has topics | one decision, 13 kinds | one request: `Priority`, `PayCosts`, cards, targets... |
| Answer | an index into the listed codes | an `Intent` of option indices | an `Answer` value: `Act`, `Pass`, `Cards`, `Attack`... |
| Combat | one creature per decision | one declaration, built from picks | one list of attackers or blocks |
| Paying | engine autopay, or a mana window | offered plans, or announce then pay | a pay window of assign, confirm, cancel |
| Client sees | its masked seat view | a `view.View` per seat | a seat's state over a socket |
| Bot plugs in | `Policy::choose`, one `u16` | `Seat.Decide(view, decision)` | an AI crate, a host crate |

<details>
<summary>Full table: the three engines side by side, 12 rows</summary>

| Question | gaussian | gorge | cantrip-rs |
|---|---|---|---|
| Unit of interaction | A decision with a kind and a legal list in canonical order (CR 117 priority, 603.3b trigger order, 508.1 attackers, 509.1 blockers, 103.5 mulligan, a `Choose` frame) | A decision with a kind (priority, target, attackers, blockers, mulligan, modes, trigger order, optional trigger, commander zone, choose, replacement, arrange, starting player) | A request kind with a payload (priority options, a pay window, cost-payment choice, cards, targets, modes, colours, yes/no, attack, block, player) |
| How a choice is posed | Option codes with stable ids; the answer is an index | Options with indices; `Intent.Choices`, plus `Rest` for an arrange order | Typed prompts; `Answer` is a variant per prompt shape |
| Combat | Asked one creature at a time (decision 16) | Whole declaration | Whole list |
| Payment | `autopay` option; or one `Action::Mana` per step in a window | Plans (`PaymentSelection`) or an announce-then-pay window (`Announce`) | Pay window with assign-mana, confirm, cancel, X up and down |
| "Unless" and divided damage | Yes/no ask; division through a `Choose` topic | `unless` option pair; `divide` ask | `PayCost` and `DeclineCost` actions; `DamageDivision` |
| What a client sees | `SeatView`, hidden cards left out; refused if not the answerer | `view.View` for one seat; a full `gameView` per ManaBrew message | Seat-scoped state; private prompts go only to their seat |
| Hidden information | Masked by type; clairvoyant is a separate trait | Seat is handed a view, never the game | The client assembly cannot reach the rules |
| Timing | A priority decision per window | Stops at every priority window, so far more prompts than a ManaBrew client expects | Priority request; the client can auto-pass |
| Randomness | `ChanceSource` in the driver; policies draw from a pure function | Seeded engine; `RNGDraws` counted | Not read |
| Bots | `first`, `random`, `fixed`, `heuristic`, `hbot`, plus search | A registry of bots, search seats, a paired bot | An AI crate with search, belief and worlds modules |
| Wire | `hello`, answer, `resync`; refused answers | JSON frames over HTTP and server-sent events; the ManaBrew wire; two others | MessagePack prompts over a WebSocket |
| Who validates | The server, against the listed ids | The engine, against the decision | The server; client checks are convenience |

</details>

Two of those rows matter for the rest of the page. Gorge keeps a **payment plan** the
engine ranked and refuses any plan it did not offer, so a client can only pay by the engine's
choice unless it announces first. Gaussian's harness runs with autopay off and pays one
source at a time. And **ManaBrew** is a client protocol published by someone else: gorge serves
a seat over it (`gorged -manabrew`), with one `prompt` message per open decision and a full
`gameView` each time, never a patch. Gaussian does not speak it.

## 2. The bridge: difference by difference

The harness plays the same deal on both engines and compares each side's trace. Both
engines translate every decision into one **canonical** form: a sorted list of 64-bit
actions naming objects by deal id, a fixed set of decision kinds, and a hash of the visible
state at each sync point. One shared policy picks an index. The first line where the traces
differ is the first difference, and it gets a class.

![Nine interface differences and how the harness bridges them](img/19-bridge.svg)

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

## 3. What is planned and what is open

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

## 4. How close the two engines play

Counted over the first difference in each game, at the newer gorge driver (200 games per
policy, none excluded). A game with no difference is identical. Tagged `9c41c8e36`.

![First-difference classes by policy](img/19-classes.svg)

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

## 5. Other engines

- **gorge's own second engine, dirac**, is gorge's machine-learning engine. It is compared
  alongside gorge in the same harness and speaks the same canonical form.
- **cantrip-rs** is a public-domain Rust engine. This page only read its source and docs. It is
  not compared decision by decision by main's tooling.
- **A third-party Rust engine** has a two-seat driver and a canonical adapter under
  `tools/xengine/third-party/`. It builds only in a quarantine box, never on a development
  machine, and it accepts the fixed and random policies but not the heuristic. A pair run is
  open and quarantine-only.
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
