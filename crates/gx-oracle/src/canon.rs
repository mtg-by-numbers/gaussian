//! `gx-oracle::canon`: engine-neutral vocabulary for cross-engine parity runs.
//!
//! Design: [12-state-blob.md](../../../docs/hld/12-state-blob.md) (sync points,
//! intents, [D22](../../../docs/hld/00-decisions.md)); module map row in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! This file imports nothing outside `core` so standalone adapters can compile
//! it directly (`rustc --edition 2024 --crate-type lib canon.rs`).
//!
//! # Contract
//!
//! ## Object ref (`u16`)
//!
//! | Range | Meaning |
//! |---|---|
//! | `0..=7` | Seat `s` |
//! | `16 + seat * 128 + pos` | Dealt card: `pos` counts the seat's commanders, then opening hand, then library top first, as listed in the start file |
//! | `0x4000 + n` | `n`-th object created during play (simultaneous creations ordered by source ref, then the tokens of one kind together, the kinds in the order the effect first makes them); one that leaves before any decision is counted when a trigger order names it, not before (CR 111.7) |
//! | | An object in the command zone other than a commander (an emblem, a dungeon, the monarch's marker; CR 114.1, 309.4, 724) takes no created ref: it encodes `REF_NONE`, also as a trigger's source, and the next created object is still `0x4000 + n` |
//! | `0xFFFF` | Sentinel `REF_NONE` (not attached / no object) |
//!
//! ## Canonical action (`u64`)
//!
//! Packed as `act << 56 | a << 40 | b << 24 | x << 8 | flags`:
//!
//! | `act` | Hex | Operands |
//! |---|---|---|
//! | `PASS` | `0x00` | — |
//! | `KEEP` | `0x01` | — |
//! | `MULLIGAN` | `0x02` | — |
//! | `PLAY_LAND` | `0x10` | `a` = card |
//! | `SPECIAL` | `0x11` | `a` = object, `x` = special-action ordinal ([`special::TURN_UP`] `0`, [`special::PLOT`] `1`, [`special::FORETELL`] `2`; CR 116.2b, 116.2h, 116.2k) |
//! | `CAST` | `0x30` | `a` = card, `x` = face (for a non-front face) or alternative-cost ordinal; a cast permitted from another zone (flashback, a graveyard or exile permission, the library's top) is not an alternative cost, so its `x` is the face (`0` for a front face); a prototyped spell (CR 718.3) is `65` |
//! | `ACTIVATE` | `0x40` | `a` = source, `x` = ability ordinal: its own activated abilities in printed order, then those other effects gave it, in the order given (never a mana ability) |
//! | `ORDER` | `0x60` | `a` = source, `x` = the trigger's index, from 0, among the same source's triggers still unplaced at that decision (CR 603.3b) |
//! | `ATTACK` | `0x70` | `a` = creature, `b` = defender ref |
//! | `NO_ATTACK` | `0x71` | `a` = creature |
//! | `BLOCK` | `0x80` | `a` = blocker, `b` = attacker |
//! | `NO_BLOCK` | `0x81` | retired: no block decision lists it (the block declaration is one pick list of `BLOCK` pairs and `DONE`); the code stays reserved |
//! | `TARGET` | `0x90` | `b` = target (`REF_NONE` for an ability on the stack, which has no ref, CR 113), `x` = for an ability on the stack, its 0-based place counted from the bottom over all abilities on the stack without a ref (copies, which have a reference of their own, CR 707.10, are not counted; else `0`); a copy's new targets (CR 707.10c) and a changed target list a target it has only while it is legal (CR 115.1), else `DONE` keeps it (resolution treats it by CR 608.2b) |
//! | `MODE` | `0x91` | `x` = mode ordinal in the printed mode list, also when modes already chosen or without legal targets are not offered, and for a mode chosen again (CR 700.2d); a chosen colour is 0..4 for W U B R G, a chosen creature type is its place in the contract's list of creature names in byte order (`tools/xengine/parity/golden/creature_types.tsv`) |
//! | `NUMBER` | `0x92` | `x` = chosen number; for a shield split, `a` = the source ("Replacement order") |
//! | `YES` | `0xA0` | — |
//! | `NO` | `0xA1` | — |
//! | `PICK` | `0xB0` | `a` = card |
//! | `DONE` | `0xF0` | — |
//! | `REPLACE` | `0xC7` | `a` = the replacement effect's source, `b` = the affected object or player |
//!
//! `flags` bits `0..=3` carry `owner_seat + 1` of the object in `a` (or `b`
//! for `TARGET`, `ATTACK` and `ASSIGN`), and `0` when not an object. Options of
//! a decision are sorted ascending; the **choice index** is the position in
//! that sorted list.
//!
//! `flags` bit `4` ([`FLAG_KICKED`]) marks a `CAST` that pays its one kicker
//! (CR 601.2b, 702.33a): the kicked cast is its own option beside the plain
//! cast of the same card, with the same `a` and `x`, and choosing it answers the engine's own kicker
//! question. It is listed only where the kicker can be paid; so are bargain (CR 702.166a) and casualty (702.153a).
//!
//! ## Arrange, division and unless
//!
//! Three decision kinds are a sequence of small decisions, never one large
//! option list -- the way a multi-discard is already one decision per card.
//!
//! `ARRANGE` (`kind::ARRANGE`, CR 701.22 scry, CR 701.25 surveil) is two
//! phases over the cards one ask offers. Phase one is one decision per card
//! in ascending canonical ref order whose options are the destinations that
//! card may take: `TOP` (`act::TOP`, the card stays on top, in the order
//! phase two gives), `BOTTOM` (`act::BOTTOM`, the bottom of its owner's
//! library) or `GRAVEYARD` (`act::GRAVEYARD`, its owner's graveyard). The
//! card is in `a` and its owner in `flags`. A destination the ask's bounds
//! force is the decision's only option and is elided (rule 3), so the last
//! card that may stay on top is a two-option decision and the last card that
//! must leave is no decision at all. Phase two is one decision per position
//! of the cards sent `TOP`: `NEXT_ON_TOP` (`act::NEXT_ON_TOP`, the card in
//! `a`), the first position naming the next card drawn, the last position
//! elided. The decode is the phase-one destinations in ref order and then the
//! phase-two order. A look at the top of a library that splits the looked-at
//! cards between the top and either the bottom or the graveyard (CR 701.20e,
//! 401.4) uses the same `ARRANGE` sequence.
//!
//! `DIVISION` (`kind::DIVISION`, CR 601.2d, CR 510.1c) is one decision per
//! point of damage: `ASSIGN` (`act::ASSIGN`) with the recipient in `b` (a
//! target's ref, or a seat ref for a player) and that recipient's owner in
//! `flags`, options ascending so the recipients come in canonical ref order.
//! A recipient takes the points whose picks name it. Combat damage has no
//! floor, so its sequence is one pick per point of the damage; a total divided
//! among targets gives each target one point first (CR 601.2d), so its
//! sequence places only the points above that floor. When several attackers
//! of one combat damage step each divide their damage, the divisions are
//! posed by announcing player, the active player's first and then the
//! defending player's (CR 510.1; a banding blocker moves an attacker's
//! division to the defending player, CR 702.22j, 702.22k), and within one
//! player attacker by attacker in ascending canonical attacker ref, every
//! point of one attacker before the next (CR 510.1 has one player's
//! attackers assign at once and fixes no order among them).
//!
//! `UNLESS` (`kind::UNLESS`, CR 118.12) is the two-option election: `PAY` (`act::PAY`) or `DECLINE`
//! (`act::DECLINE`). An optional non-object payment as a permanent enters whose decline modifies
//! how it enters (CR 614.1c, 614.12a, 119.4) is also an `UNLESS` (`PAY` / `DECLINE`, purpose `0`).
//! The payment a `PAY` leads to is the ordinary payment decisions. When it can be
//! made in either of two ways ("sacrifice a permanent or discard a card"), the way is chosen first:
//! a `CHOOSE` of `MODE` `0` and `1` in printed order, purpose `0`. A way that cannot be paid is not
//! listed, so with one left nothing is asked. Where an optional or "unless" resolution effect lets
//! its controller choose one object (sacrifice, discard, tap or move, CR 608.2d, 118.12, 701.21a,
//! 701.9a), the choice is one `CHOOSE` pick list (`PICK` per candidate, then `DONE` to decline,
//! purpose `0`, skipped when there is no candidate); `YES` / `NO` and `UNLESS` stay for payments
//! that choose no object (mana, life, the source itself) or more than one, and for another player's
//! payment. Between those two, an optional resolution act ("you may [act]. If/When you do, ...")
//! with no consequence on declining is `CHOOSE` `YES` / `NO` (CR 608.2d), while `UNLESS` (`PAY` /
//! `DECLINE`) is reserved for CR 118.12 "unless" elections whose decline has a consequence.
//! An optional move of the single top card looked at from a library (CR 701.20e, 608.2d) chooses
//! no object from a set and is `CHOOSE` `YES` / `NO`, purpose `0`.
//! "You may have this enter as a copy of" (CR 614.1c, 707.2) is such a list. Cards their owner orders on one end of a library
//! (CR 401.4) are one `PICK` each, the first put first, the last none; a library's top or bottom is `MODE` `0` or `1`. What a creature put onto the battlefield attacking attacks (CR 508.4, 508.7) is one `TARGET` per defender (`b` as in `ATTACK`).
//! A pick of permanents to untap as an effect resolves ("untap up to two
//! lands") lists tapped ones only: no other can be untapped (CR 701.26b,
//! 608.2d). A target list ("untap up to two target lands") keeps every
//! legal target, tapped or not.
//!
//! `purpose` (rule 10) for these kinds is the purpose of the decision they
//! replace: `pack(CAST or ACTIVATE, ...)` for a `DIVISION` that is part of
//! announcing a cast or an activation (CR 601.2d), and `0` for an `ARRANGE`,
//! a combat `DIVISION` and an `UNLESS`.
//!
//! ## Replacement order
//!
//! `REPLACE` (`kind::REPLACE`, CR 616.1) is the choice of which replacement or prevention effect
//! applies next to one event, made by the affected player or the controller of the affected object.
//! It is one decision per application, like trigger order (rule 6): each option is one applicable
//! effect, `act::REPLACE` with the effect's source in `a` (its owner in `flags`) and the event's
//! affected object or player in `b` (a seat ref for a player, the object's ref, the creating seat
//! for an object the event creates, `REF_NONE` when the event affects nothing), so the options come
//! in ascending source ref. After the chosen effect applies, the effects that still apply to the
//! modified event (CR 616.1f) are posed again, and a lone mandatory one is elided (rule 3). Its
//! `purpose` is `0`. When every applicable effect is optional (CR 614.1, 702.52a, 121.6), one more
//! option `DONE` (`act::DONE`, sorting after every `REPLACE`) declines all of them so none applies
//! to the event; a lone optional effect is posed as `REPLACE` and `DONE`. Two regeneration shields
//! of one source (CR 701.19a) are one option: whichever is used up, the same is left; so are two of
//! its prevention shields that have the same left to prevent (CR 615.7). Protection that prevents
//! the damage is an effect too, its source the damaged permanent (CR 702.16e): it is an option
//! wherever another prevention of that damage does more than prevent it (a shield that would be
//! used, a counter removed, something that follows), and chosen it leaves nothing for the others.
//! Two other applicable effects of one source have no form yet: the adapter stops with `X unencodable`. The
//! commander's return (CR 903.9a) stays the `YES` / `NO` choose.
//!
//! Nothing is asked, and the lowest-numbered effect applies, when two or more effects are left after
//! CR 616.1a-d and either (a) each prevents all of the event's damage and does nothing else, none
//! optional or for one use, whatever made them; or (b) they are one ability several times over:
//! equal but for their sources, those sources one card under one controller, none optional or for
//! one use and none spending anything of its source as it applies (a shield's amount, a counter, the
//! source itself; a rider that makes objects is not), regeneration shields of the event's permanent
//! counting as one ability (CR 701.19a) (`gx-core::replace::alike`). Otherwise the order is asked, and
//! every effect is an option, but the effects of one ability (b) that is there several times over are
//! one: whichever of them applies next, the same is left. That option's source is the lowest ref among
//! the objects that have the ability under that controller, whether or not that one's own effect has
//! been applied already, and with one of them left too. An effect that changes nothing in this event is
//! no option, if it changes nothing whatever the order (CR 616.1: which is applied first cannot
//! matter): "enters with X counters" where X is 0 always, "enters tapped unless" whose condition is met
//! only where no other effect could change that, "enters tapped" for what already enters tapped while
//! no applicable effect says "enters untapped". An adapter that cannot tell which effects its engine
//! shows as one stops with `X unencodable`.
//!
//! A prevention shield of an amount (CR 615.7) that damage two or more sources deal one player or
//! permanent at the same time would use up, without covering all of it, is split by that player
//! (the permanent's controller): one `CHOOSE` per source in ascending source ref, purpose `0`, of
//! `NUMBER` options, the source in `a` (its owner in `flags`) and in `x` how much of its damage to
//! that recipient the shield prevents: every `x` from `left` less the later sources' damage (at
//! least 0) to the lesser of its damage and `left`, `left` then falling by `x`. One value is elided
//! (rule 3), so the last source asks nothing, nor does a shield that covers all the damage. An
//! engine that reaches only some splits lists those. Where a recipient has several such shields
//! (split as one, `left` their sum) or another effect applies to the damage too, the split comes first
//! and `REPLACE` follows only where more than one effect applies to a source with a share, the sources
//! prevented whole first, then in ascending ref. What is left of a shield because another effect was
//! applied first is split or ordered again, the same way, over the sources not yet dealt with. A "next time" shield (one use) two sources
//! contend for still stops with `X unencodable`.
//!
//! ## Grain rules (adapters' obligations)
//!
//! 1. Mana abilities are never listed as options.
//! 2. Payment uses the engine's auto-pay or, where the adapter must pay, the
//!    canonical payment rule. Among all sets of untapped sources whose mana,
//!    with the pool, pays the locked cost, choose the set that is smallest by,
//!    in order: (a) fewest creature sources (a land or other non-creature
//!    source is always preferred to a creature that could pay the same);
//!    (b) fewest sources in total; (c) the ascending list of their keys,
//!    compared element by element, lowest first (the key is the object ref in
//!    the parity drivers and the slot in the engine's own autopay). A
//!    non-creature non-land source (a rock) has no preference over a land:
//!    they tie on (a) and (b) and fall to (c). Then the chosen sources are
//!    tapped in ascending key order, each for the mana the set was proved
//!    with. Surplus mana a multi-mana source adds stays in the pool. A source
//!    whose mana ability costs `{T}` and sacrificing itself (CR 605.1a, 701.21a)
//!    is a candidate only when no set without one pays, and a set uses each
//!    such source once (CR 601.2g-h). A permanent tapped for mana by one ability and then sacrificed
//!    for more by another is one source, used both ways only when no set that uses each source one
//!    way pays. "Untapped sources" includes a permanent
//!    that the same cost will sacrifice: its mana ability may be activated
//!    before costs are paid (CR 601.2g before 601.2h; 602.2b).
//!    A hybrid pip (CR 107.4e) takes its first listed way that a set without a source that
//!    sacrifices itself pays, with the pips settled before it; if no way is paid so, its first
//!    listed way (CR 601.2b, 601.2g).
//!    Where a mana ability's cost in a payment takes other objects (a sacrifice, a tap, a card
//!    discarded or exiled), the adapter chooses them and records no decision: one at a time, the
//!    lowest ref that fits and is no source this payment has still to activate (the ability's own
//!    source too, if it is to be activated again, and the source of what is paid for, if its own
//!    cost taps or sacrifices it), else the lowest that fits. A permanent is tapped
//!    once: one that a set taps for its own mana pays no tap another source of that set costs (CR
//!    602.2b), and a set that would need it twice does not pay. An ability that sacrifices another
//!    permanent is a candidate only when no set without one pays, and a source counts once in (a)
//!    and (b) however often it is activated. Each such choice is written as a `G` side record: the
//!    engines were given it, so their agreement does not test it. Cost picks of what is being paid
//!    for stay decisions.
//!    A source whose mana ability costs mana (CR 605.1a) counts as one source together with the
//!    sources that pay its cost: they count as their sum in (a) and (b), they are keyed by its own
//!    ref, and the sources that pay its cost are chosen by this same rule. Its yield is the mana it
//!    states, or the count it adds for each permanent of a kind (CR 605.3b), read from the board as
//!    the ability would resolve (CR 608.2h); a count of none adds none.
//!    Where a chosen source has two or more abilities that could pay, the abilities used are the
//!    ones that cost the payer the least life over the whole payment (life costs and damage the
//!    abilities deal them, CR 119.4, 120.3a), then one that sacrifices nothing, then the first
//!    printed (an ability another object grants comes after the printed ones), source by source in
//!    ascending key order. This never changes which sources are chosen.
//!    Where a step adds more mana than the set counted on (a triggered mana ability, CR 605.4a),
//!    the rest is chosen again by this rule from the pool as it then stands. Where no set pays, each
//!    source counts with all the mana one tap of it adds, such a trigger's too; a source that sacrifices itself
//!    for its mana, the "sacrifice" triggers that hear it (CR 605.1b), as the mana still owed if that ends the payment.
//!    Where a colour that a triggered mana ability asked for leaves a payment nothing can finish, the play is taken
//!    back (CR 601.2h, 734.1), and no play of its source is offered to that player again this turn.
//!
//! 2a. In a followed run the follower does not apply this rule. It pays exactly the leader's `M`
//! steps, in order, through its own offered options, and stops with `X follow` when it cannot. The
//! leader still pays by this rule (gaussian) or by its engine's plan (gorge).
//!
//! 3. A decision with one option is elided (glossary: decision elision) and counted; so is a pick that must take every
//!    candidate left. A cost that taps creatures for their power (CR 702.122a) lists those of positive power only, and `DONE`
//!    once the number is reached; one that taps permanents, none that rule 2's payment taps first (CR 601.2g, 601.2h).
//! 4. Attackers are asked one creature at a time in ascending ref; a ATTACK option is offered only
//!    if a legal declaration can follow from it given the picks already made, a NO pick being
//!    final. After attacks are declared, bands (CR 508.1e, 702.22c, 702.22d) are asked per
//!    attacker with banding in ascending ref that is in no band and has a possible bandmate: one
//!    `CHOOSE` pick list (`PICK` per possible bandmate with its ref and owner flag, `DONE` to
//!    close, purpose `0`), re-posed after each pick without it; picking `DONE` first forms no
//!    band, and a pick that would add a second creature without banding or mix targets is not
//!    listed. The blocks are one pick list: a `BLOCK` (blocker, attacker) option per pair legal now,
//!    sorted, then `DONE` while the engine lets the declaration close (CR 509.1b, 509.1c); a pick
//!    re-poses the list, and `DONE` ends it. A list that cannot close (a lone menace blocker, CR
//!    702.111b) is what the engine decides.
//! 5. Cast choices follow CR 601.2 order: modes, X, targets in order, division.
//! 6. Trigger order is one placement per decision. A placed trigger's modes
//!    and then its targets are chosen before the next placement (CR 603.3b,
//!    603.3c, 603.3d). Of one source's triggers, those another object grants
//!    it have the lower indexes; its own follow in printed order. Instances of one printed ability
//!    of one source (one per creature that died in one event, say) are indexed, ascending, by the
//!    seat of the player their event names (that player, or its object's controller then; none
//!    first), then by the ref of the object it names (none first), event order breaking ties (CR
//!    603.3b, 603.2). An engine that keeps only the player or the object counts the other as none.
//! 7. Within one attack or block declaration, every bot view is the state
//!    before the declaration's first pick; `declared` lists the ATTACK
//!    (creature, defender) or BLOCK (blocker, attacker) picks already made in
//!    it. NO_ATTACK and DONE picks are not listed.
//! 8. Before each `D` record a bot-view policy answered, write `B` (after the
//!    `S` at the same `k`, if any); with verbose tracing also `U`. Neither
//!    enters `rolling` (`is_digest_line` stays `D`, `S`, `E`).
//! 9. Card facts come from the run's facts file, never from the engine. A
//!    dealt ref with no facts row stops the game with
//!    `X g k unencodable facts`; a created object (`0x4000 + n`) has facts
//!    (0, 0).
//! 10. `purpose` on each `D` record: for every decision asked while a cast or
//!     activation is in progress (modes, X, targets, optional-cost and payment
//!     picks), `pack(CAST or ACTIVATE, the object's ref, 0, 0, owner_flag)`;
//!     for the target and mode choices made while a triggered ability is put
//!     on the stack, `pack(ORDER, the trigger's source permanent ref, 0, 0,
//!     owner_flag)`; for every other decision (priority, mulligan, combat,
//!     trigger-order decisions -- their triggers may have different sources,
//!     so no one source's ref describes the decision -- choices made while a
//!     spell or ability resolves, state-based choices), `0`. An `ARRANGE`,
//!     `DIVISION` and `UNLESS` decision carries the purpose above (the
//!     section "Arrange, division and unless"), which is this rule applied to
//!     the decision it replaces.
//! 11. Mana "in any combination of colors" that a resolving spell or ability
//!     adds is one `CHOOSE` of colour `MODE`s for each mana, in turn (CR
//!     106.1b, 608.2d); nothing is asked when only one colour is possible.
//!     Colours of mana made during a payment follow rule 2 and are no decision.
//!     A colour a triggered mana ability asks while a cast or activation is paid (CR
//!     605.4a, 106.1b) is posed, as a `CHOOSE` of colour `MODE`s, and its purpose is the
//!     cast's or activation's (rule 10), not the mana source's.
//!
//! ## Projection (at each sync point)
//!
//! Little-endian bytes, with a `u16` count before every list:
//! `turn: u16`, `step: u8`, `active: u8`, `priority: u8`,
//! `seats: [SeatProjection]`, `graveyard: [u16]` (sorted), `exile: [u16]`
//! (sorted), `command: [u16]` (sorted), `battlefield: [BattlefieldEntry]`
//! (sorted by `obj_ref`), `stack: [u16]` (top first).
//! `hash` is FNV-1a 64 over those bytes.
//! A phased-out permanent is treated as though it does not exist (CR 702.26b)
//! and is omitted from `battlefield`.
//!
//! When the game over was reached by a departure (CR 800.4a, 104.2a) no list
//! names an object a left seat owns, and a left seat's `hand_count` and
//! `library_count` are 0: the rule is applied to the state the projection
//! reads, even though the engine's final store keeps the leavers' objects
//! (#468, D-TC2-468). A permanent a leaver controls but does not own is listed
//! as the store holds it, with no exclusion row: the object lists of a
//! game-over projection are not compared (below), so its controller is never
//! read (#3437).
//!
//! At a game-over sync point nobody holds priority (CR 104.2a, 104.3a), so
//! `priority` is the active seat. Where the game's objects went after the
//! game ended is not compared: one engine stops at the loss, another applies
//! the leaver's departure first (CR 800.4a: a card its "until" effect exiled
//! returns, an Aura on a permanent that left goes to the graveyard), and no
//! player decides either. `parity.py` compares a game-over projection's
//! turn, step, active and priority seats and seats, not its object lists.
//!
//! ## Bot view
//!
//! The fixed byte layout a bot reads at each decision (projection plus hand,
//! card facts, current power and toughness, declared picks), its FNV-1a hash,
//! and the facts-file row parser: contract in `canon/view.rs`.
//!
//! ## Policies
//!
//! - [`CanonFixed`] (`canon-fixed`): deterministic ref-order parity policy (`canon/policy.rs`).
//! - [`CanonRandom`] (`canon-random`): uniform draw parity policy; it never chooses an `ACTIVATE` ability a ninth time in one turn (`CANON_RANDOM_ACTIVATION_CAP` = 8) while another option is listed, a policy limit only (CR 602.1: no rules limit) (`canon/policy.rs`).
//! - [`canon_heuristic`] ([`CANON_HEURISTIC`], `"canon-heuristic"`): stateless portable heuristic over [`BotView`] (`canon/heuristic.rs`).
//!
//! ## Start file (JSON Lines)
//!
//! One game per line:
//! `{"schema":1,"game":g,"seed":S,"first":seat,"life":40,"seats":[{"deck":"<file>","commanders":[i...],"hand":[i...],"library":[i...]}]}`
//! where each `i` is a 0-based index into the expanded deck list. Card names
//! stay in deck files and never appear in a start file or trace.

#![forbid(unsafe_code)]

mod policy {
    include!("canon/policy.rs");
}
pub use policy::{CANON_RANDOM_ACTIVATION_CAP, CanonCtx, CanonFixed, CanonPolicy, CanonRandom};

mod heuristic {
    include!("canon/heuristic.rs");
}
pub use heuristic::{CANON_HEURISTIC, FOCUS_SALT, canon_heuristic};

mod start {
    include!("canon/start.rs");
}
pub use start::{StartGame, StartParseError, StartSeat};

mod view {
    include!("canon/view.rs");
}
pub use view::{
    BotView, CardFacts, FactsParseError, FactsRow, PermFacts, Pick, VIEW_VERSION, dealt_index,
    view_kw, view_status, view_types,
};

/// Maximum number of seats supported by the canonical vocabulary.
pub const MAX_SEATS: usize = 8;
/// Maximum number of cards per seat in a start deal.
pub const MAX_DECK_CARDS: usize = 128;
/// Maximum byte length of a deck file name in a start line.
pub const MAX_DECK_NAME: usize = 128;

/// Base ref for dealt cards (`16 + seat * 128 + pos`).
pub const DEALT_BASE: u16 = 16;
/// Stride per seat in dealt-card refs.
pub const DEALT_STRIDE: u16 = 128;
/// Base ref for objects created during play (`0x4000 + n`).
pub const CREATED_BASE: u16 = 0x4000;
/// Sentinel ref meaning "none" (e.g. unattached permanent).
pub const REF_NONE: u16 = 0xFFFF;

/// Returns the object ref for seat `seat` (`0..8`).
pub const fn seat_ref(seat: u8) -> u16 {
    seat as u16
}

/// Returns `true` if `r` names a seat (`0..=7`).
pub const fn is_seat_ref(r: u16) -> bool {
    r < MAX_SEATS as u16
}

/// Returns the object ref for dealt card at `(seat, pos)`.
pub const fn dealt_ref(seat: u8, pos: u8) -> u16 {
    DEALT_BASE + (seat as u16) * DEALT_STRIDE + (pos as u16)
}

/// Returns `true` if `r` is a dealt-card ref.
pub const fn is_dealt_ref(r: u16) -> bool {
    r >= DEALT_BASE && r < DEALT_BASE + (MAX_SEATS as u16) * DEALT_STRIDE
}

/// Returns the owner seat of a dealt-card ref, or `None`.
pub const fn dealt_seat(r: u16) -> Option<u8> {
    if is_dealt_ref(r) {
        Some(((r - DEALT_BASE) / DEALT_STRIDE) as u8)
    } else {
        None
    }
}

/// Returns the deal position `pos` of a dealt-card ref, or `None`.
pub const fn dealt_pos(r: u16) -> Option<u8> {
    if is_dealt_ref(r) {
        Some(((r - DEALT_BASE) % DEALT_STRIDE) as u8)
    } else {
        None
    }
}

/// Returns the object ref for the `n`-th object created during play.
pub const fn created_ref(n: u16) -> u16 {
    CREATED_BASE.wrapping_add(n)
}

/// Returns `true` if `r` names a created object (excluding [`REF_NONE`]).
pub const fn is_created_ref(r: u16) -> bool {
    r >= CREATED_BASE && r != REF_NONE
}

/// Canonical action `act` byte values (bits `56..64`).
pub mod act {
    pub const PASS: u8 = 0x00;
    pub const KEEP: u8 = 0x01;
    pub const MULLIGAN: u8 = 0x02;
    pub const PLAY_LAND: u8 = 0x10;
    /// A priority special action other than playing a land (CR 116.2):
    /// `a` = object, `x` = [`special`](super::special) ordinal.
    pub const SPECIAL: u8 = 0x11;
    pub const CAST: u8 = 0x30;
    pub const ACTIVATE: u8 = 0x40;
    pub const ORDER: u8 = 0x60;
    pub const ATTACK: u8 = 0x70;
    pub const NO_ATTACK: u8 = 0x71;
    pub const BLOCK: u8 = 0x80;
    pub const NO_BLOCK: u8 = 0x81;
    pub const TARGET: u8 = 0x90;
    pub const MODE: u8 = 0x91;
    pub const NUMBER: u8 = 0x92;
    pub const YES: u8 = 0xA0;
    pub const NO: u8 = 0xA1;
    pub const PICK: u8 = 0xB0;
    pub const DONE: u8 = 0xF0;
    /// An arranged card stays on top (see `ARRANGE` above).
    pub const TOP: u8 = 0xC0;
    /// An arranged card goes to the bottom of its owner's library.
    pub const BOTTOM: u8 = 0xC1;
    /// An arranged card goes to its owner's graveyard.
    pub const GRAVEYARD: u8 = 0xC2;
    /// The next card of the kept cards' order (`a` = that card).
    pub const NEXT_ON_TOP: u8 = 0xC3;
    /// One point of damage to the recipient in `b`.
    pub const ASSIGN: u8 = 0xC4;
    /// An `UNLESS` election: pay the cost.
    pub const PAY: u8 = 0xC5;
    /// An `UNLESS` election: decline.
    pub const DECLINE: u8 = 0xC6;
    /// A `REPLACE` choice: the effect whose source is `a` applies next to
    /// the event affecting `b` (CR 616.1).
    pub const REPLACE: u8 = 0xC7;
}

/// `x` ordinals for [`act::SPECIAL`] (CR 116.2 special actions other than
/// playing a land).
pub mod special {
    /// Turn a face-down permanent face up (CR 116.2b, 702.37e, 701.40b,
    /// 701.58b, 708.7).
    pub const TURN_UP: u16 = 0;
    /// Exile a card with plot from hand face up (CR 116.2k, 702.170a).
    pub const PLOT: u16 = 1;
    /// Pay `{2}` and exile a card with foretell from hand face down
    /// (CR 116.2h, 702.143a).
    pub const FORETELL: u16 = 2;
}

/// Canonical decision kinds.
pub mod kind {
    pub const PRIORITY: u8 = 0;
    pub const MULLIGAN: u8 = 1;
    pub const ATTACK: u8 = 2;
    pub const BLOCK: u8 = 3;
    pub const CHOOSE: u8 = 4;
    pub const ORDER: u8 = 5;
    pub const ARRANGE: u8 = 6;
    pub const DIVISION: u8 = 7;
    pub const UNLESS: u8 = 8;
    /// Which replacement effect applies next to one event (CR 616.1).
    pub const REPLACE: u8 = 9;
}

/// Canonical turn steps (matching CR 500–514).
pub mod step {
    pub const UNTAP: u8 = 0;
    pub const UPKEEP: u8 = 1;
    pub const DRAW: u8 = 2;
    pub const PRECOMBAT_MAIN: u8 = 3;
    pub const BEGIN_COMBAT: u8 = 4;
    pub const DECLARE_ATTACKERS: u8 = 5;
    pub const DECLARE_BLOCKERS: u8 = 6;
    pub const FIRST_STRIKE_DAMAGE: u8 = 7;
    pub const COMBAT_DAMAGE: u8 = 8;
    pub const END_COMBAT: u8 = 9;
    pub const POSTCOMBAT_MAIN: u8 = 10;
    pub const END: u8 = 11;
    pub const CLEANUP: u8 = 12;
}

/// Unpacked fields of a canonical action `u64`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub act: u8,
    pub a: u16,
    pub b: u16,
    pub x: u16,
    pub flags: u8,
}

/// Packs `(act, a, b, x, flags)` into a canonical action `u64`.
pub const fn pack(act: u8, a: u16, b: u16, x: u16, flags: u8) -> u64 {
    ((act as u64) << 56)
        | ((a as u64) << 40)
        | ((b as u64) << 24)
        | ((x as u64) << 8)
        | (flags as u64)
}

/// Unpacks a canonical action `u64` into its fields.
pub const fn unpack(code: u64) -> Action {
    Action {
        act: (code >> 56) as u8,
        a: ((code >> 40) & 0xFFFF) as u16,
        b: ((code >> 24) & 0xFFFF) as u16,
        x: ((code >> 8) & 0xFFFF) as u16,
        flags: (code & 0xFF) as u8,
    }
}

/// `flags` bit 4 of a `CAST`: the cast pays its kicker (see the module docs).
pub const FLAG_KICKED: u8 = 0x10;

/// Encodes an owner seat into `flags` bits `0..=3` (`seat + 1`, or `0` for none).
pub const fn owner_flag(owner_seat: Option<u8>) -> u8 {
    match owner_seat {
        Some(s) => (s + 1) & 0x0F,
        None => 0,
    }
}

/// Decodes the owner seat from `flags` bits `0..=3`, or `None` when `0`.
pub const fn flag_owner(flags: u8) -> Option<u8> {
    let v = flags & 0x0F;
    if v == 0 { None } else { Some(v - 1) }
}

/// Packs a `TARGET` canonical action naming an ability on the stack (CR 113,
/// #7878): `b` is [`REF_NONE`], `x` is its 0-based position from the bottom
/// over all abilities on the stack without a ref (copies, which have a
/// reference of their own, CR 707.10, are not counted), and `flags` carries
/// `owner_seat`.
pub const fn target_ability_action(pos: u16, owner_seat: Option<u8>) -> u64 {
    pack(act::TARGET, 0, REF_NONE, pos, owner_flag(owner_seat))
}

/// Sorts canonical action options ascending in place without allocating.
pub fn sort_options(options: &mut [u64]) {
    options.sort_unstable();
}

/// FNV-1a 64-bit offset basis.
pub const FNV1A_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
/// FNV-1a 64-bit prime.
pub const FNV1A_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Updates an FNV-1a 64-bit hash state with `bytes`.
pub const fn fnv1a64_update(mut h: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(FNV1A_PRIME);
        i += 1;
    }
    h
}

/// Computes the FNV-1a 64-bit hash of `bytes`.
pub const fn fnv1a64(bytes: &[u8]) -> u64 {
    fnv1a64_update(FNV1A_OFFSET, bytes)
}

/// Computes `options-hash`: FNV-1a 64 over sorted options' little-endian bytes.
pub const fn options_hash(sorted_options: &[u64]) -> u64 {
    let mut h = FNV1A_OFFSET;
    let mut i = 0;
    while i < sorted_options.len() {
        h = fnv1a64_update(h, &sorted_options[i].to_le_bytes());
        i += 1;
    }
    h
}

/// Initial state for [`rolling`].
pub const ROLLING_INIT: u64 = FNV1A_OFFSET;

/// Updates a game's perf-mode rolling digest with one trace line (`D`, `S`, or
/// `E`, without trailing newline) followed by `b'\n'`.
pub const fn rolling(state: u64, line: &[u8]) -> u64 {
    let h = fnv1a64_update(state, line);
    fnv1a64_update(h, b"\n")
}

/// Seeding contract: matches `gx-policy::seed` bit-for-bit, verified against
/// `crates/gx-policy/golden/seed.tsv`.
pub mod seed {
    include!("canon/seed.rs");
}

/// One battlefield permanent in a sync-point [`Projection`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BattlefieldEntry {
    pub obj_ref: u16,
    pub controller: u8,
    pub tapped: u8,
    pub damage: u16,
    pub plus_one: u16,
    pub minus_one: u16,
    pub loyalty: u16,
    pub attached_to: u16,
}

impl BattlefieldEntry {
    /// Serialised byte length of one entry.
    pub const BYTE_LEN: usize = 14;

    fn write_to(&self, sink: &mut impl ByteSink) {
        sink.put_u16(self.obj_ref);
        sink.put_u8(self.controller);
        sink.put_u8(self.tapped);
        sink.put_u16(self.damage);
        sink.put_u16(self.plus_one);
        sink.put_u16(self.minus_one);
        sink.put_u16(self.loyalty);
        sink.put_u16(self.attached_to);
    }
}

/// Per-seat summary in a sync-point [`Projection`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeatProjection<'a> {
    pub life: i32,
    pub lost: u8,
    pub poison: u8,
    pub hand_count: u16,
    pub library_count: u16,
    pub commander_tax: u8,
    pub commander_damage: &'a [u16],
}

impl SeatProjection<'_> {
    fn byte_len(&self) -> usize {
        4 + 1 + 1 + 2 + 2 + 1 + 2 + self.commander_damage.len() * 2
    }

    fn write_to(&self, sink: &mut impl ByteSink) {
        sink.put_i32(self.life);
        sink.put_u8(self.lost);
        sink.put_u8(self.poison);
        sink.put_u16(self.hand_count);
        sink.put_u16(self.library_count);
        sink.put_u8(self.commander_tax);
        sink.put_u16_list(self.commander_damage);
    }
}

/// Sync-point state projection. Callers sort `graveyard`, `exile`, `command`
/// ascending and `battlefield` (phased-in permanents only; CR 702.26b)
/// ascending by `obj_ref`; `stack` is top first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Projection<'a> {
    pub turn: u16,
    pub step: u8,
    pub active: u8,
    pub priority: u8,
    pub seats: &'a [SeatProjection<'a>],
    pub graveyard: &'a [u16],
    pub exile: &'a [u16],
    pub command: &'a [u16],
    pub battlefield: &'a [BattlefieldEntry],
    pub stack: &'a [u16],
}

trait ByteSink {
    fn put_bytes(&mut self, b: &[u8]);
    fn put_u8(&mut self, v: u8) {
        self.put_bytes(&[v]);
    }
    fn put_u16(&mut self, v: u16) {
        self.put_bytes(&v.to_le_bytes());
    }
    fn put_i32(&mut self, v: i32) {
        self.put_bytes(&v.to_le_bytes());
    }
    fn put_u16_list(&mut self, list: &[u16]) {
        self.put_u16(list.len() as u16);
        for &v in list {
            self.put_u16(v);
        }
    }
}

struct SliceSink<'a> {
    out: &'a mut [u8],
    pos: usize,
}

impl ByteSink for SliceSink<'_> {
    fn put_bytes(&mut self, b: &[u8]) {
        let end = self.pos + b.len();
        self.out[self.pos..end].copy_from_slice(b);
        self.pos = end;
    }
}

struct HashSink(u64);

impl ByteSink for HashSink {
    fn put_bytes(&mut self, b: &[u8]) {
        self.0 = fnv1a64_update(self.0, b);
    }
}

impl Projection<'_> {
    /// Exact byte length emitted by [`Self::bytes`].
    pub fn byte_len(&self) -> usize {
        let mut n = 2 + 1 + 1 + 1 + 2;
        for s in self.seats {
            n += s.byte_len();
        }
        n += 2 + self.graveyard.len() * 2;
        n += 2 + self.exile.len() * 2;
        n += 2 + self.command.len() * 2;
        n += 2 + self.battlefield.len() * BattlefieldEntry::BYTE_LEN;
        n += 2 + self.stack.len() * 2;
        n
    }

    fn write_to(&self, sink: &mut impl ByteSink) {
        sink.put_u16(self.turn);
        sink.put_u8(self.step);
        sink.put_u8(self.active);
        sink.put_u8(self.priority);
        sink.put_u16(self.seats.len() as u16);
        for s in self.seats {
            s.write_to(sink);
        }
        sink.put_u16_list(self.graveyard);
        sink.put_u16_list(self.exile);
        sink.put_u16_list(self.command);
        sink.put_u16(self.battlefield.len() as u16);
        for e in self.battlefield {
            e.write_to(sink);
        }
        sink.put_u16_list(self.stack);
    }

    /// Writes the little-endian projection into `out` and returns the number
    /// of bytes written, or `0` if `out` is smaller than [`Self::byte_len`].
    pub fn bytes(&self, out: &mut [u8]) -> usize {
        let needed = self.byte_len();
        if out.len() < needed {
            return 0;
        }
        let mut sink = SliceSink { out, pos: 0 };
        self.write_to(&mut sink);
        sink.pos
    }

    /// Returns the FNV-1a 64-bit hash of the projection bytes without a buffer.
    pub fn hash(&self) -> u64 {
        let mut sink = HashSink(FNV1A_OFFSET);
        self.write_to(&mut sink);
        sink.0
    }
}
