# CR 311 to 315 Nontraditional Card Types

Planes, phenomena, vanguards, schemes and conspiracies are command-zone
objects with ordinary card definitions: their abilities compile with a zone
mask of the command zone (CR 113.6p), and the variant procedures that move
them (planeswalking, setting a scheme in motion, the conspiracy start of game)
live in `gx-core::control::game`. Nothing in the core rules branches on these
types beyond the type table. Mechanisms:
[IR, program and filters](../hld/02-ir-program-filters.md),
[turn, priority and the control stack](../hld/04-control-stack.md),
[multiplayer and Commander](../hld/13-multiplayer.md). Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 311 from OutsideOrDeck to FaceDown: 3 boxes, coloured steps, decisions and stores.](img/311-315-nontraditional-card-types-1.svg)

Planar and scheme decks, vanguards and conspiracies start outside the game or in
their deck; a planeswalk, a scheme set in motion or the start of the game puts a
card face up in the command zone, where its static and triggered abilities work
through the command zone mask. Planeswalking away, an abandoned scheme or a resolved
phenomenon turns it face down, and it returns to the bottom of its deck as a new
object (311.6, 312.6); a vanguard or a conspiracy stays all game.

| Facet | Read | Written |
|---|---|---|
| `ZONE`, `FACE_DOWN` of command-zone objects | zone masks, the planar controller rule | variant ops (planeswalk, set in motion) |
| header planar controller seat | controller of face-up planes and phenomena | turn start (the active player) and leaving players |

Cost per transition: none unless a variant is on; then one command-zone scan
per turn start. No allocation: planar and scheme decks are ordinary zones.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 311 | Group title | none | `definition` | none |
| 311.1 | Plane is a Planechase card type | `gx-prog::table` card type | `table` | partial: engine-only planar decks |
| 311.2 | Planes stay in the command zone; not permanents; cannot be cast | `gx-view::cast_cand` exclusion; `gx-core::exec` move op refuses | `check` | partial: engine-only planar decks |
| 311.3 | Plane subtypes are multi-word, one subtype | `gx-front::ogram` type line reader; `gx-prog::table` planar types | `front` | partial: engine-only planar decks |
| 311.4 | Plane abilities function while face up in the command zone | `gx-compile::layout` zone mask command and face up | `compile` | partial: engine-only planar decks |
| 311.5 | The planar controller controls face-up planes | `gx-core::control::game` planar controller seat | `frame` | partial: no planar-controller concept |
| 311.6 | A plane turned face down is a new object | `gx-state::zone` incarnation bump | `event` | partial: engine-only planar decks |
| 311.7 | Chaos abilities trigger when chaos ensues | `gx-core::trigger` on `Act{ChaosEnsues}`, which the planar die's chaos face and "chaos ensues" effects emit ([15](../hld/15-everything-in.md)) | `index` | partial: engine-only planar decks |
| 312 | Group title | none | `definition` | none |
| 312.1 | Phenomenon is a Planechase card type | `gx-prog::table` card type | `table` | not-impl |
| 312.2 | Phenomena stay in the command zone; not permanents | `gx-view::cast_cand` exclusion | `check` | partial: the cast exclusion only |
| 312.3 | No subtypes | `gx-prog::table` | `table` | not-impl |
| 312.4 | The planar controller controls face-up phenomena | `gx-core::control::game` planar controller seat | `frame` | not-impl |
| 312.5 | "When you encounter" triggers | `gx-core::trigger` on `Act{PhenomenonEncountered}` ([03](../hld/03-events-journal.md)) | `index` | not-impl |
| 312.6 | A phenomenon turned face down is a new object | `gx-state::zone` incarnation bump | `event` | not-impl |
| 312.7 | A face-up phenomenon with no pending trigger: planeswalk away (a state-based action) | `gx-core::control::sba` (704.6f) | `check` | not-impl |
| 313 | Group title | none | `definition` | none |
| 313.1 | Vanguard is a Vanguard-variant card type | `gx-prog::table` card type | `table` | n/a |
| 313.2 | Vanguards stay in the command zone; not permanents | `gx-view::cast_cand` exclusion; `gx-core::exec` move op refuses | `check` | partial: the cast exclusion only |
| 313.3 | No subtypes | `gx-prog::table` | `table` | n/a |
| 313.4 | Vanguard abilities function in the command zone | `gx-compile::layout` zone mask command | `compile` | n/a |
| 313.5 | Owner and controller of a vanguard | `gx-core::control::game` sets the owner in `CHARS_BASE` and `CONTROLLER` at start | `frame` | n/a |
| 313.6 | Hand modifier changes starting and maximum hand size | `gx-core::control::game` start of game; cleanup hand size | `frame` | n/a |
| 313.7 | Life modifier changes starting life | `gx-core::control::game` start of game | `frame` | n/a |
| 314 | Group title | none | `definition` | none |
| 314.1 | Scheme is an Archenemy card type | `gx-prog::table` card type | `table` | n/a |
| 314.2 | Schemes stay in the command zone; not permanents | `gx-view::cast_cand` exclusion | `check` | partial: the cast exclusion only |
| 314.3 | No subtypes | `gx-prog::table` | `table` | n/a |
| 314.4 | Scheme abilities function while face up in the command zone | `gx-compile::layout` zone mask command and face up | `compile` | n/a |
| 314.5 | Owner and controller of a scheme | `gx-core::control::game` | `frame` | n/a |
| 314.6 | A face-up non-ongoing scheme with nothing pending goes to the bottom (a state-based action) | `gx-core::control::sba` (704.6e) | `check` | n/a |
| 314.7 | "This scheme" means the command-zone source | `gx-front::ogram` self reference | `front` | n/a |
| 315 | Group title | none | `definition` | none |
| 315.1 | Conspiracies are for limited play only | `gx-prog::format` limited deck checks; plan: [15](../hld/15-everything-in.md) | `deferred` | n/a |
| 315.2 | Put conspiracies into the command zone at the start of the game | `gx-core::control::game` start-of-game choice | `decision` | n/a |
| 315.3 | Conspiracies stay in the command zone; not permanents | `gx-view::cast_cand` exclusion; `gx-core::exec` move op refuses | `check` | partial: the cast exclusion only |
| 315.4 | No subtypes | `gx-prog::table` | `table` | n/a |
| 315.5 | Conspiracy abilities function while face up in the command zone | `gx-view::emblem::commands`: an emblem or a face-up conspiracy card in the command zone (`a-conspiracy-face-up-in-the-command-zone-changes-the-damage-of-its-owners-creatures`, engine point `conspiracy-inert`) | `view` | gx partial: static and triggered abilities; hidden agenda and the start-of-game procedure unbuilt |
| 315.5a | Abilities may change the start-of-game procedure | `gx-core::control::game` start hooks | `frame` | n/a |
| 315.5b | Face-down conspiracies have no characteristics | `gx-view::chars` face-down rule | `view` | n/a |
| 315.6 | Owner and controller of a conspiracy | `gx-core::control::game` | `frame` | n/a |
| 315.7 | Looking at your own face-down conspiracies | `gx-view::seat_view` | `view` | n/a |

## How the reference engines do it

![Rule ids per group, coloured by gorge status: 311 planes 7, 312 phenomena 7, 313 vanguards 7, 314 schemes 7, 315 conspiracies 9.](img/311-315-nontraditional-card-types-2.svg)

Every row gorge has here is partial (311), not-impl (312) or n/a (313 to 315);
the bars count those rows, none of which follows.

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | [`planechase.go#effPlaneswalk`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/effects/planechase.go), [`genesis.go#Engine.genesisDeal`](https://github.com/adams-shaun/gorge/blob/28d54c578e2addac839f9cc5b159087290a9160e/engine/rules/genesis.go) | partial for 311; absent for 312 to 315 | Planar decks exist as an engine-only setting with no planar controller; phenomena not implemented; vanguard, scheme and conspiracy rows are n/a. |
| Forge | none cited at the pin for these groups except 311 (1 id) | not established | Forge ships Planechase and Archenemy; behaviour not read for this doc. |
| XMage | none cited | not established | Not read. |
| phase.rs | cites 311 (3 ids), 312 (4), 314 (4), 315 (2) | not established | Behaviour not read for this doc. |

## Scenarios

| Scenario | Proves |
|---|---|
| Planeswalk: the old plane is a new object at the bottom; the new plane's static works at once | 311.4, 311.6 |
| The active player leaves a Planechase game: the planar controller passes on | 311.5 |
| Vanguard with +1 hand and -3 life: starting hand and life change, maximum hand size changes | 313.6, 313.7 |
| A non-ongoing scheme with no trigger pending leaves face up only until the SBA check | 314.6 |
| A face-down conspiracy is hidden from other seats and visible to its controller | 315.5b, 315.7 |
