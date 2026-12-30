# CR 701 Keyword actions: choices, faces and variant formats

Three kinds of keyword action live here. Choice-driven actions (vote, face a
villainous choice) are `Choose` frames that collect every player's choice in
order and then branch. Face actions (transform, convert, manifest, cloak,
manifest dread) are `SetFace` and `TurnFaceDown` events that change the
face byte of an object, which `chars` reads first
([copies, faces and merged permanents](../hld/11-copy-faces.md)); meld is not
built yet (#90). Variant-format
actions (planeswalk, set in motion, abandon, assemble, Attractions) act on
seat-level variant zones. Terms: [glossary](../glossary.md).

## Mechanism

![Flow for CR 701 from VOTE op to ZoneMove to battlefield face down: 2/2 face-down chars: 10 boxes, coloured steps, decisions and stores.](img/701-choices-and-faces-1.svg)

| Facet | Read | Written |
|---|---|---|
| `CHARS_BASE` | `chars` | `SetFace`, `TurnFaceDown`, `TurnFaceUp` |
| `CONTROL` frame registers | the branch ops | `Choose` |
| variant zones (planar deck, scheme deck, Attraction deck) | ops | `ZoneMove` |

Cost per transition: a vote is one decision per player; a face change dirties
one object's `chars`. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 701.27-701.27g, 701.27j | Transform: flip a double-faced permanent; not a new object; guards for non-double-faced permanents, instant or sorcery faces and timing; entering transformed with an instant or sorcery back face goes to the graveyard (701.27c, 701.27j moved here from 712 at the 2026-11-06 pin) | `gx-state::event` `SetFace` with guards; real cards: `gx-front::lower::transform` lowers "transform this", "convert this", "whenever this transforms" and "transformed", `gx-compile::routine::transform` emits `SET_FACE`; `gx-core::replace` enters-transformed replacement for 701.27j; 701.27b: scenario `a-turned-face-up-watcher-ignores-a-transform`, engine point `FaceUpHearsSetFace` (`gx-view::trig_index`) | `event` | follows 5, partial 1, unknown 1: any multi-face card can flip; 701.27g follows for a non-delayed ability (its stack timestamp against the permanent's face timestamp; a delayed ability's creation time is not read); 701.27f follows (`On::Transforms` on a `SetFace` of change transform or convert; "transforms into" also asks what the permanent is with its new face up, scenario `a-real-creature-that-transforms-into-a-human-makes-no-wolf`), 701.27j follows (`PUT_ONTO_BATTLEFIELD` with the transformed flag sends a spell with an instant or sorcery back face to the graveyard); no other guards; the moved row follows (701.27c) and is not located (701.27j); gx follows (6 scn) |
| 701.27h | A "transformed permanent" is a double-faced permanent with its back face up, a modal one too (712.1); one turned back to its front face is not one, nor is a melded or merged one | `gx-view::chars::is_transformed` reads the slot's own card and face, whatever it copies, and gives the signature bit that `Filter::Transformed` reads; scenarios `a-permanent-turned-back-to-its-front-face-is-not-transformed`, `a-real-token-copy-of-a-turned-permanent-is-transformed-until-it-turns`, `a-real-permanent-is-transformed-by-its-own-face-whatever-it-copies`, `a-real-melded-permanent-is-never-transformed`; engine points in `eng_transform` | `definition` | follows; gx partial: a merged permanent is not played (no merge producer) |
| 701.27i | "As this transforms" abilities apply while the permanent is transforming or converting | `gx-core::act::entering::turn` reads `Program::turn_entry` on `SetFace` (transform or convert) from the face turned to (after `LOST_ALL` and `RemoveAll` checks), staging counters and `Replace` entry-stage choice marks naming the live permanent (`gx-core::control::replace::entry::turn`); scenarios `as-this-transforms-counters-apply-during-the-flip`, `as-this-transforms-reads-the-face-turned-to`, `entering-transformed-is-not-transforming`, `as-this-transforms-choice-is-the-controllers`, `converting-applies-as-this-transforms`; engine points `turn-entry-after-flip`, `turn-entry-reads-old-face`, `turn-entry-on-enter-transformed`, `turn-choice-asks-proposer`, `turn-entry-transform-only` | `event` | follows: 5 scenarios on def'd test cards (no real card with "as this transforms" compiles yet); gx follows (5 scn) |
| 701.28-701.28h | Convert: transform for convertible cards, with the same guards; a permanent that can't transform can't convert; entering converted with an instant or sorcery back face goes to the graveyard (701.28c, 701.28h new at the 2026-11-06 pin) | `SetFace` with the same guards; `gx-core::replace` enters-converted replacement for 701.28h; a convert is no turn face up or down, so a `turned-face-up` watcher ignores it (701.28b, `scenarios/701/a-turned-face-up-watcher-ignores-a-convert.scn`) | `event` | follows 4, partial 1, not-impl 1: 701.28f follows for a non-delayed ability; 701.28g follows (the "can't transform" stub drops a convert too), 701.28h follows (`PUT_ONTO_BATTLEFIELD` with the converted flag); gx follows (4 scn) |
| 701.31-701.31d | Planeswalk: move to the next plane | `gx-core::control::game` planar record; single planar controller | `event` | deviates: planes kept per seat; gx unbuilt |
| 701.32-701.32c | Set in motion: a scheme becomes ongoing or acts | `control::game` scheme zone, `ZoneMove` | `event` | n/a |
| 701.33-701.33b | Abandon: an ongoing scheme leaves play | `control::game` scheme zone, `ZoneMove` | `event` | n/a |
| 701.38-701.38d | Vote: each player votes, in order | `gx-front::lower::players::vote`: a loop of choices from the controller; a vote for an object is a `Pick` of one by each player (`Pick.votes`, `gx-compile::routine::pick`), whose picks are counted for each object | `frame` | follows 4 (`gx-core::exec::votes`: the votes beyond the first); gx partial: open votes for words, colours, permanents and graveyard cards, and secret votes for words and for players (`gx-compile::routine::secret`, one hidden answer for each vote); open votes for players and secret votes for objects are refused; no scenario cites 701.38c |
| 701.40-701.40h | Manifest: top card face down as a 2/2; turning it up; entering prohibition and instant or sorcery turn-up guard | `ZoneMove` face down; `TurnFaceUp` special action in `gx-core::legal`; `gx-core::replace` drops entering `TurnFaceDown` on 701.40f; `gx-core::exec` `TURN_FACE_UP` reveals and leaves face down on 701.40g | `event` | follows 5, not-impl 3: no turn-face-up special action (701.40b to 701.40d); 701.40f follows (`Stub Cant Enter` drops the move and paired `TurnFaceDown`), 701.40g follows (`TURN_FACE_UP` reveals an instant or sorcery and skips `TurnFaceUp` / `On::TurnedFaceUp`); 701.40e and 701.58e: cards are manifested or cloaked one at a time, so `MANIFEST` (any kind) inside an open batch is refused (`ExecError::BatchNested`); gx follows (6 scn); gx partial; open subrules: 701.40b, 701.40c, 701.40d, 701.40h |
| 701.42-701.42c | Meld: two cards become one melded permanent | `ZoneMove` of both cards, cause Meld, into one melded object | `event` | follows; gx unbuilt (#90): no meld card lowers and the `MELD` op has no exec arm |
| 701.45-701.45a | Assemble: put a Contraption onto the battlefield | `gx-compile::keyword` routine over a reserved Contraption deck zone ([15](../hld/15-everything-in.md)) | `deferred` | n/a |
| 701.51-701.51c | Open an Attraction | `gx-compile` `routine/keyword_act/attraction.rs`: `OPEN_ATTRACTION` takes the top card of the Attraction deck, `PUT_ONTO_BATTLEFIELD` puts it onto the battlefield, and the act `OPENED` is written once it has entered (701.51c) | `op` | partial: no Attraction deck; gx follows (4 scn): `scenarios/701/a-real-creature-opens-the-top-attraction-of-its-controllers-deck.scn`, `scenarios/701/a-real-attraction-kept-off-the-battlefield-was-not-opened.scn`; engine points `opens-the-bottom-attraction`, `opened-though-it-never-entered` |
| 701.52-701.52a | Roll to visit your Attractions | one function, `gx-core::exec::attraction::visits`, for the turn-based action and for an effect: the acts `ROLLED_TO_VISIT` (with the result) and one `VISITED` for each Attraction of the player with that number lit up. "Attractions you've visited this turn" counts each once (the watch edge `VISITED`) | `op` | n/a; gx follows (4 scn): `scenarios/701/a-real-creature-has-its-controller-roll-to-visit.scn`, `scenarios/701/a-real-attraction-visited-twice-is-one-visited.scn`; engine points `visits-every-players`, `visited-twice-counts-twice` |
| 701.55-701.55a, 701.55c | Face a villainous choice: an opponent picks one of two outcomes | `gx-core::control::choose` chooser = that opponent | `frame` | follows 2, not-impl 1 (701.55c: no replacement adds further facings); gx partial: follows (1 scn); no scenario cites 701.55c |
| 701.55b | A villainous choice may pick an impossible option; as much as possible is done | `gx-core::exec::discard` (a discard larger than the hand discards the hand); scenario `a-villainous-choice-may-pick-an-impossible-option`, engine point `ImpossibleDiscardNothing` | `frame` | follows: a real card's choice is `gx-front::lower::flow::choose_action` to `Effect::ChooseAmongBy`; the engine point kills it; gx follows |
| 701.55d | Several players face a villainous choice one at a time in APNAP order | `gx-core::exec::each` `FOR_EACH_SEAT` from the active seat; scenario `a-villainous-choice-is-faced-in-apnap-order` (four seats, third seat active), mutant `ApnapStartsLate` | `frame` | follows: a real card's is lowered by `gx-front::lower::flow::choose_action` inside a loop over the players (scenario `a-real-villainous-choice-is-faced-by-each-opponent-in-turn`); the mutant kills it; gx follows |
| 701.58, 701.58c-701.58h | Cloak: sequential cloaking and entering prohibitions; morph and disguise turn-up | `ZoneMove` face down with the cloak profile (`face_down::CLOAK`); `TurnFaceUp` (instant/sorcery stays face down and reveals); a cloaked card with a morph or disguise cost lists two turn-ups, for that cost and, the cloak's way, for its mana cost (`gx-core::control::special`, `land::action::TURN_FACE_UP_BY_MANA`, cost key `COST_KEY_MANA`; 701.58c: `a-cloaked-card-with-morph-turns-up-either-way`, engine point `cloaked-morph-mana-way-unoffered`) | `event` | follows 2, not-impl 3: 701.58c and 701.58d need a morph or disguise cost turn-up (the special action pays the printed mana cost only); gx follows (4 scn); gx partial: scenario words only (no front-end lowering emits a cloak), and 701.58d has no disguise scenario word yet; open subrules: 701.58d, 701.58h; 701.58 itself follows (cloak-puts-the-top-card-face-down-with-ward) |
| 701.58b | A cloaked permanent turns face up as a special action by paying its mana cost; a non-creature card cannot | `gx-core::control::special::turn_up_cost` (`TurnFaceUp` special action); scenario `a-cloaked-creature-turns-up-by-paying-its-cost`, engine point `CloakedNoSpecialTurnUp` | `event` | partial: scenario-word only, no front-end lowering emits a cloak; the engine point kills it |
| 701.58a | Cloak: put a card onto the battlefield face down as a 2/2 creature with ward {2} | `ZoneMove` face down with the cloak profile (`face_down::CLOAK`) | `event` | follows: `face_down::CLOAK` sets `kw::WARD` and enforces ward {2} (CR 702.21a); gx follows (1 scn) |
| 701.62-701.62b | Manifest dread: look at two, manifest one, other to graveyard | `gx-core::exec` `MANIFEST` kind 2 (`LookAt`, `LIBRARY` choice, manifest, graveyard, `Act` trigger); the `Act` names the card put into the graveyard, two that went there are two rows of one batch, and with none it triggers all the same (`gx-core::exec`, `dread_notify`; 7 scn; mutants `DreadNamesNoCard`, `DreadTriggerSilent`) | `op` | deviates: empty library fires no trigger; gx follows (3 scn) |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows | transform guards missing; face-up special action absent; planes per seat | 701.27e not implemented, 701.27g built for non-delayed abilities; 701.40b to 701.40d and 701.58b to 701.58d have no turn-face-up. |
| Forge | [`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java#L210) (`Vote`, `VillainousChoice`, `Manifest`, `Cloak`, `Planeswalk`) | not established | One effect class per action. |
| XMage | none read | not established | |
| phase.rs | none read | not established | |

## Scenarios

| Scenario | Proves |
|---|---|
| Transform a permanent whose back face is an instant: nothing happens | 701.27e |
| An activated ability tries to transform its source after it transformed in response: nothing | 701.27g |
| Manifested creature card turned face up for its mana cost | 701.40b |
| Four-seat vote with an extra vote: tally and tie handling | 701.38 |
| Villainous choice in a four-seat game faced by two opponents: APNAP order | 701.55d |
