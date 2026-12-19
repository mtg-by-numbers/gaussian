# CR 701 Keyword actions: information and library order

Keyword actions that look at, reveal, search or reorder cards change who knows
what and in what order cards sit, rarely where they are. They emit `Reveal`
(adds seats to an object's known-by mask), `LookAt` (adds one seat),
`LibraryOrder` (a chosen library order), `Shuffle` (through `gx-state::rng`)
and `ZoneMove` for what leaves. The known-by mask is what `seat_view` and
determinisation read, so information is a facet like any other. Mechanisms:
[events, journal and determinism](../hld/03-events-journal.md),
[state blob and cross-engine replication](../hld/12-state-blob.md). Terms:
[glossary](../glossary.md).

## Mechanism

![Flow for CR 701 from SCRY op to Shuffle: 8 boxes, coloured steps, decisions and stores.](img/701-information-1.svg)

Each event goes through `act`: replacements first, then `emit`, then triggers.
`LookAt` adds the looking seat to the `KNOWN` mask of the N cards; the
`Choose` frame splits them into top and bottom and orders each part. A search
ends with `Shuffle`, which draws from the random source, permutes the library
slots' physical fields (card, owner, commander marker) as one unit (D20) and
clears their `KNOWN` masks.

| Facet | Read | Written |
|---|---|---|
| `KNOWN` (seats that know an object) | `seat_view`, determinisation | `Reveal`, `LookAt`, `Conceal`, `Shuffle` |
| `ORDER`, and the physical slot fields under `Shuffle` | ops | `LibraryOrder`, `Shuffle`, `ZoneMove` |
| `RNG` | `Shuffle`, `Chance` | `Shuffle`, `Chance` |

Cost per transition: one event per looked-at group; `Shuffle` is a seeded
Fisher-Yates over at most 128 slots. No allocation.

## Rule map

Reference status is the reference engine's status for the rule; this engine's own status is in the CR ledger ([Compliance](../compliance.md)).

| CR | Subject | Home | Mechanism | Reference status |
|---|---|---|---|---|
| 701.4-701.4b | Behold: reveal a card from hand or choose a permanent | front `lanes/m1p_behold` (`CostPart::Behold` of a creature type); `gx-compile::routine::pay` leg `BEHOLD` in a resolving payment; `gx-core::control::activate::costs` (`yard`: a permanent the payer controls or a card in their hand, the card revealed, `Reveal`); a spell's additional cost choice in `gx-core::control::cast::costs` | `compile` | follows 1, unknown 1; gx partial: behold as an optional payment as an ability resolves (2 scn), and as one way of a spell's required additional cost ("behold a Goblin or pay {2}", `gx-compile::routine::m1p_addcost`, paid at `gx-core::control::cast::costs`; 2 scn); behold in an activation cost is refused by name (no release card has one), and 701.4b has no producer (unbuilt until a card this engine lowers refers to the beheld card) |
| 701.20-701.20e | Reveal: show cards to all players for a time | `gx-state::event` `Reveal` with a duration; "look at the top N and take" and "reveal until" compile in `gx-compile::routine::library::look` (`LOOK_AT` of the looked-at cards only, `REVEAL` to every seat); "look at the top N, take some, the rest on top or to the graveyard" (`Library::LookArrange`, front `lanes/m1p_look`, compile `routine/m1p_look`), "reveal the top N of a player's library, take any number or a passing card (a mandatory take), the rest on top or to the graveyard" (`Library::RevealArrange`, `REVEAL` of every card taken from the top, the same lane files; a take that enters with counters, the rest staying for a shuffle after: `Library::RevealArrangeCounters`, `Rest::Stay`) and "reveal until, the rest to the graveyard", from any seat's library (`Library::RevealUntilRest`, `lanes/m1p_reveal`, `routine/m1p_reveal`) on the same ops; every compiled `REVEAL` takes its seat mask from `routine::library::look::reveal_mask` (the compile toggle `reveal-to-first-seat`, mutant `RevealToFirstSeat`), proved on a real card by scenario `a-real-reveal-shows-the-top-cards-to-every-other-seat` (`known @card p2`) | `event` | unknown 1 of 6; gx partial: several cards left on top refuse (`engine:look arrange top order`) (8 scn) |
| 701.22-701.22d | Scry: look at the top N, any to the bottom, rest on top in any order | `gx-core::exec` `SCRY` op (`library/scry`): one `LookAt` row per card of the top N (shown to the scrying seat only), a `LIBRARY` `Choose` of any number to the bottom (min 0), then one pick per position where two or more cards go to the same end, then one `LibraryOrder` row per end (701.22a; a reorder, no shuffle and no zone change); a scry of 0 or of an empty library does nothing (701.22b); N is 0 to 6, a constant, for you; a library holding fewer than N cards is looked at whole, no more (`scenarios/701/scry-looks-at-only-the-cards-the-library-holds.scn`, 701.22a) | `op` | partial: several players scry one after another; N past 6 or not constant refuses (`engine:scry amount`); gx partial: follows (5 scn); no scenario cites 701.22c, 701.22d |
| 701.23-701.23j | Search: look through a zone for cards, find any number, may fail to find | `gx-core::exec` `SEARCH` op (`library`): a `LIBRARY` `Choose` over the searcher's own library's cards that pass the filter (701.23a: every card of the library is looked at with `LookAt` shown to the searching seat only, only matching cards are offered), `min` 0 unless the search names no quality and an exact count (701.23b), the finds in set register `s0`; the searcher's own library only (`engine:search another library`); proven by `SearchLooksAtMatchesOnly` (701.23a), `SearchMustFind` (701.23b) and `SearchQuantityMayFail` (701.23c, 701.23d); a real card's "search your library for a card" (the release's `AsManyAsCan` count) lowers exact in `gx-front::lower::library` (701.23c, 701.23d), which `SearchQuantityMayFail` also breaks as a wrong compile (scenario `a-real-tutor-must-find-a-card`); a real card's "search your library for any number of" lowers to count word 255, inexact, in `gx-front::lower::library` (701.23a, 701.23b: scenarios `a-search-for-any-number-takes-some-or-none` and `a-search-for-any-number-may-find-none`, engine points `SearchAnyFindsOne` and `SearchAnyMustFind` in `gx-core::exec::library`); 701.23e (found cards are not revealed) by the engine point `SearchRevealsFound` (`choose::library::deliver_picks`) on `found-cards-are-not-revealed-unless-the-effect-says-so` | `op` | follows; gx partial: follows; no scenario cites 701.23f, 701.23g, 701.23h, 701.23i, 701.23j |
| 701.24-701.24g | Shuffle: randomise a library; shuffling a library with cards outside it | `gx-state::event` `Shuffle` through `gx-state::rng`; `SHUFFLE` after a search runs whatever the search found (701.24a, 701.23b); a `MOVE` that shuffles an object into its owner's library shuffles that library even when the object is exiled instead (`gx-core::exec::zone_move`, 701.24c: scenario a-redirected-card-still-shuffles-the-library, engine point shuffle-skipped-when-redirected; no real-card lowering emits a shuffled-in `MOVE` yet, so 701.24c is proven on a scenario word); a set register's members follow their cards through a shuffle, so a search, a shuffle, then the found card on top leaves it on top (`gx-state::event::emit::sets` `follow_shuffle`, 701.24b, 701.24g: scenario a-found-card-put-on-top-after-the-shuffle-is-on-top, engine point shuffle-drops-set-members) | `event` | follows 4, not-impl 2, unknown 1; gx follows (2 scn); gx partial; open subrules: 701.24b, 701.24d, 701.24e, 701.24f, 701.24g |
| 701.25-701.25d | Surveil: top N, any to the graveyard, rest on top in any order | `gx-core::exec` `SURVEIL` op (`library/scry`): the same `LookAt` (shown to the surveiling seat only) and `LIBRARY` choice, the picked cards put into the graveyard by `ZoneMove` (701.25a: "put into a graveyard" is heard), the rest ordered on top by one `LibraryOrder` row; a surveil of 0 or of an empty library does nothing (701.25c); N is 0 to 6, a constant, for you | `op` | partial: marker set before the look; N past 6 or not constant refuses (`engine:surveil amount`); gx partial: follows (2 scn); no scenario cites 701.25d |
| 701.29-701.29a | Fateseal: scry an opponent's library | `SCRY` op with the library owner operand | `op` | follows; gx unbuilt |
| 701.30-701.30d | Clash: the controller and one chosen opponent reveal the top card, compare mana values, each may bottom it | `KeywordAct::Clash(win)` lowered by `gx-compile::routine::clash`: `CHOOSE_SEAT` of the opponent by the controller, `TAKE_TOP` and `REVEAL` for those two seats only, a `CHOOSE_MAY` each in turn order from the active player, one `MOVE_SET` to the bottom, the effects of `win` only when the controller's mana value is greater (a tie is won by nobody); the scenario crate's hand-written routine does the same | `compile` | follows; gx partial (4 scn); no front-end form yet, so no card compiles with clash (the cards are the second pull request of #4760) |
| 701.44-701.44a | Explore: reveal top; land to hand, else a +1/+1 counter and may put it into the graveyard | `gx-compile::routine::seam::explore` (`Effect::Explore`, lowered by `gx-front::lower::tokens` from `KeywordAction::Explore` for real cards): the exploring permanent's controller (`GET .., #CONTROLLER`) reveals with `TAKE_TOP` and `REVEAL`, a land `MOVE`s to the hand, otherwise `ADD_COUNTERS` and a `CHOOSE_MAY` of the same seat `MOVE`s it to the graveyard; an empty library reveals no land, so the counter goes on; also the raw-op scenarios (`TAKE_TOP`, `REVEAL`, `TEST`, `MOVE`, `ADD_COUNTERS`, `CHOOSE_MAY`); real cards: a-real-explore-puts-a-revealed-land-into-the-hand (mutant `ExploreLandCounted`), a-real-explore-of-a-nonland-gives-a-counter-and-may-bin-it (mutant `ExploreNeverBins`) | `op` | follows; gx partial (701.44 partial: its subrules 701.44b, no explore event, and 701.44d, no APNAP choice among several explorers, are unbuilt; 701.44a follows, 5 scn) |
| 701.44b | Explore: a permanent explores even if some or all actions were impossible | none built: no "explores" event for a "whenever a permanent explores" trigger to hear | `event` | follows; gx unbuilt: no explore event kind |
| 701.44c | Explore: a permanent gone from the battlefield explores by its last known information | `gx-core::exec::each` `GET` of a departed object's controller reads its held LKI, so `gx-compile::routine::seam::explore` still reveals for its last controller; the counter on the gone object does nothing (CR 608.2b); real card: a-real-explore-by-a-gone-permanent-still-reveals (engine point `LkiControllerUnread`) | `op` | follows; gx follows (1 scn) |
| 701.44d | Explore: several permanents explore one at a time in APNAP order | none built: one explore per instruction, in printed order; no APNAP choice among several explorers | `op` | partial: fixed order, not APNAP; gx unbuilt: no APNAP choice among several explorers |
| 701.49-701.49d | Venture into the dungeon | `gx-core::exec::venture` (`VENTURE`); the seat facts `DUNGEON`, `ROOM`; `control::choose` option | `event` | follows; gx partial: 701.49a to 701.49c follow (`scenarios/701/a-first-venture-puts-a-dungeon-in-the-command-zone-and-enters-room-1.scn`, `scenarios/701/a-venture-along-a-single-arrow-asks-nothing.scn`, `scenarios/701/a-venture-from-the-bottom-room-starts-a-new-dungeon.scn`); open (#3495): 701.49d named ventures and real dungeons; completing a dungeon (704.5t) and room abilities follow (`scenarios/309`) |
| 701.50-701.50f | Connive: draw, discard, counter per nonland discarded | `gx-compile::routine::keyword_act` (`DRAW`, `CHOOSE_HAND`, `MOVE_SET`, `ADD_COUNTERS`, `DESIGNATE` `OBJ_CONNIVED` -> `Act(CONNIVED)`) and `gx-core::trigger::program::keyword` (live or held LKI on `On::Connives`) | `op` | partial: fixed order, not APNAP; gx partial: follows (6 scn; `a-real-connive-trigger-fires-for-live-and-gone-creatures` cites 701.50b, 701.50f); no scenario cites 701.50d |
| 701.56-701.56a | Time travel: add or remove a time counter from each suspended card or permanent | `gx-compile::keyword` routine: choose any number, counters | `compile` | partial: misses granted suspend, offers cards with no counters; gx unbuilt |
| 701.57-701.57c | Discover N: exile until a nonland with mana value N or less, cast it or put it in hand | `Library::RevealUntilRest` with `cast_free` (front `lanes/m1p_reveal`, compile `routine/m1p_reveal`): every card taken from the top exiled as it is taken, the found one `CHOOSE_MAY`, `CAST` free (118.9), else to hand; the rest from exile to the bottom in an order drawn through `Chance` (`gx-core::exec::sets::random`); "the discovered card" (701.57c) read as `ObjSet::Found`, its mana value kept when found | `compile` | deviates: bottom order not random; gx partial: no scenario cites 701.57b |

## How the reference engines do it

| Engine | Where | Verdict | Evidence |
|---|---|---|---|
| gorge | coverage rows | scry, surveil, clash, explore, connive partial; discover deviates | Simultaneous actions by several players are run one after another or in a fixed order rather than APNAP; discover's bottom order is not random. |
| Forge | [`ApiType`](https://github.com/Card-Forge/forge/blob/06a3c05731cbe807e4a00b957d49c69178fc2076/forge-game/src/main/java/forge/game/ability/ApiType.java#L184) (`Scry`, `Surveil`, `Explore`, `Discover`) | not established | One effect class per action. |
| XMage | `PlayerImpl` scry and surveil | not established | Not read here. |
| phase.rs | `game/effects/` | not established | Not read here. |

## Scenarios

| Scenario | Proves |
|---|---|
| Two players scry at once: both look before either orders | 701.22c |
| Search for a card with a hidden quality: the seat may fail to find | 701.23 |
| Discover 3 into a land and two expensive spells: the rest go to the bottom in random order | 701.57a |
| Surveil 2, both to the graveyard: a "whenever you surveil" trigger fires once | 701.25 |
| Shuffle clears what every seat knew about the library's order | 701.24 |
