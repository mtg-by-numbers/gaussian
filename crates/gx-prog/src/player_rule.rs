//! `gx-prog::player_rule`: a face's rules that name a player
//! (CR 402.2, 305.2, 601.3e, 702.11c), read through
//! `gx_view::ce::part::Program::player_rules`.
//!
//! One [`PlayerRule`] is a static whose subject is a player rather than the
//! battlefield: "you have no maximum hand size" (CR 402.2), "you may play an
//! additional land on each of your turns" (CR 305.2), "you may cast creature
//! spells as though they had flash" (CR 601.3e, 702.8a) and "you have
//! hexproof" (CR 702.11c). A face holds at most [`MAX_PER_FACE`] of them.
//! The rules that name an object stay where they are: combat's checks
//! (`crate::combat`), layer parts and the rule parts of the layer walk.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Filter;

/// `GRANT_RULE`'s kind operand for the rule `kind`, without its flag: bits 0 to 3 are the kind
/// within its page and bit 6 the page (kinds 16 to 31), since bit 4 is [`UNTIL_NEXT_TURN`].
pub const fn operand(kind: u8) -> u16 {
    // The two pages end at 31: no effect gives a later kind.
    if kind > 31 {
        return u16::MAX;
    }
    (kind as u16 & 15) | ((kind as u16 >> 4 & 1) << 6)
}

/// The kind a `GRANT_RULE` operand names once its flag is off ([`operand`]); a number above 31
/// is no kind.
pub const fn of_operand(code: u16) -> u16 {
    if code & !0x4F != 0 {
        return u16::MAX;
    }
    (code & 15) | ((code & 0x40) >> 2)
}

/// The bits of a turn row's number that says which spells a rule about spells covers (CR 205.2).
pub mod spells {
    /// Every spell.
    pub const ANY: u16 = 1;
    /// Creature spells.
    pub const CREATURE: u16 = 2;
    /// Instant spells.
    pub const INSTANT: u16 = 4;
    /// Sorcery spells.
    pub const SORCERY: u16 = 8;
    /// Of a [`super::kind::NEXT_SPELL`] row: its player may cast that spell as though it had flash
    /// (CR 601.3e, 702.8a); without it (and without [`PLUS_ONE`] or [`HAND_TO_HAND`]) the spell can't
    /// be countered. With none of the bits above, the spells are those of the creature type in the
    /// link row of the same owner (CR 607.2d).
    pub const AS_FLASH: u16 = 16;
    /// Of a [`super::kind::NEXT_SPELL`] row: the spell can't be countered even when another bit
    /// (such as [`AS_FLASH`]) is also set (CR 101.2, 611.2a).
    pub const UNCOUNTERABLE: u16 = 32;
    /// Of a [`super::kind::NEXT_SPELL`] row: the creature spell enters with an additional +1/+1
    /// counter on it (CR 614.1c, 611.2a).
    pub const PLUS_ONE: u16 = 64;
    /// Of a [`super::kind::NEXT_SPELL`] row: covers only a spell cast from its owner's hand; as it
    /// resolves it goes to its owner's hand instead of into its owner's graveyard (CR 608.2n, 614.1a).
    pub const HAND_TO_HAND: u16 = 128;
    /// The bits that say which spells.
    pub const SET: u16 = ANY | CREATURE | INSTANT | SORCERY;
}

/// Most player rules one face holds.
pub const MAX_PER_FACE: usize = 4;

/// What a player rule grants (CR 402.2, 305.2, 601.3e, 702.11c): below 64, for the bits of [`whom`].
pub mod kind {
    /// No rule.
    pub const NONE: u8 = 0;
    /// The seat's maximum hand size (CR 402.2): `n` is 0 for none at all, else how much larger it is, or
    /// smaller, as an `i8`.
    pub const HAND_SIZE: u8 = 1;
    /// The seat may play `n` more lands each turn (CR 305.2).
    pub const EXTRA_LANDS: u8 = 2;
    /// The seat may cast the spells [`PlayerRule::filter`] passes as though
    /// they had flash (CR 601.3e, 702.8a).
    pub const FLASH_FOR: u8 = 3;
    /// The seat has hexproof: an opponent's spell or ability can't target it
    /// (CR 702.11c). `n` below its condition says which such keyword it is ([`ward`](super::ward)).
    pub const HEXPROOF: u8 = 4;
    /// The seat may cast, from the top of its library, the spells
    /// [`PlayerRule::filter`] passes (CR 601.3, 401.5); [`permit`] bits in
    /// `n` say whether it may also look at that card any time and spend mana
    /// of any type on the spells the filter passes.
    pub const PLAY_FROM_TOP: u8 = 5;
    /// The seat may cast, from its hand, the spells [`PlayerRule::filter`]
    /// passes without paying their mana costs (CR 118.9, 601.3).
    pub const CAST_FROM_HAND_FREE: u8 = 6;
    /// Each turn the seat may play a land and cast one permanent spell of each
    /// permanent type from its graveyard (CR 305.2, 601.3, 205.2a).
    pub const PLAY_FROM_GRAVE_PER_TYPE: u8 = 7;
    /// The seat may spend mana as though it were mana of any type to cast the
    /// spells [`PlayerRule::filter`] passes, from any zone (CR 609.4b).
    pub const SPEND_ANY_TYPE: u8 = 8;
    /// The seat's unspent mana of the type [`PlayerRule::n`] names (W U B R G
    /// as 0 to 4) does not empty as a step or phase ends (CR 500.5, 106.4); over
    /// [`retain::BECOMES`](super::retain::BECOMES), what would empty becomes that type instead;
    /// [`retain::COSTS_LIFE`](super::retain::COSTS_LIFE) keeps nothing.
    pub const RETAIN_MANA: u8 = 9;

    /// The seat may play, from its graveyard, the land cards
    /// [`PlayerRule::filter`] passes; each play is the turn's land play, with
    /// no allowance of its own (CR 305.1, 305.2, 601.3).
    pub const PLAY_LANDS_FROM_GRAVE: u8 = 10;

    /// The seat may cast one spell [`PlayerRule::filter`] passes each turn (or any number of them)
    /// from a zone, for its mana cost or for free; [`limited`] bits in `n`
    /// name the zone and the terms. The use is the source permanent's own
    /// (CR 118.9, 601.3, 514.2, 400.7).
    pub const PLAY_LIMITED: u8 = 11;

    /// The seat's boast abilities cost [`PlayerRule::n`] generic mana less
    /// (CR 702.142a, 601.2f, 118.7a).
    pub const REDUCE_BOAST: u8 = 12;

    /// As [`REDUCE_BOAST`], for each permanent the seat controls that
    /// [`PlayerRule::filter`] passes.
    pub const REDUCE_BOAST_EACH: u8 = 13;

    /// The seat's permanents that [`PlayerRule::filter`] passes untap during each other player's
    /// untap step too (CR 502.3, 611.3a): always when `n` is 0, else only while the condition
    /// `n - 1` of the face's `Program::repl_cond` holds.
    pub const UNTAP_OTHERS: u8 = 14;

    /// The seat may cast spells from its graveyard for the turn (CR 601.3,
    /// 611.2a): a `GRANT_RULE` row whose `n` is `1` for any spell, or
    /// `1 + subtype_id` (`2..=255`) for spells of one subtype.
    pub const CAST_FROM_GRAVE: u8 = 15;

    /// Players can't cast the spells [`PlayerRule::filter`] passes, whichever
    /// way they would (CR 101.2, 601.3), always or on a condition ([`ban`](super::ban) in `n`).
    pub const CANT_CAST: u8 = 16;

    /// Players skip a step (CR 614.10): [`skip`](super::skip) packs the step id
    /// and the conditional replacement index (`Program::repl_cond`) into `n`.
    pub const SKIP_STEP: u8 = 17;

    /// The permanent with the rule may stay tapped in its controller's untap step (CR 502.3): that
    /// player chooses as the step untaps.
    pub const KEEP_TAPPED: u8 = 18;

    /// The seat can't untap more than the low five bits of `n` of the permanents [`PlayerRule::filter`]
    /// passes in its untap step (CR 502.3), always or on a condition ([`gate`](super::gate) in `n`).
    pub const UNTAP_LIMIT: u8 = 19;

    /// Players play with cards revealed (CR 401.5, 402.3, 701.20): [`shown`](super::shown) in `n` says
    /// which cards.
    pub const SHOWN: u8 = 20;

    /// The spells [`PlayerRule::filter`] passes can't be countered (CR 101.2, 701.6a); the filter is
    /// read with the rule's controller as "you". A rule of the board, so it binds [`super::whom::EACH`].
    pub const CANT_BE_COUNTERED: u8 = 21;

    /// The seat can't play lands (CR 305.2, 101.2). `n == 0` bars every zone; `n == 1`
    /// ([`cant_play_lands::FROM_HAND`](super::cant_play_lands::FROM_HAND)) bars only the hand.
    pub const CANT_PLAY_LANDS: u8 = 22;

    /// The "legend rule" doesn't apply to the permanents [`PlayerRule::filter`] passes (CR 704.5j),
    /// read as [`CANT_BE_COUNTERED`]'s.
    pub const NO_LEGEND_RULE: u8 = 23;

    /// The objects [`PlayerRule::filter`] passes can't be the targets of some spells and abilities (CR
    /// 115.1, 101.2), read as [`CANT_BE_COUNTERED`]'s; [`guard`](super::guard) in `n` says of which.
    pub const CANT_BE_TARGETED: u8 = 24;

    /// Damage that would leave the seat with less life than the low five bits of `n` leaves it with that
    /// much instead (CR 614.1, 120.3a), always or on a condition ([`gate`](super::gate) in `n`).
    pub const DAMAGE_FLOOR: u8 = 25;

    /// The seat may play cards from exile, each for its own costs (CR 305.1, 601.3, 607.2a): the cards
    /// [`PlayerRule::filter`] passes or, without one, those exiled with the permanent that has the
    /// rule. [`from_exile`](super::from_exile) in `n` names the terms; always or on a condition
    /// ([`gate`](super::gate) in `n`). No rule for a turn has this kind: a row of the turn holds
    /// only a kind below 16.
    pub const PLAY_FROM_EXILE: u8 = 26;

    /// As [`PLAY_FROM_EXILE`], to cast some spells: [`PlayerRule::filter`] names the cards too, and is asked of each face as
    /// the spell it would be (CR 601.3e). It plays no land.
    pub const CAST_EXILED: u8 = 38;

    /// Whether `k` is a permission over cards in exile: [`PLAY_FROM_EXILE`] or [`CAST_EXILED`].
    pub const fn is_from_exile(k: u8) -> bool {
        matches!(k, PLAY_FROM_EXILE | CAST_EXILED)
    }

    /// Players can't activate some abilities of the sources [`PlayerRule::filter`] passes (CR 101.2,
    /// 602.5): [`unusable`](super::unusable) in `n` says which, beside the condition of [`ban`](super::ban).
    /// No effect gives it for a turn.
    pub const CANT_ACTIVATE: u8 = 28;
    /// The objects [`PlayerRule::filter`] passes can't pay one part of a cost (CR 101.2), which
    /// [`unpaid`](super::unpaid) in `n` says.
    pub const CANT_CREW: u8 = 29;
    /// The permanent with the rule, or the one it is attached to, can't have some attachments on it
    /// ([`attached`](super::attached) in `n`; CR 101.2, 301.5, 303.4c).
    pub const CANT_BE_ATTACHED: u8 = 30;

    /// The seat may activate loyalty or equip abilities of the permanents [`PlayerRule::filter`] passes as
    /// [`loyalty`](super::loyalty) in `n` says (CR 606.3, 702.6a), always or on a condition ([`gate`](super::gate)).
    /// Above 31: no effect gives it for a turn ([`operand`](super::operand)).
    pub const LOYALTY_GRANT: u8 = 32;

    /// The seat chooses which creatures of the other players block, and how (CR 509.1a, 101.1): an effect
    /// gives it for a time. A permanent's binds [`super::whom::EACH`]: the attacking player chooses for all.
    pub const DECIDES_BLOCKS: u8 = 33;

    /// The seat's maximum hand size is the low five bits of `n` (CR 402.2), always or on a condition
    /// ([`gate`](super::gate) in `n`). The latest rule that sets it counts (CR 613.11).
    pub const HAND_SIZE_IS: u8 = 34;

    /// As [`HAND_SIZE_IS`], less the number that the condition compares (CR 402.2): there is always one.
    pub const HAND_SIZE_LESS: u8 = 35;

    /// The toughness of the objects [`PlayerRule::filter`] passes counts for their power as they are
    /// tapped for the costs that [`taps_as`](super::taps_as) in `n` names (CR 702.122a,
    /// 702.171a).
    pub const TAPS_AS: u8 = 36;

    /// The seat doesn't lose the game for having 0 or less life (CR 704.5a, 101.2). Read only for a
    /// seat at 0 or less life.
    pub const KEEPS_AT_ZERO_LIFE: u8 = 37;

    /// The seat may pay a cost rather than the mana cost of a spell it casts that [`PlayerRule::filter`]
    /// passes (CR 118.9, 601.2b), as [`instead`](super::instead) in `n` says. The cost is a record of the face
    /// with the rule ([`crate::casting::Casting::given`]): the first such rule has the first.
    pub const COST_INSTEAD: u8 = 45;

    /// Whether `k` is read before a seat gets priority or lists its casts: a play permission or
    /// [`SHOWN`] (`Program::has_play_permits`).
    pub const fn is_permit_or_shown(k: u8) -> bool {
        is_permit(k) || k == SHOWN || is_from_exile(k)
    }

    /// What the permanents cast by this face's [`PLAY_LIMITED`] permission enter with (CR 614.1c,
    /// 614.1d): `n` is the bits of [`enters`](super::enters). No permission of its own.
    pub const PLAY_LIMITED_ENTERS: u8 = 31;
    /// The abilities of the permanents that [`PlayerRule::filter`] passes are activated as though those had haste
    /// (CR 302.6, 609.4), read as [`CANT_BE_COUNTERED`]'s: `{T}` and `{Q}` alone, never an attack.
    pub const ACTIVATES_HASTY: u8 = 41;
    /// The life that the ability of rad counters would take the seat gains instead (CR 122.1i).
    pub const RADIATION_GAINS: u8 = 42;
    /// The permanents [`PlayerRule::filter`](super::PlayerRule::filter) passes can be the targets of the
    /// spells and abilities of the rule's controller as though they didn't have hexproof (CR 609.4, 702.11b),
    /// or with `n` [`DESPITE_PLAYERS`](super::DESPITE_PLAYERS) the opponents of the seat (CR 702.11c).
    pub const TARGETABLE_DESPITE: u8 = 46;
    /// The seat looks at [`PlayerRule::n`](super::PlayerRule::n) more cards each time it surveils (CR 701.25b).
    pub const SURVEIL_MORE: u8 = 43;
    /// The damage marked on the permanents [`PlayerRule::filter`](super::PlayerRule::filter) passes isn't removed
    /// as a turn is cleaned up (CR 514.2, 120.6).
    pub const DAMAGE_STAYS: u8 = 55;
    /// The planeswalkers [`PlayerRule::filter`](super::PlayerRule::filter) passes aren't put into a graveyard for
    /// having loyalty 0 (CR 306.9, 704.5i).
    pub const KEEPS_AT_ZERO_LOYALTY: u8 = 56;
    /// A creature [`PlayerRule::filter`](super::PlayerRule::filter) passes whose power is below 0 assigns combat
    /// damage as though it were as far above 0 (CR 510.1a, 609.4).
    pub const POSITIVE_POWER: u8 = 57;
    /// Ward abilities of the permanents [`PlayerRule::filter`](super::PlayerRule::filter) passes don't trigger
    /// (CR 101.2, 603.2, 702.21a).
    pub const NO_WARD_TRIGGERS: u8 = 58;
    /// The seat attacks with at least one creature each combat if able (CR 508.1d): anybody if `n` is 0, the
    /// controller of the rule or a planeswalker of theirs if it is 1.
    pub const ATTACKS_WITH_ONE: u8 = 40;
    /// The seat reveals the first card it draws each turn as it draws it (CR 121.2, 701.20a): `n` is the bits
    /// of [`first_draw`](super::first_draw).
    pub const REVEAL_FIRST_DRAW: u8 = 44;
    /// Plot and the top card of the seat's library (CR 116.2k, 702.170a): `n` is a bit of
    /// [`plots`](super::plots).
    pub const PLOTS_TOP: u8 = 47;
    /// While voting the seat has one more vote (CR 701.38d): one it has to cast when `n` is 0, else one it may.
    pub const ADDITIONAL_VOTE: u8 = 48;
    /// The seat can't search a library (CR 101.2, 701.23a): a search it would make finds nothing and is none.
    pub const CANT_SEARCH: u8 = 49;
    /// A search looks only at the top `n` cards of the library (CR 701.23, 614.1a).
    pub const SEARCH_TOP: u8 = 61;
    /// The seat can't become the monarch (CR 101.2, 726.4).
    pub const CANT_BECOME_MONARCH: u8 = 51;

    /// A row of `ATTACK_NEXT_TURN`: the seat's creatures attack the object that owns the row
    /// during the seat's next turn if able (CR 508.1d, 611.2a). It has the kind [`NONE`], the
    /// one no face's rule has (every other kind is taken), so no reader of a rule sees it.
    pub const ATTACK_OBJECT: u8 = NONE;

    /// The seat may cast one spell each turn, or play one land with [`yards::LAND`](super::yards::LAND) in `n`, out
    /// of the cards in every graveyard that [`PlayerRule::filter`] passes, for its own costs (CR 305.1, 601.3). The
    /// use is the source permanent's own, as [`PLAY_LIMITED`]'s.
    pub const PLAY_FROM_YARDS: u8 = 50;

    /// Whether `k` is one of the play permissions (CR 601.3), or the
    /// spend-as-any-type rule or [`COST_INSTEAD`], which the cast listing reads with them.
    pub const fn is_permit(k: u8) -> bool {
        (k >= PLAY_FROM_TOP && k <= SPEND_ANY_TYPE)
            || k == PLAY_LANDS_FROM_GRAVE
            || k == PLAY_LIMITED
            || k == COST_INSTEAD
            || k == PLAY_FROM_YARDS
            || k == PLOTS_TOP
    }
    /// What holds of the next spell the seat casts this turn that the row's number covers
    /// ([`super::spells`]): it can't be countered (CR 101.2), or it may be cast as though it had flash
    /// ([`super::spells::AS_FLASH`], CR 601.3e). A turn row only, used up by that cast (CR 601.2i, 611.2a).
    pub const NEXT_SPELL: u8 = 27;
}

/// The bits of a [`kind::REVEAL_FIRST_DRAW`] rule's `n`.
pub mod first_draw {
    /// Only in the seat's own turns.
    pub const OWN_TURN: u8 = 1;
    /// The seat may reveal the card; without it, it does.
    pub const MAY: u8 = 2;
}

/// Whom a rule binds, relative to the controller of the permanent with the rule (CR 109.5, 102.3):
/// the two high bits of [`PlayerRule::kind`], above every [`kind`]. [`PlayerRule::binds`] reads them.
pub mod whom {
    /// The controller alone.
    pub const CONTROLLER: u8 = 0;
    /// Every player.
    pub const EACH: u8 = 1 << 6;
    /// Each opponent of the controller.
    pub const OPPONENTS: u8 = 2 << 6;
    /// The one player the permanent names: the one it is attached to, the controller of what it is attached to
    /// or the one it chose (CR 303.4b, 607.2d). Only the store knows, so [`PlayerRule::binds`](super::PlayerRule::binds)
    /// says no and its reader asks (`gx_core::control::player_rules::bears`).
    pub const NAMED: u8 = 3 << 6;
    /// The bits.
    pub const MASK: u8 = 3 << 6;
}

/// The bits of a [`kind::CANT_CAST`] rule's `n`: 0, [`KEPT`](ban::KEPT), [`NOT_SORCERY_TIME`](ban::NOT_SORCERY_TIME),
/// [`EXILED`](ban::EXILED), or a `Program::repl_cond` index (CR 101.2, 601.3): when [`COND`] (bit 7) is set, bits `4..7` hold the `0..=7` index.
pub mod ban {
    /// Bit 7 set: the ban is gated by a `Program::repl_cond` row.
    pub const COND: u8 = 0x80;

    /// Bit 0 set: it asks about what the record of the effect that gives it keeps (CR 608.2h, 611.2d): the
    /// name, when the filter reads the chosen name, else the mana value of the spells (CR 202.3). Never
    /// with [`COND`].
    pub const KEPT: u8 = 1;

    /// Bit 1 set: it holds whenever the player could not cast a sorcery (CR 307.5): "can cast spells only any
    /// time they could cast a sorcery". Never with [`COND`].
    pub const NOT_SORCERY_TIME: u8 = 2;

    /// Bit 2 set: the name its filter reads as the chosen one is that of each card exiled with the permanent
    /// under link 0 (CR 201.2a, 607.2a). Never with [`KEPT`].
    pub const EXILED: u8 = 4;

    /// Packs the condition of a ban (`cond_idx` in `0..8`).
    pub const fn encode_cond(cond_idx: u8) -> u8 {
        COND | ((cond_idx & 0x07) << 4)
    }

    /// Whether the ban is gated by a `Program::repl_cond` row.
    pub const fn is_cond(n: u8) -> bool {
        n & COND != 0
    }

    /// Index into `Program::repl_cond` (`0..8`) of a conditional ban.
    pub const fn cond_idx(n: u8) -> u16 {
        ((n >> 4) & 0x07) as u16
    }
}

/// What the record of an effect that gives a player an ability keeps in its first register, by the
/// part's `t` (CR 608.2h, 611.2d): a number or a name found as the effect was made. The second register
/// stays 0, so that the two are never taken for an object.
pub mod kept {
    /// The number.
    pub const NUMBER: u8 = 0;
    /// The first name of a word of names; no record when there is none.
    pub const NAME: u8 = 1;
    /// The second name of a word of names (CR 709.5); no record when there is none.
    pub const SECOND_NAME: u8 = 2;
}

/// The part of a cost that a [`kind::CANT_CREW`] rule's objects can't pay.
pub mod unpaid {
    /// To be tapped for a crew cost (CR 702.122d).
    pub const CREW: u8 = 0;
    /// To be returned for a beam me up cost (CR 702.196b).
    pub const BEAM_UP: u8 = 1;
}

/// The bits 3 to 6 of a [`kind::CANT_ACTIVATE`] rule's `n`, below them [`unusable::IN_COMBAT`]: which abilities. 0 (all of them) and 4
/// (those with {T} in the cost) are reserved: they would stop mana abilities, which no payment asks yet.
pub mod unusable {
    /// All but mana abilities (CR 605.1a).
    pub const NOT_MANA: u8 = 1;
    /// Loyalty abilities (CR 606.1).
    pub const LOYALTY: u8 = 2;
    /// Cycling abilities (CR 702.29a).
    pub const CYCLING: u8 = 5;
    /// All but mana abilities and loyalty abilities (CR 605.1a, 606.1).
    pub const NOT_MANA_OR_LOYALTY: u8 = 6;
    /// Power-up abilities (CR 702.193a).
    pub const POWER_UP: u8 = 7;

    /// The bit for a ban that holds only during combat (CR 506.1).
    pub const IN_COMBAT: u8 = 1;
    /// The bit for a ban that holds only during its controller's turn (CR 102.1).
    pub const YOUR_TURN: u8 = 2;

    /// `n` of the abilities `which`, without a condition.
    pub const fn pack(which: u8) -> u8 {
        which << 3
    }

    /// The abilities `n` names.
    pub const fn which(n: u8) -> u8 {
        n >> 3 & 0x0F
    }
}

/// What a [`kind::LOYALTY_GRANT`] rule's `n` says beside its condition (CR 606.3). Each lifts one limit; every
/// other limit stays.
pub mod loyalty {
    /// Any time the player could cast an instant, not only in their main phase with an empty stack.
    pub const ANY_TIME: u8 = 1;
    /// Two activations a turn for each permanent, not one. Two such rules are still two.
    pub const TWICE: u8 = 2;
    /// Equip abilities any time the player could cast an instant (CR 702.6a), whatever permanent has them.
    pub const EQUIP_ANY_TIME: u8 = 4;
    /// Each power-up ability once more than its permanent could for good (CR 702.193a, 602.5b). Two such rules are
    /// two more.
    pub const POWER_UP_AGAIN: u8 = 8;
    /// Exhaust abilities as though they had not been activated (CR 702.177a, 602.5b), whatever permanent has them.
    pub const EXHAUST_UNUSED: u8 = 16;
}

/// The costs of a [`kind::TAPS_AS`] rule, in its `n`.
pub mod taps_as {
    /// A crew cost (CR 702.122a).
    pub const CREW: u8 = 1;
    /// A saddle cost (CR 702.171a).
    pub const SADDLE: u8 = 2;
    /// A station cost (CR 702.184c): both cost bits, which no crew or saddle rule uses.
    pub const STATION: u8 = CREW | SADDLE;
    /// Not its toughness: the number it has is [`MORE`] greater (CR 609.4).
    pub const GREATER: u8 = 4;
    /// How much greater.
    pub const MORE: i64 = 2;
    /// The most rows [`host`] can name.
    pub const HOSTS: u16 = 32;

    /// The place in the face's `Program::repl_cond` of what is crewed or saddled so (a Vehicle, a Mount):
    /// the high five bits.
    pub const fn host(n: u8) -> u16 {
        (n >> 3) as u16
    }

    /// The cost that the leg of kind `kind` is, 0 for one that neither crews nor saddles.
    pub const fn cost(kind: u8) -> u8 {
        match kind {
            crate::spell::leg::TAP_POWER => CREW,
            crate::spell_legs::TAP_POWER_SADDLE => SADDLE,
            _ => 0,
        }
    }
}

/// The value of [`kind::CANT_PLAY_LANDS`]'s `n`.
pub mod cant_play_lands {
    /// Only lands from the player's hand are barred (CR 305.1, 101.2); `0` bars every zone.
    pub const FROM_HAND: u8 = 1;
}

/// The bits of a [`kind::CANT_BE_ATTACHED`] rule's `n`.
pub mod attached {
    /// No Aura but the permanent with the rule.
    pub const AURA: u8 = 1;
    /// No Equipment.
    pub const EQUIPMENT: u8 = 1 << 1;
    /// Said of what the permanent with the rule is attached to; without it, of that permanent itself.
    pub const OF_HOST: u8 = 1 << 2;
}

/// The bits of a [`kind::SHOWN`] rule's `n`: the cards.
pub mod shown {
    /// The players' hands; without it the top card of their libraries.
    pub const HAND: u8 = 4;
    /// Each player sees only their own such cards, at any time (CR 401.5); without it every player does.
    pub const ALONE: u8 = 8;
    /// The face-down creatures that other players control, always with [`ALONE`]: the seat sees them
    /// (CR 708.5).
    pub const FACE_DOWN: u8 = 0x10;
    /// The cards in exile that the filter passes, or with no filter those exiled with this, always with
    /// [`ALONE`]: the seat sees them (CR 406.3, 607.2a).
    pub const EXILED: u8 = 0x20;
}

/// The bits of a [`kind::CANT_BE_TARGETED`] rule's `n`: the low seven are the place in the face's
/// condition rows of the filter of what may not target.
pub mod guard {
    /// The rule is about every card in a graveyard, not about permanents.
    pub const GRAVEYARDS: u8 = 0x80;

    /// The place of the filter.
    pub const fn index(n: u8) -> u16 {
        (n & !GRAVEYARDS) as u16
    }
}

/// Packing of [`PlayerRule::n`] for [`kind::SKIP_STEP`] (CR 614.10).
///
/// Low nibble (`0..4`): step id (`0..=11`, matching `gx-core::control::step::id`).
/// Bit `0x10` of an unconditional one: a skip an effect gives, used up by the first ([`skip::ONCE`]).
/// High bit (`0x80`) clear: unconditional. High bit set: conditional; bits `4..7` hold the
/// `0..=7` index into `Program::repl_cond` (which carries both the condition
/// and the inner affected filter).
pub mod skip {
    /// Bit 7 set: the skip is gated by a `Program::repl_cond` row.
    pub const COND: u8 = 0x80;

    /// Bit 4 of an unconditional skip that an effect gives a player: only the next one, and the effect ends with it
    /// (CR 611.2a, 614.10).
    pub const ONCE: u8 = 0x10;

    /// Packs an unconditional step skip.
    pub const fn encode(step: u8) -> u8 {
        step & 0x0F
    }

    /// Packs a conditional step skip (`cond_idx` in `0..8`).
    pub const fn encode_cond(cond_idx: u8, step: u8) -> u8 {
        COND | ((cond_idx & 0x07) << 4) | (step & 0x0F)
    }

    /// Whether the rule is conditional (`Program::repl_cond`).
    pub const fn is_cond(n: u8) -> bool {
        n & COND != 0
    }

    /// Step id (`0..=11`).
    pub const fn step(n: u8) -> u8 {
        n & 0x0F
    }

    /// Index into `Program::repl_cond` (`0..8`) of a conditional skip.
    pub const fn cond_idx(n: u8) -> u16 {
        ((n >> 4) & 0x07) as u16
    }
}

/// The bits of a [`kind::PLAY_LIMITED`] rule's `n`: a zone (none set is the
/// graveyard) and the terms.
pub mod limited {
    /// The spell is cast without paying its mana cost (CR 118.9).
    pub const FREE: u8 = 1;
    /// Only during the seat's own turns (CR 601.3).
    pub const YOUR_TURN: u8 = 2;
    /// From the seat's hand.
    pub const HAND: u8 = 4;
    /// From the top card of the seat's library (CR 401.5).
    pub const TOP: u8 = 8;
    /// Any number of times: a cast spends no use.
    pub const ANY_NUMBER: u8 = 16;
    /// The graveyard: no zone bit.
    pub const GRAVE: u8 = 0;
    /// The graveyard too, and a land that passes the filter may be played with the use (CR 305.1). The bits
    /// above these hold the condition ([`gate`](super::gate)).
    pub const GRAVE_LANDS: u8 = HAND | TOP;
    /// The top card of the library too, and a land may be played with the use: what is [`HAND`] without
    /// [`FREE`], for a card of the hand is cast at its own cost with no permission.
    pub const TOP_LANDS: u8 = HAND;
    /// The zone bits.
    pub const ZONE: u8 = HAND | TOP;

    /// The zone of `n`: [`HAND`], [`TOP`] or [`GRAVE`].
    pub const fn zone(n: u8) -> u8 {
        if n & ZONE == GRAVE_LANDS {
            GRAVE
        } else if lands(n) {
            TOP
        } else {
            n & ZONE
        }
    }

    /// Whether the use of `n` is for a land too.
    pub const fn lands(n: u8) -> bool {
        n & ZONE == GRAVE_LANDS || n & (ZONE | FREE) == TOP_LANDS
    }

    /// `n` of a rule from `zone` ([`HAND`], [`TOP`] or [`GRAVE`]) with the terms.
    pub const fn bits(zone: u8, free: bool, your_turn: bool) -> u8 {
        zone | if free { FREE } else { 0 } | if your_turn { YOUR_TURN } else { 0 }
    }
}

/// The bits of a [`kind::COST_INSTEAD`] rule's `n`, below its condition ([`gate`]).
pub mod instead {
    /// Once each turn (CR 514.2, 400.7).
    pub const ONCE: u8 = 1;
    /// Only during the seat's own turns (CR 102.1).
    pub const YOUR_TURN: u8 = 2;
    /// Only for the first spell that the seat casts in the turn (CR 601.2i).
    pub const FIRST: u8 = 4;
}

/// The `n` of a [`kind::PLAY_FROM_YARDS`] rule, below its condition ([`gate`]).
pub mod yards {
    /// The use is for a land, else for a spell.
    pub const LAND: u8 = 1;
}

/// What a [`kind::HEXPROOF`] rule keeps off its seat, in `n` below the condition ([`gate::plain`]).
pub mod ward {
    /// Being the target of an opponent's spells and abilities: hexproof (CR 702.11c).
    pub const HEXPROOF: u8 = 0;
    /// Being the target of any spell or ability: shroud (CR 702.18a).
    pub const SHROUD: u8 = 1;
    /// What an object that [`PlayerRule::filter`](super::PlayerRule::filter) passes does to it, as
    /// protection says: targeting, Auras and damage (CR 702.16b, 702.16c, 702.16e).
    pub const PROTECTION: u8 = 2;
}

/// The bits of a [`kind::PLAY_LIMITED_ENTERS`] rule's `n`.
pub mod enters {
    /// It enters tapped (CR 614.1d).
    pub const TAPPED: u8 = 1;
    /// It enters with a finality counter (CR 122.1h, 614.1c).
    pub const FINALITY: u8 = 2;
    /// A spell cast so goes to exile where it would be put into a graveyard (CR 614.1a).
    pub const INTO_EXILE: u8 = 4;
    /// No term of the spell: a trigger of the permanent hears that its permission was used, by a spell or by a
    /// land (CR 603.12).
    pub const HEARD: u8 = 8;
    /// A spell cast from the top of the library by the face's [`kind::PLAY_FROM_TOP`](super::kind::PLAY_FROM_TOP)
    /// may be cast as though it had flash (CR 601.3e).
    pub const FLASH: u8 = 16;
    /// Each spell cast by the permission costs what the face's record for this rule says ([`super::names_cost`]):
    /// more, or that rather than its mana cost (CR 118.8, 118.9).
    pub const COST: u8 = 32;
    /// A creature spell cast by the permission enters with an additional +1/+1 counter (CR 614.1c).
    pub const CREATURE_PLUS: u8 = 64;
}

/// Whether `r` names a cost that its face gives (`gx_prog::casting::Casting::given`): the first such rule of a face
/// the first such record, and so on.
pub const fn names_cost(r: &PlayerRule) -> bool {
    match r.what() {
        kind::COST_INSTEAD => true,
        kind::PLAY_LIMITED_ENTERS => r.n & enters::COST != 0,
        _ => false,
    }
}

/// `n` of [`kind::TARGETABLE_DESPITE`]: the rule is about players, not permanents (CR 702.11c).
pub const DESPITE_PLAYERS: u8 = 1;
/// `n` of [`kind::TARGETABLE_DESPITE`]: the rule is about permanents, for the spells and abilities of every player.
pub const DESPITE_BY_ALL: u8 = 2;

/// `n` of [`kind::CANT_BE_COUNTERED`]: the rule is about abilities too, not spells alone (CR 113.7a, 701.6a).
pub const NOR_ABILITIES: u8 = 1;
/// `n` of [`kind::CANT_BE_COUNTERED`]: bit 7 set means the spell can't be countered only by spells
/// (not abilities) that have at least one colour in bits `0..5` (WUBRG order; CR 101.2, 701.6a).
pub const BY_SPELL_COLOURS: u8 = 0x80;

/// The condition a rule of the kinds [`gate::takes`] names holds under, in the top three bits of its
/// `n`: 0 for none, else 1 plus the index into `Program::repl_cond` (CR 611.3a).
pub mod gate {
    use super::{PlayerRule, kind};

    /// The place of the three bits.
    const SHIFT: u8 = 5;

    /// `n` with the condition at `idx`, or `None` when the bits do not hold it.
    pub const fn with(n: u8, idx: usize) -> Option<u8> {
        if idx < 7 && n >> SHIFT == 0 {
            Some(n | (idx as u8 + 1) << SHIFT)
        } else {
            None
        }
    }

    /// `n` without its condition: the count of [`kind::EXTRA_LANDS`], among others.
    pub const fn plain(n: u8) -> u8 {
        n & ((1 << SHIFT) - 1)
    }

    /// The index of the condition, if there is one.
    pub const fn index(n: u8) -> Option<u16> {
        match n >> SHIFT {
            0 => None,
            k => Some(k as u16 - 1),
        }
    }

    /// Whether a rule of kind `k` may hold under a condition: a play permission
    /// ([`kind::is_permit`], [`kind::PLAY_FROM_EXILE`]), hexproof, additional land plays, "as though they had flash", a limit on
    /// untapping, a floor of life, more freedom with loyalty abilities, a maximum hand size
    /// that is set and a ban on land plays.
    pub const fn takes(k: u8) -> bool {
        kind::is_permit(k)
            || kind::is_from_exile(k)
            || matches!(
                k,
                kind::HEXPROOF
                    | kind::EXTRA_LANDS
                    | kind::FLASH_FOR
                    | kind::UNTAP_LIMIT
                    | kind::DAMAGE_FLOOR
                    | kind::LOYALTY_GRANT
                    | kind::HAND_SIZE_IS
                    | kind::HAND_SIZE_LESS
                    | kind::CANT_PLAY_LANDS
            )
    }

    /// The index of `rule`'s condition, if its kind takes one and it has one.
    pub const fn of(rule: &PlayerRule) -> Option<u16> {
        if takes(rule.what()) {
            index(rule.n)
        } else {
            None
        }
    }
}

/// The `n` of a [`kind::PLOTS_TOP`] rule.
pub mod plots {
    /// The card has plot, for a cost equal to its mana cost (CR 702.170a).
    pub const HAS: u8 = 1;
    /// The seat may plot it from there, when [`PlayerRule::filter`](super::PlayerRule::filter) passes it.
    pub const MAY: u8 = 2;
}

/// The `n` of a [`kind::RETAIN_MANA`] rule.
pub mod retain {
    /// Added to the mana type (W U B R G C as 0 to 5) that the unspent mana the seat would lose becomes
    /// instead (CR 106.4, 614.1a).
    pub const BECOMES: u8 = 8;
    /// The seat loses 1 life for each unspent mana that it loses (CR 106.4, 119.3).
    pub const COSTS_LIFE: u8 = 16;
}

/// The low five bits of the `n` of a permission over cards in exile ([`kind::is_from_exile`]); its condition is above them ([`gate`]).
pub mod from_exile {
    /// The cards that are lands may be played (CR 305.1).
    pub const LANDS: u8 = 1;
    /// The others may be cast (CR 601.3).
    pub const CASTS: u8 = 2;
    /// Mana of any type may be spent to cast them (CR 609.4b).
    pub const ANY_MANA: u8 = 4;
    /// They may be cast as though they had flash (CR 601.3e, 702.8a).
    pub const FLASH: u8 = 8;
    /// Only during the seat's turns (CR 102.1).
    pub const YOUR_TURN: u8 = 16;
}

/// The bits of a [`kind::PLAY_FROM_TOP`] rule's `n`.
pub mod permit {
    /// The seat may look at the top card of its library any time (CR 401.5).
    pub const LOOK: u8 = 1;
    /// The seat may spend mana of any type to cast the spells the filter
    /// passes (CR 609.4b).
    pub const ANY_MANA: u8 = 2;
    /// A creature spell cast from the top by this rule gains haste until end
    /// of turn as the permanent it becomes (CR 611.2c, 400.7).
    pub const GRANT_HASTE: u8 = 4;
    /// The rule is a permission to play the lands its filter passes (CR
    /// 305.1); without it the rule is a permission to cast spells (CR 601.3)
    /// and a land card is never offered as a land play (CR 305.9).
    pub const LANDS: u8 = 8;
    /// As [`ANY_MANA`] but for any colour: {C} is not paid (CR 609.4b, 107.4c).
    pub const ANY_COLOUR: u8 = 16;
}

/// One player rule of a face (CR 402.2, 305.2, 601.3e, 702.11c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerRule {
    /// What it grants ([`kind`]) and whom it binds ([`whom`]). A reader asks [`PlayerRule::what`]
    /// and [`PlayerRule::binds`]; the bare byte is a [`kind`] only of a rule of the controller alone.
    pub kind: u8,
    /// Its count: lands for [`kind::EXTRA_LANDS`], the mana type for
    /// [`kind::RETAIN_MANA`] ([`retain`]), the condition of a [`kind::CANT_CAST`] ([`ban`]),
    /// 0 for every other kind.
    pub n: u8,
    /// The spells it covers ([`kind::FLASH_FOR`], [`kind::CANT_CAST`]), tested on their printed
    /// characteristics: [`Filter::ANY`] for every other kind.
    pub filter: Filter,
}

impl PlayerRule {
    /// A rule that grants nothing.
    pub const NONE: PlayerRule = PlayerRule {
        kind: kind::NONE,
        n: 0,
        filter: Filter::ANY,
    };

    /// What the rule grants ([`kind`]), without whom it binds.
    #[inline]
    pub const fn what(&self) -> u8 {
        self.kind & !whom::MASK
    }

    /// Whether the rule binds a seat: `own` is whether that seat controls the permanent with the
    /// rule (CR 109.5, 102.3).
    #[inline]
    pub const fn binds(&self, own: bool) -> bool {
        match self.kind & whom::MASK {
            whom::CONTROLLER => own,
            whom::EACH => true,
            whom::OPPONENTS => !own,
            _ => false,
        }
    }

    /// Whether the rule binds the one player its permanent names ([`whom::NAMED`]).
    #[inline]
    pub const fn names_player(&self) -> bool {
        self.kind & whom::MASK == whom::NAMED
    }

    /// Whether a seat finds the rule on other players' permanents too ([`crate::rare::WIDE_RULE`]). The
    /// readers of bans, skipped steps, shown cards and guarded targets look at every permanent themselves.
    /// A ban on land plays and an untap limit count whomever they bind, so that a program without one asks
    /// nothing.
    pub const fn is_wide(&self) -> bool {
        matches!(self.what(), kind::CANT_PLAY_LANDS | kind::UNTAP_LIMIT)
            || self.kind & whom::MASK != whom::CONTROLLER
                && !matches!(
                    self.what(),
                    kind::CANT_CAST
                        | kind::SKIP_STEP
                        | kind::SHOWN
                        | kind::CANT_BE_TARGETED
                        | kind::CANT_ACTIVATE
                        | kind::CANT_CREW
                        | kind::TAPS_AS
                        | kind::CANT_BE_ATTACHED
                )
    }
}

impl Default for PlayerRule {
    fn default() -> Self {
        Self::NONE
    }
}

/// Whether `rules` hold a [`kind::CANT_CAST`], [`kind::CANT_ACTIVATE`], [`kind::CANT_CREW`],
/// [`kind::TAPS_AS`] or [`kind::CANT_BE_ATTACHED`], or give a player shroud or protection ([`ward`]; CR 101.2, 601.3, 602.5,
/// 702.122d, 303.4c, 702.16b, 702.18a).
pub fn bans(rules: &[PlayerRule]) -> bool {
    rules.iter().any(|r| {
        matches!(
            r.what(),
            kind::CANT_CAST
                | kind::CANT_ACTIVATE
                | kind::CANT_CREW
                | kind::TAPS_AS
                | kind::CANT_BE_ATTACHED
        ) || r.what() == kind::HEXPROOF && gate::plain(r.n) != ward::HEXPROOF
    })
}

/// Whether `rules` hold a [`kind::CANT_BE_TARGETED`] (CR 115.1).
pub fn guards(rules: &[PlayerRule]) -> bool {
    rules.iter().any(|r| r.what() == kind::CANT_BE_TARGETED)
}

/// Whether `rules` hold a permission over cards in exile ([`kind::is_from_exile`]; CR 601.3).
pub fn plays_exile(rules: &[PlayerRule]) -> bool {
    rules.iter().any(|r| kind::is_from_exile(r.what()))
}

/// Whether a rule of `rules` names a cost for the spells of a player ([`names_cost`]; CR 118.8, 118.9).
pub fn gives_cost(rules: &[PlayerRule]) -> bool {
    rules.iter().any(names_cost)
}

/// Whether `rules` hold a [`kind::SKIP_STEP`] (CR 614.10).
pub fn skips(rules: &[PlayerRule]) -> bool {
    rules.iter().any(|r| r.what() == kind::SKIP_STEP)
}

/// `GRANT_RULE`'s kind operand with this bit set: the rule lasts until its
/// seat's next turn begins (CR 611.2a, 500.1) rather than to the turn's end.
pub const UNTIL_NEXT_TURN: u16 = 0x10;

/// Whether `ops` holds a `GRANT_RULE`, the op that gives a seat a rule for the
/// turn (CR 611.2a): the fact behind `Program::has_turn_rules`.
pub fn grants(ops: &[crate::op::d02_ir_program_filters::Op]) -> bool {
    ops.iter().any(|o| {
        o.opcode == crate::op::Opcode::GrantRule as u8
            || o.opcode == crate::op::Opcode::AttackNextTurn as u8
    })
}
