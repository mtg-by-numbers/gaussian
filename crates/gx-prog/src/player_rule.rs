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

/// Bit of `GRANT_RULE`'s kind operand: the rule lasts the rest of the game, not
/// the turn (CR 611.2a, 402.2). Not a [`kind`]: the row holds the kind alone.
pub const FOR_GAME: u16 = 0x20;

/// Most player rules one face holds.
pub const MAX_PER_FACE: usize = 4;

/// What a player rule grants (CR 402.2, 305.2, 601.3e, 702.11c).
pub mod kind {
    /// No rule.
    pub const NONE: u8 = 0;
    /// The seat has no maximum hand size (CR 402.2).
    pub const NO_MAX_HAND: u8 = 1;
    /// The seat may play `n` more lands each turn (CR 305.2).
    pub const EXTRA_LANDS: u8 = 2;
    /// The seat may cast the spells [`PlayerRule::filter`] passes as though
    /// they had flash (CR 601.3e, 702.8a).
    pub const FLASH_FOR: u8 = 3;
    /// The seat has hexproof: an opponent's spell or ability can't target it
    /// (CR 702.11c).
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
    /// as 0 to 4) does not empty as a step or phase ends (CR 500.5, 106.4).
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
    /// way they would (CR 101.2, 601.3): [`ban`](super::ban) in `n` says which
    /// players, relative to the permanent's controller.
    pub const CANT_CAST: u8 = 16;

    /// Players skip a step (CR 614.10): [`skip`](super::skip) packs the step id
    /// and either the players ([`ban`](super::ban)) or the conditional
    /// replacement index (`Program::repl_cond`) into `n`.
    pub const SKIP_STEP: u8 = 17;

    /// The permanent with the rule may stay tapped in its controller's untap step (CR 502.3): that
    /// player chooses as the step untaps.
    pub const KEEP_TAPPED: u8 = 18;

    /// Players play with cards revealed (CR 401.5, 402.3, 701.20): [`shown`](super::shown) in `n` says
    /// whose, relative to the permanent's controller, and which cards.
    pub const SHOWN: u8 = 20;

    /// Whether `k` is read before a seat gets priority or lists its casts: a play permission or
    /// [`SHOWN`] (`Program::has_play_permits`).
    pub const fn is_permit_or_shown(k: u8) -> bool {
        is_permit(k) || k == SHOWN
    }

    /// A row of `ATTACK_NEXT_TURN`: the seat's creatures attack the object that owns the row
    /// during the seat's next turn if able (CR 508.1d, 611.2a). It has the kind [`NONE`], the
    /// one no face's rule has (every other kind is taken), so no reader of a rule sees it.
    pub const ATTACK_OBJECT: u8 = NONE;

    /// Whether `k` is one of the play permissions (CR 601.3) or the
    /// spend-as-any-type rule, which the cast listing reads with them.
    pub const fn is_permit(k: u8) -> bool {
        (k >= PLAY_FROM_TOP && k <= SPEND_ANY_TYPE)
            || k == PLAY_LANDS_FROM_GRAVE
            || k == PLAY_LIMITED
    }
}

/// The players a [`kind::CANT_CAST`] rule's `n` names, and an optional
/// `Program::repl_cond` index (CR 101.2, 601.3).
///
/// Low two bits are the players (`0` binds nobody). When [`COND`] (bit 7) is
/// set, bits `4..7` hold the `0..=7` index into `Program::repl_cond`.
pub mod ban {
    /// The controller of the permanent with the rule.
    pub const YOU: u8 = 1;
    /// That player's opponents (CR 102.3).
    pub const OPPONENTS: u8 = 2;
    /// Every player.
    pub const EACH: u8 = 3;
    /// Bit 7 set: the ban is gated by a `Program::repl_cond` row.
    pub const COND: u8 = 0x80;

    /// Packs a conditional ban (`who` in `YOU..=EACH`, `cond_idx` in `0..8`).
    pub const fn encode_cond(who: u8, cond_idx: u8) -> u8 {
        COND | ((cond_idx & 0x07) << 4) | (who & 0x03)
    }

    /// Whether the ban is gated by a `Program::repl_cond` row.
    pub const fn is_cond(n: u8) -> bool {
        n & COND != 0
    }

    /// Index into `Program::repl_cond` (`0..8`) of a conditional ban.
    pub const fn cond_idx(n: u8) -> u16 {
        ((n >> 4) & 0x07) as u16
    }

    /// Whether a rule with `n` of a permanent `controller` controls binds `caster`.
    pub const fn binds(n: u8, controller: u8, caster: u8) -> bool {
        match n & 0x03 {
            YOU => controller == caster,
            OPPONENTS => controller != caster,
            EACH => true,
            _ => false,
        }
    }
}

/// The bits of a [`kind::SHOWN`] rule's `n`: the players as in [`ban`], and the cards.
pub mod shown {
    /// The players' hands; without it the top card of their libraries.
    pub const HAND: u8 = 4;
    /// Each player sees only their own such cards, at any time (CR 401.5); without it every player does.
    pub const ALONE: u8 = 8;
}

/// Packing of [`PlayerRule::n`] for [`kind::SKIP_STEP`] (CR 614.10).
///
/// Low nibble (`0..4`): step id (`0..=11`, matching `gx-core::control::step::id`).
/// High bit (`0x80`) clear: unconditional; bits `4..6` hold [`ban`] (`YOU`,
/// `OPPONENTS`, `EACH`). High bit set: conditional; bits `4..7` hold the
/// `0..=7` index into `Program::repl_cond` (which carries both the condition
/// and the inner affected filter).
pub mod skip {
    /// Bit 7 set: the skip is gated by a `Program::repl_cond` row.
    pub const COND: u8 = 0x80;

    /// Packs an unconditional step skip (`who` is a [`super::ban`] constant).
    pub const fn encode(who: u8, step: u8) -> u8 {
        ((who & 0x03) << 4) | (step & 0x0F)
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

    /// Players code ([`super::ban`]) of an unconditional skip.
    pub const fn who(n: u8) -> u8 {
        (n >> 4) & 0x03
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
    /// The zone bits.
    pub const ZONE: u8 = HAND | TOP;

    /// `n` of a rule from `zone` ([`HAND`], [`TOP`] or [`GRAVE`]) with the terms.
    pub const fn bits(zone: u8, free: bool, your_turn: bool) -> u8 {
        zone | if free { FREE } else { 0 } | if your_turn { YOUR_TURN } else { 0 }
    }
}

/// The condition a play permission ([`kind::is_permit`]) holds under, in the top three bits of its
/// `n`: 0 for none, else 1 plus the index into `Program::repl_cond` (CR 611.3a).
pub mod gate {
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

    /// `n` without its condition.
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
    /// What it grants ([`kind`]).
    pub kind: u8,
    /// Its count: lands for [`kind::EXTRA_LANDS`], the mana type for
    /// [`kind::RETAIN_MANA`], the players for [`kind::CANT_CAST`] ([`ban`]),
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
}

impl Default for PlayerRule {
    fn default() -> Self {
        Self::NONE
    }
}

/// Whether `rules` hold a [`kind::CANT_CAST`] (CR 101.2, 601.3).
pub fn bans(rules: &[PlayerRule]) -> bool {
    rules.iter().any(|r| r.kind == kind::CANT_CAST)
}

/// Whether `rules` hold a [`kind::SKIP_STEP`] (CR 614.10).
pub fn skips(rules: &[PlayerRule]) -> bool {
    rules.iter().any(|r| r.kind == kind::SKIP_STEP)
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
