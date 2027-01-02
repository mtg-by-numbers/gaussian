//! `gx-prog::casting`: a face's ways to cast it (CR 601.2b, 118.9, 702.34a), as the engine reads them
//! (`gx_view::ce::part::Program::casting`).
//!
//! One [`Casting`] is one permission of the face: flashback (CR 702.34a),
//! the card may be cast from its owner's graveyard for [`Casting::pips`], or
//! for its own mana cost with [`flag::PRINTED`], and is exiled when it
//! leaves the stack; or a permission to cast it from its owner's graveyard
//! at its own mana cost (CR 601.3, 113.6), [`Casting::yard_own`], while the
//! condition beside the record holds.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md#algorithms); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::spell::{FlexPip, Leg, Pips, Spell};

/// The flag bits of `MAY_PLAY` that give a card in exile something it keeps while it is there,
/// instead of a permission for the turn.
pub mod exiled_gains {
    /// Suspend, without a cost (CR 702.62a).
    pub const SUSPEND: u16 = 8;
    /// Its owner plotted it this turn (CR 702.170d).
    pub const PLOTTED: u16 = 16;
    /// It became foretold this turn (CR 702.143d).
    pub const FORETOLD: u16 = 32;
}

/// The face of the place of a cost that a permission names (`Program::permit`): its card is the permission's row.
pub const OF_PERMIT: u8 = 15;

/// The face of the place of a cost that belongs to an ability an effect gives a player: its card is the ability
/// (`Program::granted_static`).
pub const OF_GIVEN: u8 = 14;

/// The place of the `n`-th cost beside a spell's own that the permissions in `permits` and the faces of `cards` give
/// ([`Casting::added`]), and those of the abilities in `given` that effects give players, each with the number of its
/// ability: those of the permissions first, each card's in the order of its faces, and the abilities' last. The place is
/// the card, the face and which of its given costs it is.
pub fn added_at<'a>(
    n: u8,
    permits: impl Iterator<Item = &'a crate::side::Permit>,
    cards: impl Iterator<Item = u16>,
    records: impl Fn(u16, u8) -> &'a [Casting],
    given: impl Iterator<Item = (u16, &'a Casting)>,
) -> Option<(u16, u8, u8)> {
    let rows = (0u16..).zip(permits).filter(|(_, p)| p.cost.added());
    let rows = rows.map(|(i, _)| (i, OF_PERMIT, 0));
    let faces = cards.flat_map(|c| (0..FACES).map(move |f| (c, f)));
    let all = faces.flat_map(|(c, f)| {
        let given = records(c, f).iter().filter(|r| r.given());
        let nth = (0u8..).zip(given).filter(|(_, r)| r.added());
        nth.map(move |(i, _)| (c, f, i))
    });
    let given = given.filter(|(_, c)| c.added());
    let given = given.map(|(i, _)| (i, OF_GIVEN, 0));
    rows.chain(all).chain(given).nth(n.into())
}

/// The faces of a card.
const FACES: u8 = 3;

/// Bits of [`Casting::flags`].
pub mod flag {
    /// CR 702.34a: it may be cast from its owner's graveyard, and is exiled
    /// when it leaves the stack.
    pub const FLASHBACK: u32 = 1;
    /// The cost of the permission is the card's own mana cost.
    pub const PRINTED: u32 = 2;
    /// "This spell costs {N} less to cast" (CR 601.2f, 118.7): [`super::Casting::pips`]
    /// is the reduction; applies to the spell cast from any zone.
    pub const REDUCE: u32 = 4;
    /// A required additional cost of mana (CR 601.2b): [`super::Casting::pips`]
    /// is added to the total.
    pub const ADDITIONAL: u32 = 8;
    /// Optional additional kicker cost (CR 702.33a, 702.33b): at most two per
    /// face, in card order; [`super::Casting::pips`] is added when paid.
    pub const KICK: u32 = 16;
    /// Multikicker cost (CR 702.33c): optional additional cost paid any number
    /// of times; [`super::Casting::pips`] is added once per payment.
    pub const MULTI: u32 = 32;
    /// [`super::Casting::pips`] is the reduction for each permanent of a type in
    /// [`super::Casting::per_types`] (or subtype [`super::Casting::subtype`] when
    /// `per_types` is 0) its caster controls (CR 702.41a, 205.3).
    pub const PER_TYPE: u32 = 64;
    /// [`super::Casting::pips`] is the reduction for each point of total power
    /// of the permanents of a type in [`super::Casting::per_types`] its caster
    /// controls, CR 601.2f.
    pub const PER_POWER: u32 = 128;
    /// Its caster may cast it as though it had flash by paying
    /// [`super::Casting::pips`] more (CR 601.3c, 702.8a): the surcharge
    /// joins the total only when the cast needed the permission. (8192 is
    /// the cost choice's, CHUNK-m1plus-costs2.)
    pub const FLASH_FOR: u32 = 16384;
    /// The caster may tap an untapped permanent it controls whose card types
    /// meet [`super::Casting::per_types`] instead of paying one pip whose bit
    /// is set in [`super::Casting::pips`] (used as a 0/1 mask: W U B R G C S
    /// generic order) (CR 702.51a, 702.126a).
    pub const TAP_PAY: u32 = 256;
    /// [`super::Casting::pips`] is the mana part of an alternative cost the
    /// caster may pay instead of the printed one, with [`super::Casting::alt`]
    /// the rest (CR 601.2b, 118.9).
    pub const ALTERNATIVE: u32 = 512;
    /// With [`PER_TYPE`]: count the matching permanents of every controller, not
    /// only the caster's (CR 601.2f, 118.7a: "for each creature on the battlefield").
    pub const ANY_CONTROLLER: u32 = 1024;
    /// With [`PER_TYPE`]: count the matching cards in the caster's own graveyard,
    /// not permanents (CR 601.2f, 118.7a: "for each instant and sorcery card in
    /// your graveyard"); the card cast is on the stack by then (CR 601.2a).
    pub const FROM_YARD: u32 = 2048;
    /// One way to pay a required additional cost that is paid one way of
    /// several, chosen as the spell is announced (CR 601.2b, 118.8): the mana
    /// [`super::Casting::pips`] added to the total and the
    /// [`super::Casting::alt`] leg ("sacrifice a creature or pay {3}{B}" is
    /// two records, each with one of them). The records stand in printed
    /// order. Never read as [`ADDITIONAL`], whose pips are always added.
    /// With [`REDUCE`]: a way that makes the spell cost its pips less
    /// ([`super::Casting::cut`]). With [`MULTI`] too, one record is every way: the
    /// leg paid any number of times, the pips less for each ([`super::Casting::often`]).
    pub const CHOICE: u32 = 8192;
    /// With [`REDUCE`]: the reduction [`super::Casting::pips`] applies only
    /// while the spell's target 0 passes [`super::Casting::alt`]'s filter
    /// (CR 601.2c, 601.2f: "costs {3} less if it targets a tapped
    /// creature"), read from the chosen target as the total is locked.
    pub const TARGETS_MATCH: u32 = 32768;
    /// The caster may exile cards from their graveyard while paying this
    /// spell's total cost; each card exiled this way pays for `{1}` of its
    /// generic mana cost (CR 702.66a).
    pub const DELVE: u32 = 65536;
    /// With [`REDUCE`] (CR 601.2f, 118.7a): the reduction counts a this-turn tally
    /// (`gx_prog::spell::tally` id in [`super::Casting::subtype`]) instead of permanents.
    pub const TALLY: u32 = 131072;
    /// CR 702.81a: retrace — its owner may cast this card from their graveyard
    /// by discarding a land card as an additional cost to cast it; it is not
    /// exiled when it leaves the stack.
    pub const RETRACE: u32 = 262144;
    /// CR 702.42a: entwine — optional additional cost on a modal spell (always
    /// paired with [`KICK`]); paying it chooses all modes of the spell instead
    /// of its normal mode count (CR 118.8, 601.2b).
    pub const ENTWINE: u32 = 1048576;
    /// Cast only during the declare attackers step, and only if a creature
    /// was declared as an attacker against the caster in it (CR 601.3, 508.1).
    pub const WHEN_ATTACKED: u32 = 2097152;
    /// Jump-start (CR 702.133a): a graveyard cast for the card's own cost plus
    /// one discard of any card, and exile for the spell once off the stack.
    pub const JUMP_START: u32 = 4194304;
    /// Escape (CR 702.138a): a graveyard cast for the record's mana (`pips`)
    /// plus its one exile-from-graveyard leg (`alt`); the spell stays on the
    /// normal path off the stack and what enters is marked as escaped.
    pub const ESCAPE: u32 = 8388608;
    /// A graveyard cast for the record's mana (`pips`) plus its one non-mana
    /// leg (`alt`), like escape's but without the escaped mark (CR 601.3,
    /// 118.9): the spell stays on the normal path off the stack.
    pub const YARD_COST: u32 = 16777216;
    /// The cost in [`super::Casting::pips`] and [`super::Casting::alt`] is one this face gives to other spells
    /// (CR 118.9, `player_rule::names_cost`), never a way to cast the card itself. With [`PRINTED`] it is paid
    /// beside their own cost (CR 118.8).
    pub const GIVEN: u32 = 4096;
    /// With [`GIVEN`]: the life of [`super::Casting::alt`], or with no such leg the generic mana, is the mana value
    /// of the spell cast (CR 119.4, 202.3).
    pub const MANA_VALUE: u32 = 524_288;
    /// Cast only during [`super::Casting::window`]'s combat window (CR 506.8).
    pub const COMBAT_WINDOW: u32 = 33_554_432;
    /// With [`REDUCE`] (CR 601.2f, 118.7a): the reduction counts a value of
    /// the caster instead of permanents. [`super::Casting::subtype`] names
    /// it: 0, the size of the caster's party (CR 700.8); else the colours
    /// (WUBRG bits 0 to 4) the caster's devotion is counted to (CR 700.5).
    pub const VALUE: u32 = 67_108_864;
    /// A required additional cost paid once for each chosen target past
    /// [`super::Casting::beyond`] (CR 601.2c, 601.2f, 118.9d):
    /// [`super::Casting::pips`] holds the increase per extra target.
    pub const PER_TARGET: u32 = 1_073_741_824;
    /// Splice onto a quality (CR 702.47a, 612.10): [`super::Casting::subtype`]
    /// holds the spell subtype (1-based; 0 for none) or [`super::Casting::per_types`]
    /// the card-type bits ("instant or sorcery"), [`super::Casting::pips`] the
    /// splice mana cost, and [`super::Casting::alt`] any non-mana leg.
    pub const SPLICE: u32 = 2_147_483_648;
}

/// Combat timing window codes (CR 506.8, 506.8a-506.8e, 506.8g).
pub mod combat_window {
    /// None.
    pub const NONE: u8 = 0;
    /// "Only during combat" (CR 506.8c).
    pub const DURING_COMBAT: u8 = 1;
    /// "Only during combat before blockers are declared" (CR 506.8b, 506.8c, 506.8e).
    pub const DURING_COMBAT_BEFORE_BLOCKERS: u8 = 2;
    /// "Only during your turn, before attackers are declared" (CR 506.8a, 506.8d, 506.8e).
    pub const YOUR_TURN_BEFORE_ATTACKERS: u8 = 3;
    /// "Only before the combat damage step" (CR 506.8d, 506.8e).
    pub const BEFORE_COMBAT_DAMAGE: u8 = 4;
    /// "Only during combat after blockers are declared" (CR 506.8c, 506.8f).
    pub const DURING_COMBAT_AFTER_BLOCKERS: u8 = 5;
    /// "Only before blockers are declared", of the first combat phase (CR 506.8b, 506.8d).
    pub const BEFORE_BLOCKERS: u8 = 6;
    /// "Only before the end of combat step", of the first combat phase (CR 506.8d).
    pub const BEFORE_END_COMBAT: u8 = 7;
    /// "Not during combat" (CR 506.1).
    pub const NOT_COMBAT: u8 = 8;
    /// "Only after the upkeep step" (CR 503.1).
    pub const AFTER_UPKEEP: u8 = 9;
    /// "Only before the end step" (CR 513.1).
    pub const BEFORE_END_STEP: u8 = 10;
    /// Either main phase (CR 505.1).
    pub const MAIN: u8 = 11;
    /// The first combat phase of the turn (CR 506.1, 500.8).
    pub const FIRST_COMBAT: u8 = 12;
    /// "Only before attackers are declared", of the first combat phase (CR 506.8a, 506.8d, 506.8e).
    pub const BEFORE_ATTACKERS: u8 = 13;
    /// "Only before combat", of the first combat phase (CR 506.8d, 506.8e).
    pub const BEFORE_COMBAT: u8 = 14;
    /// "Only after combat", of the first combat phase (CR 506.8d).
    pub const AFTER_COMBAT: u8 = 15;
    /// With a step id in the low four bits (`0..=11`): only in that step (CR 500.1).
    pub const STEP: u8 = 0x10;
    /// "Only before combat or during combat before blockers are declared" (CR 506.8b, 506.8c, 506.8e).
    /// Uses an unused value past `STEP | 11`.
    pub const BEFORE_COMBAT_OR_BEFORE_BLOCKERS: u8 = 0x1C;
    /// "If it's the first end step of the turn" (CR 513.1, 500.8).
    pub const FIRST_END_STEP: u8 = 0x1D;
    /// "During extra turns" (CR 500.7).
    pub const EXTRA_TURN: u8 = 0x1E;
    /// Added to any code, or alone: only in the seat's own turns (CR 102.1).
    pub const YOURS: u8 = 0x20;
    /// Added to any code, or alone: only in another seat's turns (CR 102.1).
    pub const OPPONENTS: u8 = 0x40;
    /// The bits of a code and its riders: what an activation leg keeps
    /// (`crate::spell::leg::COMBAT_WINDOW`).
    pub const MASK: u8 = 0x7F;
}

/// The rider on a face's one alternative cost (`Program::alt_rider`): what a
/// permanent its spell, cast for that cost, became has and does (CR 702.109a,
/// 702.152a); or `BUYBACK`, the rider on its one kicker record
/// (CR 702.27a). 0 is none.
pub mod rider {
    /// Dash: haste, and it returns to its owner's hand at the beginning of the
    /// next end step (CR 702.109a).
    pub const DASH: u8 = 1;
    /// Blitz: haste, and it is sacrificed at the beginning of the next end
    /// step (CR 702.152a).
    pub const BLITZ: u8 = 2;
    /// Buyback, on the face's one kicker record (kick bit 0), not its
    /// alternative cost: the spell, kicked that way, goes to its owner's hand
    /// instead of their graveyard as it resolves (CR 702.27a). It is no
    /// permanent's rider and never asks for an alternative cost.
    pub const BUYBACK: u8 = 3;
    /// Warp: the alternative cost is offered only from the hand, and the
    /// permanent is exiled at the beginning of the next end step with
    /// permission for its owner to cast it from exile on a later turn
    /// (CR 702.185a).
    pub const WARP: u8 = 4;
    /// Sneak: the alternative cost is offered only in the caster's own declare blockers step,
    /// whatever the spell's timing, and the permanent enters tapped and attacking what the
    /// creature returned for it attacked (CR 702.190a-b).
    pub const SNEAK: u8 = 5;
    /// On the face's [`super::flag::FLASH_FOR`] record, no alternative cost: a spell cast when only that permission let
    /// it be cast becomes a permanent that its controller sacrifices at the beginning of the next cleanup step (CR
    /// 601.3, 603.7).
    pub const OWN_FLASH: u8 = 6;
}

/// Which alternative cost a spell was cast for: the value of `facts::ALT` (CR 118.9, 601.2b), 0
/// for none. A question for one of them is answered by that one alone.
pub mod alt {
    /// One that no keyword names, or whose keyword nothing asks for.
    pub const PLAIN: u8 = 1;
    /// Evoke (CR 702.74a).
    pub const EVOKE: u8 = 2;
    /// Impending (CR 702.176a).
    pub const IMPENDING: u8 = 3;
    /// Dash (CR 702.109a).
    pub const DASH: u8 = 4;
    /// Blitz (CR 702.152a).
    pub const BLITZ: u8 = 5;
    /// Warp (CR 702.185a).
    pub const WARP: u8 = 6;
    /// Sneak (CR 702.190a).
    pub const SNEAK: u8 = 7;
    /// Spectacle (CR 702.137a).
    pub const SPECTACLE: u8 = 8;
    /// Surge (CR 702.117a).
    pub const SURGE: u8 = 9;
    /// Freerunning (CR 702.173a).
    pub const FREERUNNING: u8 = 10;
    /// WebSlinging (CR 702.188a).
    pub const WEB_SLINGING: u8 = 11;
    /// Overload (CR 702.96a).
    pub const OVERLOAD: u8 = 12;
    /// Cleave (CR 702.148a), and awaken's branch (CR 702.113a).
    pub const CLEAVE: u8 = 13;
    /// Escape (CR 702.138a).
    pub const ESCAPE: u8 = 14;
    /// Mayhem (CR 702.187a).
    pub const MAYHEM: u8 = 15;
    /// Foretell: the card was a foretold one, whatever was paid to cast it (CR 702.143c). No face has
    /// foretell and another alternative cost.
    pub const FORETELL: u8 = 16;
    /// It was cast from its owner's graveyard by its own permission, for its mana cost ([`super::Casting::yard_own`],
    /// CR 601.3): no alternative cost, so no face has this and one.
    pub const OWN_YARD: u8 = 17;
    /// Prowl (CR 702.76a).
    pub const PROWL: u8 = 18;
    /// Madness (CR 702.35a), the last value the field holds.
    pub const MADNESS: u8 = 31;

    /// Whether the cost `k` is paid only in its caster's own declare blockers step, whatever the spell's own timing (CR
    /// 702.190a).
    pub const fn in_blockers(k: u8) -> bool {
        k == SNEAK
    }

    /// The cost the rider `r` ([`super::rider`]) stands on, 0 for a rider of no alternative cost.
    pub const fn of_rider(r: u8) -> u8 {
        match r {
            super::rider::DASH => DASH,
            super::rider::BLITZ => BLITZ,
            super::rider::WARP => WARP,
            super::rider::SNEAK => SNEAK,
            _ => 0,
        }
    }
}

/// Bit layout of a spell's kick flags in `CostPlan.addl` and `Slot.cast_flags`
/// (bits 0 to 9; CR 702.33a-f).
pub mod kick {
    /// Mask of the ten kick bits (0..=9).
    pub const MASK: u16 = 0x03FF;
    /// On a face whose one optional cost has a number beside it (`Program::cast_extra`), the bit of the second
    /// cost, which such a face never has: that number was not 0 as the spell became cast (CR 601.2i). A copy
    /// of the spell wasn't cast and doesn't have it (CR 707.10).
    pub const NOTED: u16 = 1 << 1;
    /// Bit mask for kicker cost `i` (0 or 1).
    pub const fn bit(i: usize) -> u16 {
        if i < 2 { 1 << i } else { 0 }
    }
    /// Multikicker payment count in bits 2..=9.
    pub const fn multi_count(flags: u16) -> u8 {
        ((flags >> 2) & 0xFF) as u8
    }
    /// Sets the multikicker count in bits 2..=9 while keeping bits 0..=1.
    pub const fn with_multi(flags: u16, n: u8) -> u16 {
        (flags & 0x0003) | ((n as u16) << 2)
    }
    /// Total times kicked (CR 702.33d): sum of kicker 0, kicker 1, and multikicker count.
    pub const fn total(flags: u16) -> u16 {
        (flags & 1) + ((flags >> 1) & 1) + ((flags >> 2) & 0xFF)
    }
}

/// Most casting records one face has.
pub const MAX_PER_FACE: usize = 3;

/// One casting record of a face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Casting {
    /// [`flag`] bits; 0 for none.
    pub flags: u32,
    /// The cost of the permission, in [`Pips`] order (W, U, B, R, G, C,
    /// `{S}`, generic), unless [`flag::PRINTED`]; for [`flag::ALTERNATIVE`]
    /// the mana part of the alternative cost.
    pub pips: Pips,
    /// Card-type bits (in `chars::types` order) matched when [`flag::PER_TYPE`],
    /// [`flag::PER_POWER`], or [`flag::TAP_PAY`] is set.
    pub per_types: u16,
    /// Subtype id (1-based; 0 for none) matched when [`flag::PER_TYPE`] is set
    /// and [`Self::per_types`] is 0 (affinity for a subtype, CR 702.41a, 205.3).
    pub subtype: u16,
    /// A graveyard cast permission at the card's own mana cost, held while the
    /// condition beside the record does (`Program::cast_extra`; CR 601.3, 113.6).
    pub yard_own: bool,
    /// The same permission from exile (CR 601.3, 113.6): [`crate::side::EXILE_OWN`] says that some
    /// card has it.
    pub exile_own: bool,
    /// The alternative cost's non-mana parts, `kind` from `spell::leg`
    /// (`TAP_UNTAPPED`), `n` the count, `filter` the set (CR 601.2b, 118.9);
    /// kind 0 when the record is no alternative cost. A [`flag::KICK`] record
    /// holds its non-mana part here too (`SACRIFICE`, CR 702.33a, 118.3): paid
    /// at stage `COSTS` only when that kick was chosen, and never read as an
    /// alternative cost, which needs [`flag::ALTERNATIVE`].
    pub alt: Leg,
    /// Not cast during the caster's own turns before their `min_turns`-th (CR
    /// 601.3, 117.1a, 109.5), reading the seat's turns-begun count; 0 when there is no turn bound.
    pub min_turns: u8,
    /// With [`flag::COMBAT_WINDOW`], the window's code ([`combat_window`]); 0 otherwise.
    pub window: u8,
    /// Target index mask of unpaid-alternative-only targets on this face's
    /// spell (bit `i` for target `i`, CR 118.9, 601.2c, 702.96a, 702.148a):
    /// chosen only when this alternative cost is not paid; 0 when none.
    pub unpaid_targets: u8,
    /// Target index mask of paid-alternative-only targets on this face's spell
    /// (bit `i` for target `i`, CR 118.9, 601.2c, 702.148a): chosen only when
    /// this alternative cost is paid; 0 when none.
    pub paid_targets: u8,
    /// With [`flag::PER_TARGET`], the number of chosen targets excluded before
    /// the per-target additional cost applies (`1` for "for each target beyond
    /// the first", `0` for "for each target"; CR 601.2c, 601.2f). Of a [`flag::ALTERNATIVE`] record,
    /// which has no such cost, the keyword of the cost ([`alt`]), 0 for none ([`Self::alt_cost`]).
    pub beyond: u8,
    /// How many `{X}` the cost in [`Self::pips`] has besides (CR 107.3a).
    pub x: u8,
    /// Its hybrid and Phyrexian symbols (CR 107.4e, 107.4f).
    pub symbols: Symbols,
}

/// The hybrid and Phyrexian symbols of a casting record's cost, in the order they are written.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Symbols {
    n: u8,
    all: [FlexPip; Self::MAX],
}

impl Symbols {
    /// The most that one record holds.
    pub const MAX: usize = 4;
    /// None.
    pub const NONE: Self = Self {
        n: 0,
        all: [FlexPip::hybrid(0, 0); Self::MAX],
    };

    /// `symbols`; `None` when they are more than [`Self::MAX`].
    #[must_use]
    pub fn of(symbols: &[FlexPip]) -> Option<Self> {
        let mut out = Self::NONE;
        out.all.get_mut(..symbols.len())?.copy_from_slice(symbols);
        out.n = symbols.len() as u8;
        Some(out)
    }

    /// The symbols.
    #[must_use]
    pub fn all(&self) -> &[FlexPip] {
        self.all.get(..usize::from(self.n)).unwrap_or(&[])
    }
}

impl Default for Casting {
    fn default() -> Self {
        Self::NONE
    }
}

/// The most cards that an escape a card was given may exile: the cast keeps the number in three bits beside
/// two other ways.
pub const GIVEN_ESCAPE_MOST: u16 = 5;

impl Casting {
    /// A record that changes nothing.
    pub const NONE: Casting = Casting {
        flags: 0,
        pips: [0; 8],
        per_types: 0,
        subtype: 0,
        yard_own: false,
        exile_own: false,
        alt: Leg {
            kind: 0,
            n: 0,
            filter: crate::filter::Filter::ANY,
        },
        min_turns: 0,
        window: 0,
        unpaid_targets: 0,
        paid_targets: 0,
        beyond: 0,
        x: 0,
        symbols: Symbols::NONE,
    };

    /// Whether the record says nothing itself: "cast this only if", whose condition stands
    /// beside it (`Program::cast_extra`; CR 601.3).
    #[must_use]
    pub fn only_if(&self) -> bool {
        *self == Self::NONE
    }

    /// The [`Self::subtype`] of a [`flag::FLASHBACK`] record that is another
    /// keyword with the same way to cast: beam me up (CR 702.196a). A flashback
    /// record names no subtype, so its own is 0.
    pub const BEAM_ME_UP: u16 = 1;
    /// The `subtype` of a [`flag::FLASHBACK`] record that is harmonize (CR 702.180a).
    pub const HARMONIZE: u16 = 2;
    /// The `subtype` of a record with no flag that is miracle a card is given, for [`Self::pips`] (CR 702.94a).
    pub const MIRACLE: u16 = 3;
    /// The `subtype` of a record with no flag that is More Than Meets the Eye (CR 702.162a).
    pub const CONVERTED: u16 = 4;
    /// The `subtype` of a record with no flag that offers nothing: the condition beside it (`Program::cast_extra`)
    /// is asked as the spell becomes cast and kept as [`kick::NOTED`] (CR 601.2i).
    pub const NOTE: u16 = 5;
    /// The `subtype` of a [`flag::YARD_COST`] record that is mayhem (CR 702.187b).
    pub const MAYHEM: u16 = 1;
    /// The `subtype` of a [`flag::YARD_COST`] record that is disturb (CR 702.146a).
    pub const DISTURB: u16 = 2;
    /// The `subtype` of a [`flag::YARD_COST`] record that is no way to cast the card, but the second part, that is no
    /// mana, of the cost of the record before it (CR 118.8, 601.2h).
    pub const BESIDE: u16 = 3;
    /// The `subtype` of a [`Self::yard_own`] record that is for the card's mutate cost alone (CR 702.140a).
    pub const MUTATE: u16 = 1;
    /// The `subtype` of a [`Self::yard_own`] record that is for the card's blitz or warp cost alone (CR 702.152a, 702.185a).
    pub const ALT_ONLY: u16 = 2;

    /// Which alternative cost ([`alt`]) this record is, 0 for a record of none. An alternative
    /// cost's `beyond` names its keyword; one a rider stands on is named by that
    /// ([`alt::of_rider`]).
    pub const fn alt_cost(&self) -> u8 {
        if self.escape() {
            alt::ESCAPE
        } else if self.mayhem() {
            alt::MAYHEM
        } else if !self.alternative() {
            0
        } else if self.beyond != 0 {
            self.beyond
        } else {
            alt::PLAIN
        }
    }

    /// Whether this record is of the keyword flashback itself (CR 702.34a), for a
    /// filter that asks for the keyword and not for the way to cast.
    pub const fn flashback_keyword(&self) -> bool {
        self.flashback() && self.subtype != Self::BEAM_ME_UP && !self.harmonize()
    }

    /// Whether this is a harmonize permission: flashback's way to cast, cheaper by the power of one
    /// creature tapped for it (CR 702.180a).
    #[inline]
    pub const fn harmonize(&self) -> bool {
        self.flashback() && self.subtype == Self::HARMONIZE
    }

    /// Whether this is miracle a card is given: no way to cast it from where it is, but the cost its trigger
    /// offers (CR 702.94a).
    #[inline]
    pub const fn miracle(&self) -> bool {
        self.flags == 0 && self.subtype == Self::MIRACLE
    }

    /// Whether this record is a jump-start permission (CR 702.133a).
    pub const fn jump_start(&self) -> bool {
        self.flags & flag::JUMP_START != 0
    }

    /// Whether this record is an escape permission (CR 702.138a).
    pub const fn escape(&self) -> bool {
        self.flags & flag::ESCAPE != 0
    }

    /// Whether this record is escape's or a graveyard cast for a cost of its
    /// own: both pay mana and one other leg (CR 702.138a, 601.3).
    pub const fn legged(&self) -> bool {
        self.escape() || self.yard_cost()
    }

    /// Whether this is a disturb permission: the card is cast from its owner's graveyard as its
    /// back face, for [`Self::pips`] (CR 702.146a).
    #[inline]
    pub const fn disturb(&self) -> bool {
        self.yard_cost() && self.subtype == Self::DISTURB
    }

    /// Whether this is More Than Meets the Eye: the card may be cast converted (back face up)
    /// for [`Self::pips`] rather than its mana cost (CR 702.162a).
    #[inline]
    pub const fn more_than_meets_the_eye(&self) -> bool {
        self.flags == 0 && self.subtype == Self::CONVERTED
    }

    /// Whether this record is a graveyard cast for a cost of mana and one
    /// other part (CR 601.3, 118.9).
    pub const fn yard_cost(&self) -> bool {
        self.flags & flag::YARD_COST != 0
    }

    /// Whether this is the second part, that is no mana, of what the graveyard cast of its face costs
    /// ([`Self::BESIDE`]).
    #[inline]
    pub const fn beside(&self) -> bool {
        self.yard_cost() && self.subtype == Self::BESIDE
    }

    /// Whether this is a mayhem permission, which holds only for a card its owner discarded
    /// this turn (CR 702.187b).
    #[inline]
    pub const fn mayhem(&self) -> bool {
        self.yard_cost() && self.subtype == Self::MAYHEM
    }

    /// Whether this record is a flashback permission (CR 702.34a).
    pub const fn flashback(&self) -> bool {
        self.flags & flag::FLASHBACK != 0
    }

    /// Whether this record is a retrace permission (CR 702.81a).
    pub const fn retrace(&self) -> bool {
        self.flags & flag::RETRACE != 0
    }

    /// Whether this record is a permission to cast the card from its owner's
    /// graveyard at its own cost (CR 601.3, 113.6).
    pub const fn yard(&self) -> bool {
        self.yard_own && self.subtype == 0
    }

    /// Whether this is a permission to cast the card from its owner's graveyard for its mutate cost
    /// alone (CR 601.3, 702.140a).
    pub const fn yard_mutate(&self) -> bool {
        self.yard_own && self.subtype == Self::MUTATE
    }

    /// Whether this is a permission to cast the card from its owner's graveyard for its blitz or
    /// warp alternative cost alone (CR 601.3, 702.152a, 702.185a).
    pub const fn yard_alt(&self) -> bool {
        self.yard_own && self.subtype == Self::ALT_ONLY
    }

    /// Whether this is a way to cast the card from its owner's graveyard, whatever its cost.
    pub const fn cast_from_yard(&self) -> bool {
        self.flashback() || self.yard_own || self.retrace() || self.jump_start() || self.legged()
    }

    /// The kind of the cost part that the spell shows or chooses an object by, whose power its effect reads as it
    /// resolves (CR 608.2h, 701.4a): of a [`RECORD_PAID`](crate::part::RECORD_PAID) record that says so.
    pub fn power_of_shown(&self) -> Option<u8> {
        let [part, code] = self.alt.n.to_be_bytes();
        let shown = crate::part::of(part).picks_to_show();
        let reads = self.flags == 0 && self.alt.kind == crate::part::RECORD_PAID;
        (shown && reads && code == crate::filter::prop::POWER).then_some(part)
    }

    /// Whether this record is a reduction of the spell's own cost.
    pub const fn reduces(&self) -> bool {
        self.flags & flag::REDUCE != 0 && !self.choice()
    }

    /// Whether this is the way of a cost choice that pays an optional cost and makes the spell cost less for it
    /// ("costs {2} less if it's bargained", CR 118.8b, 601.2f): the bit of an optional cost says that it was paid.
    pub const fn cheaper(&self) -> bool {
        self.flags & flag::REDUCE != 0 && self.choice()
    }

    /// Whether this is an optional cost that is paid any number of times and makes the spell cost less each time.
    pub const fn often(&self) -> bool {
        self.cheaper() && self.flags & flag::MULTI != 0
    }

    /// The [`Self::often`] cost paid `n` times, as the way of a cost choice that takes so many objects.
    #[must_use]
    pub fn times(&self, n: u8) -> Self {
        let mut one = *self;
        one.flags &= !flag::MULTI;
        one.pips = one.pips.map(|p| p.saturating_mul(n));
        one.alt = if n == 0 {
            Self::NONE.alt
        } else {
            Leg {
                n: n.into(),
                ..self.alt
            }
        };
        one
    }

    /// What the optional cost takes off the total of a spell whose word of optional costs is `bits`.
    pub fn taken_off(&self, bits: u16) -> Pips {
        if self.often() {
            return self.times(kick::multi_count(bits)).pips;
        }
        if bits & kick::bit(0) != 0 {
            self.cut()
        } else {
            [0; 8]
        }
    }

    /// The mana that the way `self` of a cost choice adds to the total (CR 118.8).
    pub const fn more(&self) -> Pips {
        if self.cheaper() { [0; 8] } else { self.pips }
    }

    /// The mana that the way `self` of a cost choice takes off the total ([`Self::cheaper`]).
    pub const fn cut(&self) -> Pips {
        if self.cheaper() { self.pips } else { [0; 8] }
    }

    /// Whether this record reduces cost per matching permanent its caster controls (CR 702.41a).
    pub const fn per_type(&self) -> bool {
        self.flags & flag::PER_TYPE != 0
    }

    /// Whether a [`flag::PER_TYPE`] record counts every controller's permanents.
    pub const fn any_controller(&self) -> bool {
        self.flags & flag::ANY_CONTROLLER != 0
    }

    /// Whether a [`flag::PER_TYPE`] record counts cards in the caster's graveyard.
    pub const fn from_yard(&self) -> bool {
        self.flags & flag::FROM_YARD != 0
    }

    /// Whether this record reduces cost per point of total power of matching
    /// permanents its caster controls (CR 601.2f, 118.7a).
    pub const fn per_power(&self) -> bool {
        self.flags & flag::PER_POWER != 0
    }

    /// Whether this record is a battlefield-counted reduction ([`flag::PER_TYPE`]
    /// or [`flag::PER_POWER`]).
    pub const fn counted(&self) -> bool {
        self.flags & (flag::PER_TYPE | flag::PER_POWER) != 0
    }

    /// Whether a [`flag::REDUCE`] record counts a this-turn tally ([`flag::TALLY`]).
    pub const fn tally(&self) -> bool {
        self.flags & flag::TALLY != 0
    }

    /// Whether a [`flag::REDUCE`] record counts a value of its caster
    /// ([`flag::VALUE`]): the party size or a devotion.
    pub const fn by_value(&self) -> bool {
        self.flags & flag::VALUE != 0
    }

    /// Whether a [`flag::VALUE`] record counts the caster's party (CR 700.8).
    pub const fn party(&self) -> bool {
        self.by_value() && self.subtype == 0
    }

    /// The colours (WUBRG bits 0 to 4) a [`flag::VALUE`] record counts its
    /// caster's devotion to (CR 700.5); 0 for any other record.
    pub const fn devotion(&self) -> u8 {
        if self.by_value() {
            (self.subtype & 0x1F) as u8
        } else {
            0
        }
    }

    /// Whether a counted reduction ([`flag::PER_TYPE`]) counts the battlefield objects that pass
    /// `alt.filter`, with the caster as "you", instead of a type mask or a subtype (CR 601.2f, 118.7a):
    /// both are 0 and the filter is set. The filter decides the controller.
    pub fn filtered(&self) -> bool {
        self.per_type()
            && !self.from_yard()
            && self.per_types == 0
            && self.subtype == 0
            && !self.alt.filter.is_any()
    }

    /// Whether this record is a single optional kicker cost (CR 702.33a, 702.33b).
    pub const fn kicker(&self) -> bool {
        self.flags & flag::KICK != 0
    }

    /// Whether this record is a multikicker cost (CR 702.33c).
    pub const fn multikicker(&self) -> bool {
        self.flags & flag::MULTI != 0 && !self.choice()
    }

    /// Whether this record is either a kicker or multikicker cost (CR 702.33).
    pub const fn is_kick(&self) -> bool {
        self.flags & (flag::KICK | flag::MULTI) != 0 && !self.choice()
    }

    /// Whether the number beside this record is noted as the spell becomes cast (CR 601.2i): an optional cost's, or
    /// that of a record which says nothing else ([`Self::NOTE`]).
    pub const fn noted(&self) -> bool {
        self.is_kick() || (self.flags == 0 && self.subtype == Self::NOTE)
    }

    /// Whether this record is an entwine optional additional cost (CR 702.42a).
    pub const fn entwine(&self) -> bool {
        self.flags & flag::ENTWINE != 0
    }

    /// Whether this record lets the caster tap matching permanents instead of
    /// paying pips in [`Self::pips`] (CR 702.51a convoke, 702.126a improvise).
    pub const fn tap_pay(&self) -> bool {
        self.flags & flag::TAP_PAY != 0
    }

    /// Whether this record lets the caster exile cards from their graveyard to
    /// pay generic mana ([`flag::DELVE`], CR 702.66a).
    pub const fn delve(&self) -> bool {
        self.flags & flag::DELVE != 0
    }

    /// Whether this record lets its caster cast the face as though it had
    /// flash for the surcharge [`Self::pips`] ([`flag::FLASH_FOR`]).
    pub const fn flash_for(&self) -> bool {
        self.flags & flag::FLASH_FOR != 0
    }

    /// Whether this record is an alternative cost the caster may pay instead
    /// of the printed one (CR 601.2b, 118.9): [`Self::pips`] is its mana part
    /// and [`Self::alt`] its remaining parts.
    pub const fn alternative(&self) -> bool {
        self.flags & flag::ALTERNATIVE != 0
    }

    /// The keyword ([`alt`]) of a [`Self::given`] cost: a spell cast for it was cast for that keyword's cost, with its
    /// riders (CR 702.185a). 0 for a given cost that no keyword names.
    pub const fn given_keyword(&self) -> u8 {
        if self.given() && !self.flashback() {
            self.beyond
        } else {
            0
        }
    }

    /// Whether this record is a cost the face gives to other spells ([`flag::GIVEN`], CR 118.9).
    pub const fn given(&self) -> bool {
        self.flags & flag::GIVEN != 0
    }

    /// Whether this [`Self::given`] cost is paid beside the spell's own, not rather than its mana cost: with
    /// [`flag::PRINTED`] (CR 118.8, 118.9).
    pub const fn added(&self) -> bool {
        self.given() && self.flags & flag::PRINTED != 0
    }

    /// Whether the life of this record's leg, or with no leg its generic mana, is the mana value of the spell cast,
    /// and the record holds 0 for it ([`flag::MANA_VALUE`], CR 119.4, 202.3).
    pub const fn of_mana_value(&self) -> bool {
        self.flags & flag::MANA_VALUE != 0
    }

    /// Whether this record is one way of a required additional cost that is
    /// paid one way of several ([`flag::CHOICE`], CR 601.2b, 118.8).
    pub const fn choice(&self) -> bool {
        self.flags & flag::CHOICE != 0
    }

    /// Whether this reduction holds only while target 0 passes
    /// `alt.filter` ([`flag::TARGETS_MATCH`]).
    pub const fn targets_match(&self) -> bool {
        self.flags & flag::TARGETS_MATCH != 0
    }

    /// Whether this record adds [`Self::pips`] for each chosen target past
    /// [`Self::beyond`] ([`flag::PER_TARGET`], CR 601.2c, 601.2f, 118.9d).
    pub const fn per_target(&self) -> bool {
        self.flags & flag::PER_TARGET != 0
    }

    /// Whether this record is a splice-onto-quality ability ([`flag::SPLICE`],
    /// CR 702.47a, 612.10): never a way to cast its own card.
    pub const fn splice(&self) -> bool {
        self.flags & flag::SPLICE != 0
    }

    /// Whether this record holds the cast to the declare attackers step in
    /// which the caster was attacked ([`flag::WHEN_ATTACKED`]).
    pub const fn when_attacked(&self) -> bool {
        self.flags & flag::WHEN_ATTACKED != 0
    }

    /// The combat timing window this record requires ([`combat_window`];
    /// CR 506.8), 0 when none.
    pub const fn combat_window(&self) -> u8 {
        if self.flags & flag::COMBAT_WINDOW != 0 {
            self.window
        } else {
            combat_window::NONE
        }
    }

    /// The first turn the caster may cast from (CR 601.3, 117.1a); 0 when the
    /// record has no turn bound.
    pub const fn after_turn(&self) -> u8 {
        self.min_turns
    }

    /// The cost this record names for a card whose mana cost is `printed`
    /// (CR 118.9: it replaces the mana cost).
    pub const fn cost(&self, printed: Pips) -> Pips {
        if self.flags & flag::PRINTED != 0 {
            printed
        } else {
            self.pips
        }
    }

    /// `spell` at the cost of this record: its mana and its `{X}` (CR 107.3a, 107.3b, 118.9).
    #[must_use]
    pub fn price<'a>(&self, spell: Spell<'a>) -> Spell<'a> {
        let x = if self.flags & flag::PRINTED != 0 {
            spell.x
        } else {
            self.x
        };
        Spell {
            cost: self.cost(spell.cost),
            x,
            ..spell
        }
    }

    /// Target indices inactive for this alternative cost when `alt_paid` is
    /// true (unpaid-only targets) or false (paid-only targets) (CR 118.9,
    /// 601.2c, 702.96a, 702.148a).
    pub const fn inactive_targets(&self, alt_paid: bool) -> u8 {
        if alt_paid {
            self.unpaid_targets
        } else {
            self.paid_targets
        }
    }

    /// Whether this record has any alternative-cost-gated targets.
    pub const fn has_alt_targets(&self) -> bool {
        (self.unpaid_targets | self.paid_targets) != 0
    }
}
