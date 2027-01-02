//! `gx-prog::spell_legs`: the leg kinds numbered past
//! [`crate::spell::leg`]'s, kept here because that file is at its line cap.
//! The recording sacrifice legs ([`SACRIFICE_POWER`] and its siblings) record
//! the sacrificed object's power, toughness or mana value as the ability's X
//! (CR 400.7j); a leg that may take the source lets it pay for itself unless
//! its filter excludes it (CR 109.2). The self-move legs
//! ([`MOVE_SELF`], [`MOVE_SELF_EXILE`], [`MOVE_SELF_BOTTOM`]) take the ability's own source away as
//! the cost is paid (CR 118.3, 602.2b), so its effect reads the source's
//! last-known information (CR 608.2h).

/// Behold `n` objects that pass the filter (CR 701.4a): each a `Choose`
/// decision over the permanents the activator controls and the cards in
/// their hand; a chosen card in hand is revealed to every player, and
/// nothing moves. The same object is never chosen twice for one leg.
pub use crate::part::BEHOLD;
/// "Behold a [quality] and exile it" (CR 701.4a, 406.2): each of the `n` objects is picked as for
/// [`BEHOLD`], and then exiled.
pub use crate::part::BEHOLD_EXILE;
/// Exile `n` cards from the activator's own graveyard as a cost (CR 118.3,
/// 602.2b, 406.2): one `Choose` decision per card, each a card of that
/// graveyard that passes the filter, whoever controls nothing (a card in a
/// graveyard has no controller); the ability's own source is no candidate when
/// the cost also takes it away.
pub use crate::part::EXILE_FROM_GRAVEYARD;
/// Exile `n` cards from the activator's own hand as a cost (CR 118.3, 602.2b,
/// 406.2): one `Choose` decision per card, each a card of that hand that
/// passes the filter.
pub use crate::part::EXILE_FROM_HAND;
/// Pay life equal to half the activator's life, rounded up (CR 119.4, 107.1a):
/// read as the cost is paid, so a life total of 0 or less pays 0 (CR 119.4b).
/// `n` unused.
pub use crate::part::LIFE_HALF;
/// A `-X` loyalty cost (CR 606.4, 107.3a): remove `n` times the announced X
/// loyalty counters from the source (`n` is 1 for a printed `-X`). X is
/// announced as the activation begins (CR 602.2b, 601.2b), so that the
/// removal is at most the source's loyalty counters (CR 606.6), and the
/// effect reads the same X; the leg carries
/// [`crate::spell::leg::LOYALTY_REMOVE`]'s timing and once-per-turn limit
/// (CR 606.3).
pub use crate::part::LOYALTY_REMOVE_X;
/// [`crate::spell::leg::MOVE`] of the ability's own source: it returns to its
/// owner's hand as the cost is paid (CR 118.3, 602.2b, 400.3). One object and
/// no filter, so no `Choose` decision; the source is gone before the ability
/// resolves, which reads its last-known information (CR 608.2h).
pub use crate::part::MOVE_SELF;
/// [`MOVE_SELF`], to the bottom of its owner's library (CR 118.3, 401.7).
pub use crate::part::MOVE_SELF_BOTTOM;
/// [`MOVE_SELF`], to exile (CR 118.3, 406.2).
pub use crate::part::MOVE_SELF_EXILE;
/// Activate only once (CR 602.5b): tracked per object and ability for the
/// object's life (CR 400.7), so a later turn does not free it. `n` unused.
pub use crate::part::ONCE_EVER;
/// Not a part to pay: it marks that the effect reads the object the leg of kind
/// `n >> 8` paid, as the number `n & 0xFF` (a [`crate::filter::prop`] code), and
/// the engine writes that number into the ability's X as the object is paid
/// (CR 400.7j, 602.2b, 608.2h): a discarded or exiled card's mana value or power
/// as it was in its zone, a tapped creature's power as it was tapped. The
/// leg paid is the one chosen leg of that kind in the cost. With [`SECOND`]
/// set in the code the number goes into word 0 of the activation's choice run
/// instead of X: a second number of the same object (CR 602.2b).
pub use crate::part::RECORD_PAID;
/// Return `n` cards from the activator's own graveyard to their owner's hand
/// as a cost (CR 118.3, 602.2b, 400.3): one `Choose` decision per card, each
/// a card of that graveyard that passes the filter.
pub use crate::part::RETURN_FROM_GRAVEYARD;
/// [`SACRIFICE_POWER`] recording mana value instead (CR 202.3).
pub use crate::part::SACRIFICE_MANA_VALUE;
/// [`crate::spell::leg::SACRIFICE_OTHER_POWER`] recording mana value instead
/// (CR 400.7j, 202.3, 109.2).
pub use crate::part::SACRIFICE_OTHER_MANA_VALUE;
/// [`crate::spell::leg::SACRIFICE_OTHER_POWER`] recording toughness instead.
pub use crate::part::SACRIFICE_OTHER_TOUGHNESS;
/// [`crate::spell::leg::SACRIFICE_OTHER_POWER`] that may take the source (CR 400.7j).
pub use crate::part::SACRIFICE_POWER;
/// [`SACRIFICE_POWER`] recording toughness instead (CR 400.7j, 208.1).
pub use crate::part::SACRIFICE_TOUGHNESS;
/// `{Q}` (CR 107.6): untap the ability's own source as the cost is paid. Unpayable
/// while the source is untapped (CR 602.2b, 118.3), and a summoning-sick creature
/// without haste cannot pay it (CR 302.6). No decision is posed.
pub use crate::part::UNTAP_SELF;
/// The flag bit of a [`RECORD_PAID`] code: write the number into choice word 0.
pub const SECOND: u8 = 0x80;
/// The flag bit of a [`RECORD_PAID`] code: write the paid object itself into
/// choice word 0, not a number; the effect reads the code's property of it as
/// it resolves while it is on the battlefield, else the number the leg also
/// wrote as X (CR 608.2h, 400.7j).
pub const OBJECT: u8 = 0x40;
/// The whole code of a [`RECORD_PAID`] leg whose effect acts on the object the
/// payment made ("return that card", CR 400.7j, 608.2k): once the object is
/// paid, choice word 0 takes it as it is in the zone it went to, 0 when that
/// zone is hidden. No number is written.
pub const BECAME: u8 = 0x20;
/// The whole code of a [`RECORD_PAID`] casting record whose spell effect tests
/// the paid object against `alt.filter` before it moves (CR 400.7j, 608.2h):
/// writes `1` into the spell's X when the object passes `alt.filter`, else `0`.
/// On an activated ability each such leg writes one bit of X, the first the
/// lowest, by the leg's own filter.
pub const MATCHES: u8 = 0x10;
/// A property a [`RECORD_PAID`] leg writes shares its byte with the codes above, so it meets none.
const _: () = {
    use crate::filter::prop::{ATTACKED, MANA_VALUE, POWER, STATION_POWER, TOUGHNESS};
    let mut paid: &[u8] = &[POWER, TOUGHNESS, MANA_VALUE, ATTACKED, STATION_POWER];
    while let [p, rest @ ..] = paid {
        assert!(*p & (SECOND | OBJECT) == 0 && *p != BECAME && *p != MATCHES);
        paid = rest;
    }
};
/// Never paid: activate only if some permanent passing the filter (the
/// controller read from the filter against the activator) has a mana ability
/// that could add mana of type `n` (a `mana` type nibble, W U B R G C = 0..5),
/// costs, timing and tapped state ignored (CR 106.7, 602.5b). A permanent whose
/// own ability carries this leg is followed once; a cycle adds nothing.
///
/// With [`COULD_NONE`] set in `n` the leg is the ability's twin for a source
/// with nothing to produce: it holds only when no permanent passing the filter
/// could add any type whose bit (`1 << type`) is set in the low bits of `n`,
/// and its body adds no mana (CR 106.7: "there's no type of mana it could
/// produce"; the activation is still legal).
pub use crate::part::COULD_PRODUCE;
/// Discards every card of the activator's hand at once as a cost, in one
/// batch, asking nothing; an empty hand pays it (CR 118.3, 701.9a, 602.2b).
pub use crate::part::DISCARD_HAND;
/// The bit of a [`COULD_PRODUCE`] leg's `n` that turns it into the "none of
/// these types" twin; the low bits are a set of mana types, one bit each.
pub const COULD_NONE: u16 = 0x100;
/// Never paid: activate only if the activator controls permanents passing the
/// filter whose total power is at least `n` (CR 602.5b, 208.1); a negative
/// power lowers the total (CR 107.1b).
pub use crate::part::REQUIRES_POWER_SUM;
/// Never paid: activate only if the activator controls permanents passing the
/// filter that show at least `n` different powers (CR 602.5b, 208.1).
pub use crate::part::REQUIRES_POWERS;
/// Never paid: activate only if the activator's graveyard holds at least `n`
/// cards passing the filter (CR 602.5b, 404.1).
pub use crate::part::REQUIRES_YARD;
/// Tap as many untapped permanents of the filter as the announced X (CR 602.2b,
/// 107.3a), which no mana symbol shows. `n` is how many each X taps (1); the
/// cost stage pays it as the [`crate::spell::leg::TAP_UNTAPPED`] leg of `n` times X.
pub use crate::part::TAP_UNTAPPED_X;
/// The bit of a [`REQUIRES_YARD`] leg's `n` that counts the different card
/// types among the activator's graveyard cards passing the filter, at least
/// `n & 0xFF` of them, not the cards (delirium; CR 602.5b, 205.2a).
pub const YARD_TYPES: u16 = 0x8000;
/// Set in a [`YARD_TYPES`] leg: only permanent types count (CR 110.4).
pub const YARD_PERMANENT_TYPES: u16 = 0x1000;
/// The bit of a [`REQUIRES_YARD`] leg's `n` that counts the activator's
/// phased-in permanents passing the filter with their graveyard's cards that
/// do, at least `n & 0xFF` together (CR 602.5b, 404.1).
pub const YARD_AND_BOARD: u16 = 0x4000;
/// The bit of a [`REQUIRES_POWERS`] leg's `n` that counts different names
/// (CR 201.2), at least `n & 0xFF`, not powers; a nameless object adds none.
pub const DIFF_NAMES: u16 = 0x8000;
/// The bit of a [`REQUIRES_POWERS`] leg's `n` that counts colours (CR 105.2),
/// at least `n & 0xFF`, not powers; colourless adds none.
pub const DIFF_COLOURS: u16 = 0x4000;
/// The bit of a [`REQUIRES_POWERS`] leg's `n` that adds up loyalty counters (CR 122.1, 306.5b), at least
/// `n & 0xFF`, not powers.
pub const LOYALTY: u16 = 0x1000;
/// Whether `l` adds up [`LOYALTY`] counters.
#[must_use]
pub const fn adds_loyalty(l: &crate::spell::Leg) -> bool {
    l.kind == REQUIRES_POWERS && l.n & LOYALTY != 0
}
/// The bit of a [`REQUIRES_POWERS`] or [`REQUIRES_YARD`] leg's `n` for an ability that adds one mana of
/// "any colour among" the objects passing the filter (CR 105.2, 106.1): bits 0 to 4 are colours, W U B R G,
/// and the leg holds while one of them is there. It is part of what the ability does, not of when it may be
/// activated, so what the permanent could produce depends on it (CR 106.7). A [`REQUIRES_YARD`] whose filter
/// asks for the cards exiled with the source reads those, and nothing else of the filter (CR 607.2a).
pub const AMONG: u16 = 0x2000;
/// With [`AMONG`]: the leg holds while none of the colours is there, for the ability that then adds
/// nothing (CR 106.5).
pub const AMONG_NONE: u16 = 0x0100;

/// Whether `l` asks which colours are [`AMONG`] some objects.
#[must_use]
pub const fn among(l: &crate::spell::Leg) -> bool {
    (l.kind == REQUIRES_POWERS || l.kind == REQUIRES_YARD) && l.n & AMONG != 0
}
/// With `leg::YOUR_TURN` and nothing else in `n`: the turn is not read, and the condition holds for every player but the
/// source's controller (CR 602.2, 102.3).
pub const NOT_CONTROLLER: u16 = 0x0004;

/// Set in the `n` of a `leg::REQUIRES_CONTROL` permanent count (no mode bit;
/// `leg::EXACT`'s bit, which only `leg::CARDS_IN` reads): the count must stay
/// below `n & 0xFF` (CR 602.5b: "only if you control no creatures").
pub const FEWER: u16 = 0x0800;
/// With `leg::CARDS_IN`: the count must stay below `n & 0xFF` (CR 602.5b,
/// 402.1: "one or fewer cards in hand").
pub const CARDS_FEWER: u16 = 0x0400;
/// With `leg::LIFE_ABOVE_START`: the life total itself must be at least
/// `n & 0x3FFF`, not its rise over the starting total (CR 602.5b, 119.1).
pub const LIFE_ABSOLUTE: u16 = 0x4000;
/// With `leg::CARDS_IN`: the cards counted are those in exile the activator
/// owns, face up or face down (CR 406.1, 108.3), not a zone of their own.
/// `leg::MAX_SPEED`'s bit, which a card count never reads.
pub const IN_EXILE: u16 = 0x0100;
/// With `leg::SOURCE_MATCHES`: the permanent the source is attached to, not
/// the source, must pass the filter (CR 301.5, 303.4), whoever controls it;
/// a source attached to nothing never holds.
pub const HOST_MATCHES: u16 = 0x0004;
/// The `n` of a [`MAX_PER_TURN`] leg whose most uses each turn is the number
/// of the activator's phased-in permanents passing the filter as the ability
/// is begun (CR 602.5, 602.5b), not `n`. Its uses are one tally for the
/// ability, not the [`MAX_PER_TURN_N`] marks of a fixed most, so the count is
/// not capped.
pub const MAX_PER_COUNT: u16 = 0x8000;
/// With [`MAX_PER_COUNT`]: the uses are counted and nothing limits them (CR 602.2), for an ability
/// whose text asks how often it was activated this turn. The filter is not read.
pub const COUNT_ONLY: u16 = 0x4000;
/// Blight `n` as a cost (CR 701.68a): one `Choose` decision over the
/// creatures the activator controls, the chosen one gaining `n` -1/-1 counters
/// at once. `n` is the counters, never the picks (one creature): see
/// `picks`.
pub use crate::part::BLIGHT;
/// Collect evidence `n`: exile any number of cards from the activator's
/// graveyard whose total mana value is `n` or more (CR 701.59a); never offered
/// unless the graveyard's cards total that much (CR 701.59b).
pub use crate::part::COLLECT_EVIDENCE;
/// Exert the source as a cost (CR 701.43a, 602.2b): no decision; it will not
/// untap during its controller's next untap step, and "whenever you exert"
/// triggers hear it (`gx-core` `activate::costs::exert`).
pub use crate::part::EXERT_SELF;
/// Forage as a cost (CR 701.61a): exile `n` (three) cards from the
/// activator's graveyard, one `Choose` decision each, or sacrifice one
/// permanent passing the filter (a Food) in one decision. Once a card is
/// exiled only graveyard cards are offered; a graveyard card passes whatever
/// the filter says, which only tests a permanent (CR 701.61a).
pub use crate::part::FORAGE;
/// Get counters as a player (CR 122.1f, 122.6): how many in the low byte of [`Leg::n`](crate::spell::Leg::n), the
/// kind in the high one.
pub use crate::part::GET_COUNTERS;
/// Activate no more than `n` times each turn (CR 602.5, 602.5b): tracked on
/// the object and the ability, freed when the turn ends, and paid as the
/// ability is activated by one more use. `n` is 1 to
/// [`crate::spell_legs::MAX_PER_TURN_N`].
pub use crate::part::MAX_PER_TURN;
/// Pays `n` energy as a cost: removes that many energy counters from the
/// activator, a payment that cannot be made in full is never offered (CR 107.14,
/// 118.3, 602.2b).
pub use crate::part::PAY_ENERGY;
/// Remove so many counters from among the permanents of the filter, the payer saying how many come off each (CR
/// 118.3, 602.2b): `n` as [`REMOVE_COUNTERS_FROM`] packs it, the amount being that of all together.
pub use crate::part::REMOVE_COUNTERS_AMONG;
/// Remove counters from one permanent the activator controls and chooses, as a
/// cost (CR 118.3, 602.2b, 122.8): one `Choose` decision over the permanents
/// passing the filter that hold the counters. `n` is the amount in bits 0 to 7
/// and the counter kind in bits 8 to 15 (`gx_prog::filter::atom::ANY_COUNTER`
/// for any kind), as the source-counter legs pack them; one pick is all it owes.
pub use crate::part::REMOVE_COUNTERS_FROM;
/// Sacrifice as many permanents of the filter as the announced X (CR 602.2b,
/// 107.3a, 701.21a), which no mana symbol shows. `n` is how many each X
/// sacrifices (1); the cost stage pays it as the [`crate::spell::leg::SACRIFICE`]
/// leg of `n` times X. Bits 8 to 15 are the least X ([`least_x`]).
pub use crate::part::SACRIFICE_X;

/// Remove from the source as many counters as the announced X (CR 107.3a, 122.8, 602.2b): `n` has
/// the kind in bits 8 to 15, as [`crate::spell::leg::REMOVE_COUNTERS_SELF`] has it, and in bits 0 to
/// 7 the least X that can be announced, or [`ALL_COUNTERS`].
pub use crate::part::REMOVE_COUNTERS_SELF_X;

/// The least X that may be announced for `l`, a leg of an activated ability's cost that X is announced for
/// (CR 107.3a, 601.2b, 602.2b): "X can't be 0" or "one or more" in the high byte of an `{X}`, a
/// sacrifice of X, an exile of X cards or craft's materials, "one or more" in the low bits of a removal of counters; 0 where the text says neither.
#[inline]
pub fn least_x(l: &crate::spell::Leg) -> u8 {
    match l.kind {
        crate::part::X_MANA | SACRIFICE_X | EXILE_GY_X | CRAFT_EXILE_X => (l.n >> 8) as u8,
        REMOVE_COUNTERS_SELF_X if !takes_all_counters(l) => (l.n & 63) as u8,
        _ => 0,
    }
}

/// Bits 0 to 7 of a [`REMOVE_COUNTERS_SELF_X`] that takes every counter of its kind: no one announces
/// the number, which is what the source has as the part is paid (CR 122.8, 601.2h).
pub const ALL_COUNTERS: u8 = u8::MAX;

/// Whether `l` removes every counter of its kind from the source ([`ALL_COUNTERS`]).
#[must_use]
pub fn takes_all_counters(l: &crate::spell::Leg) -> bool {
    l.kind == REMOVE_COUNTERS_SELF_X && l.n & 0xFF == ALL_COUNTERS as u16
}
/// The most activations a [`MAX_PER_TURN`] leg counts (one engine mark id each).
pub const MAX_PER_TURN_N: u16 = 8;
/// Pay `n` life for each unit of the amount a resolving payment reads as it is
/// made (CR 118.12, 608.2c, 119.4): the count the payment's register holds
/// (`exec::pay` `SCALE_AT`; `gx-compile` `routine::pay`), "you may pay life
/// equal to its power". Only a resolving payment carries it. 0 pays nothing;
/// an amount above the payer's life total cannot be paid (CR 119.4).
pub use crate::part::LIFE_VALUE;
/// Tap the permanent the source is attached to as a cost (CR 602.2b, 701.26a,
/// 303.4): no decision, no summoning sickness test (CR 302.6); unpayable
/// while the source is attached to nothing or the host is tapped, phased out
/// or cannot be tapped (CR 614.17b). `n` unused.
pub use crate::part::TAP_HOST;
/// [`TAP_POWER_SADDLE`] for an ability that is neither crew nor saddle (CR 602.2b): its picks crewed
/// and saddled nothing (CR 702.122b, 702.171c).
pub use crate::part::TAP_POWER_PLAIN;
/// [`leg::TAP_POWER`] for saddle (CR 702.171a): any number of untapped creatures
/// other than the source, total power `n` or more, each pick a `Choose`
/// decision. Unlike crew's, its picks never take the "crews Vehicles as though
/// its power were 2 greater" bonus (CR 702.122a), which is crew's alone.
pub use crate::part::TAP_POWER_SADDLE;

/// Pay life equal to the X that is announced for a spell or an ability (CR 107.3a, 601.2b, 602.2b, 119.4): an
/// additional cost of a spell, whether or not an `{X}` of its mana cost shows it, or a part of an activation
/// cost. Read at the cost stage as a [`crate::spell::leg::LIFE`] of that many; `n` is 1.
pub use crate::part::LIFE_X;

/// Blight X, the X announced with the spell and at most the greatest toughness among the caster's creatures (CR
/// 107.3a, 701.68a).
pub use crate::part::BLIGHT_X;
/// Discard as many cards as the X the caster announces for a spell, though no
/// `{X}` of its mana cost shows it (CR 107.3a, 601.2b, 701.9a): an additional
/// cost of a spell. Read at the cost stage as a [`crate::spell::leg::DISCARD`]
/// of that many; `n` unused, the filter the cards' own.
pub use crate::part::DISCARD_X;

/// Exile as many cards from the caster's graveyard as the announced X (CR
/// 107.3a, 601.2b, 406.2): an additional cost of a spell. Read at the cost
/// stage as an [`EXILE_FROM_GRAVEYARD`] of that many; `n` unused.
pub use crate::part::EXILE_GY_X;

/// Waterbend (CR 701.67a, 701.67b): nothing to pay of its own. For each of at most `n` generic mana of
/// the whole cost, which its mana is part of, the payer may tap an untapped artifact or creature they
/// control rather than pay that mana. The filter is unused.
pub use crate::part::HELPED;

/// The number of a [`HELPED`] part of an ability by which an untapped creature is tapped for any mana of the total,
/// as convoke has it for a spell (CR 702.51a), and nothing else helps.
pub const EACH_MANA: u16 = 0x00FF;

/// Waterbend {X} (CR 107.3a, 701.67a): a [`HELPED`] of `n` times the X that is announced.
pub use crate::part::HELPED_X;

/// Reveals every card in the caster's hand at once as a casting cost, asking
/// nothing; an empty hand pays it (CR 118.3, 118.9, 601.2b, 701.16a).
pub use crate::part::REVEAL_HAND;

/// Put `n` cards from the activator's own hand on top of their owner's library
/// as a cost (CR 118.3, 400.3, 602.2b): one `Choose` decision per card, each a
/// card of that hand that passes the filter.
pub use crate::part::PUT_FROM_HAND_TOP;

/// Exile `n` objects as a cost, each a permanent the activator controls or a
/// card in the activator's graveyard that passes the filter (CR 118.3, 602.2b,
/// 406.2, 702.167a): craft's materials. One `Choose` decision per object.
pub use crate::part::CRAFT_EXILE;

/// "Exile `n` or more" of them (CR 601.2b, 702.167a): their number is announced, `n` (the high byte) at
/// least ([`least_x`]), and paid as a [`CRAFT_EXILE`] of that many.
pub use crate::part::CRAFT_EXILE_X;

/// Whether what pays a leg of kind `k` is material of a craft ability (CR 702.167a, 702.167c).
#[must_use]
pub const fn crafts(k: u8) -> bool {
    k == CRAFT_EXILE || k == CRAFT_EXILE_X
}

/// The mana cost of the ability's own source is part of the ability's mana
/// cost (CR 118.6, 202.1, 602.2b): the granted-ability decode adds that face's
/// printed mana cost to `Ability::cost` before the total is locked, so
/// reductions and increases apply after it (CR 601.2f); `{X}` in it is 0 (CR
/// 107.3g), its hybrid and Phyrexian symbols are announced as the ability's
/// own (CR 107.4e, 107.4f), and a source with no mana cost cannot pay it (CR
/// 118.6). Not paid at the cost stage; `n` is 0, or [`OF_ITS_CARD`].
pub use crate::part::MANA_COST_OF_SOURCE;

/// `n` of a [`MANA_COST_OF_SOURCE`] leg: the mana cost printed on the source's card, though the permanent is face down
/// (CR 701.40b, 701.58b). Only the engine's own turn-up ability has it.
pub const OF_ITS_CARD: u16 = 1;

/// Never paid: activate only if some opponent of the activator still in the
/// game passes the [`crate::spell::leg::REQUIRES_CONTROL`] test of the same `n`
/// and filter, read with that opponent in the activator's place (CR 602.5b,
/// 102.2, 800.4a): permanents they control, cards in their graveyard, a tally
/// of theirs this turn, their turn. With [`OPP_POISON`] in `n` it tests their
/// poison counters instead.
pub use crate::part::REQUIRES_OPPONENT;
/// Sacrifice every permanent the activator controls that passes the filter,
/// all at once (CR 602.2b, 701.21a): nothing is chosen, so no `Choose`
/// decision, and none at all pays it. `n` unused.
pub use crate::part::SACRIFICE_ALL;
/// With [`REQUIRES_OPPONENT`]: the opponent has at least `n & 0xFF` poison
/// counters (CR 122.1f). The bit is `REQUIRES_CONTROL`'s max-speed mode, which
/// no opponent leg carries; the filter is unused.
pub const OPP_POISON: u16 = 0x0100;
/// With [`REQUIRES_OPPONENT`]: the opponent controls more phased-in permanents
/// passing the filter than the activator does (CR 602.5b, 109.5: "an opponent
/// controls more lands than you"). The bit is `REQUIRES_CONTROL`'s life mode,
/// which no opponent leg carries; `n & 0xFF` is the lead that is not enough yet, 0 for "more".
pub const OPP_MORE: u16 = 0x8000;
/// With [`REQUIRES_OPPONENT`] and `leg::CARDS_IN`: the activator is asked too, "a player has one or fewer
/// cards in hand" (CR 602.5, 102.1). The bit is the tally mode's, which a card count never reads.
pub const ANYONE: u16 = 0x0200;

/// Whether `k` is an additional-cost leg that pays the X announced with the
/// spell, though no `{X}` of its mana cost shows it (CR 107.3a): life, cards,
/// permanents sacrificed ([`SACRIFICE_X`] in an additional-cost record), counters ([`BLIGHT_X`]), or mana with helpers ([`HELPED_X`]).
pub const fn pays_x(k: u8) -> bool {
    matches!(
        k,
        HELPED_X | LIFE_X | DISCARD_X | EXILE_GY_X | SACRIFICE_X | BLIGHT_X
    )
}

/// Whether `k` is a tap-for-total-power leg: crew's, saddle's or another ability's (CR 702.122a,
/// 702.171a).
pub const fn taps_power(k: u8) -> bool {
    k == crate::spell::leg::TAP_POWER || k == TAP_POWER_SADDLE || k == TAP_POWER_PLAIN
}
