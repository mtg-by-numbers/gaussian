//! `gx-prog::costmod`: a face's changes to what spells and activated abilities cost (CR 601.2f,
//! 602.2b, 118.7), as casting and activating read them (`gx_view::ce::part::Program::cost_mods`).
//!
//! One [`CostMod`] is a static ability: which seats' spells it changes
//! ([`flag::YOU`], [`flag::OPPONENTS`], both for every player), whether it
//! adds to or takes from the cost ([`flag::INCREASE`]), the pips it moves
//! and the filter a spell must pass. A face has at most
//! [`MAX_PER_FACE`] of them.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Filter;
use crate::spell::Pips;

/// Bits of [`CostMod::flags`].
pub mod flag {
    /// It changes the spells its controller casts.
    pub const YOU: u16 = 1;
    /// It changes the spells every other seat casts (CR 102.3).
    pub const OPPONENTS: u16 = 2;
    /// It adds to the cost instead of taking from it (CR 118.7).
    pub const INCREASE: u16 = 4;
    /// A reduction that lowers coloured mana only: never generic, and what
    /// is past the coloured mana of the cost is dropped (CR 601.2f, 118.7).
    pub const COLOURED_ONLY: u16 = 8;
    /// The pips are multiplied by the times the caster cast a commander from
    /// the command zone this game (CR 903.8, 601.2f).
    pub const PER_CMDR_CAST: u16 = 16;
    /// Its source works from the command zone as well as the battlefield
    /// (CR 113.6b, 903.6): the owner of a card there is who it counts for.
    pub const COMMAND: u16 = 32;
    /// It changes no spell that is its own source ("other" spells): the card
    /// that works it from the command zone is not changed by itself.
    pub const OTHER: u16 = 64;
    /// The filter tests the spell's targets, not the spell: the pips apply once
    /// for each distinct object target that passes it (CR 115.1, 601.2c, 601.2f),
    /// or once in all with [`ONCE_PER_SPELL`].
    /// Read where the cost is set, after targets are chosen; a cost listed before
    /// that (no targets yet) is not changed by it.
    pub const TARGETING: u16 = 128;
    /// The pips are multiplied by the battlefield objects that pass
    /// [`super::CostMod::counted`], the modifier's controller as "you"
    /// (CR 601.2f, 118.7a).
    pub const PER_FILTER: u16 = 256;
    /// With [`TARGETING`]: one effect about the spell, so the pips apply once
    /// however many of its targets pass the filter (CR 601.2f). Without it each
    /// object that passes has an ability of its own (CR 113.10).
    pub const ONCE_PER_SPELL: u16 = 512;
    /// [`super::CostMod::per_counter`] is a kind of counter the caster has, not one on
    /// the source (CR 122.1, 601.2f).
    pub const PER_SEAT_COUNTER: u16 = 1024;
    /// The pips are multiplied by the tally [`super::CostMod::tally`] of this turn
    /// (`gx_prog::spell::tally`) of the modifier's controller, of every seat with `EVERY_SEAT`, or
    /// summed over the other seats with `ANY_OPPONENT` (CR 601.2f, 500.4). Never with
    /// [`super::CostMod::nth`].
    pub const PER_TALLY: u16 = 2048;
    /// The pips are multiplied by the number of the modifier's source: the power of a permanent
    /// (CR 208.1), or what the effect that gives a player the modifier kept as it was made
    /// (`gx_prog::player_rule::kept::NUMBER`, CR 608.2h). Less than 0 is 0 (CR 107.1b).
    pub const PER_NUMBER: u16 = 4096;
    /// It changes the next spell it covers alone, so that spell's cast ends the effect that gives a player
    /// the modifier (CR 601.2i, 611.2a). Never on a permanent's own modifier.
    pub const NEXT_SPELL: u16 = 8192;
    /// It changes what activated abilities cost, and no spell (CR 602.2b): those of the sort
    /// [`super::CostMod::which`] that the seats of [`YOU`] and [`OPPONENTS`] activate, and the filter
    /// tests their source, or with [`TARGETING`] their target. Only generic mana.
    pub const ABILITIES: u16 = 16384;
}

/// Bits of [`CostMod::grant`]: a casting payment ability granted to matching
/// spells (CR 702.51a, 702.66a, 613.1f).
pub mod grant {
    /// Granted convoke (CR 702.51a): tap creatures for WUBRG or generic.
    pub const CONVOKE: u8 = 1;
    /// Granted improvise (CR 702.126a): tap artifacts for generic.
    pub const IMPROVISE: u8 = 2;
    /// Granted delve (CR 702.66a): exile graveyard cards for generic.
    pub const DELVE: u8 = 4;
}

/// Most cost modifiers one face has.
pub const MAX_PER_FACE: usize = 2;

/// One cost modifier of a face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CostMod {
    /// [`flag`] bits; 0 changes nothing.
    pub flags: u16,
    /// Counter kind id (`gx_view::sba_cand::counter`, e.g. `1` for +1/+1) on
    /// the source permanent multiplying [`Self::pips`], or 0 when the amount
    /// is constant (CR 601.2f, 122.1).
    pub per_counter: u8,
    /// A mask of card types (`1 << type bit`, the signature order): the pips
    /// are multiplied by the number of permanents of those types the caster
    /// controls when the cost is set (CR 601.2f, 702.41a), or 0 when not.
    pub per_type: u16,
    /// [`grant`] bits: a tap-pay ability granted to matching spells (0 for a
    /// pip modifier; CR 702.51a, 613.1f).
    pub grant: u8,
    /// The pips it adds or takes, in [`Pips`] order (W, U, B, R, G, C, `{S}`, generic).
    pub pips: Pips,
    /// What a spell must be for the change to apply, tested on the spell's
    /// characteristics with its caster as the controller (CR 601.2f).
    pub filter: Filter,
    /// With [`flag::PER_FILTER`], the battlefield objects that scale the pips
    /// (a counted "for each creature you control"); [`Filter::ANY`] otherwise.
    pub counted: Filter,
    /// Not 0: it changes only the `nth` spell the caster casts in a turn of those the tally
    /// [`Self::tally`] counts (CR 601.2f, 601.2i).
    pub nth: u8,
    /// With [`Self::nth`], the tally of the casts (`gx_prog::spell::tally`): a fixed one or a
    /// watch of edge `CAST`. With [`flag::PER_TALLY`], the tally that is counted.
    pub tally: u16,
    /// The condition it holds under (CR 611.3a), as the rules about players name theirs
    /// ([`crate::player_rule::gate`]): 0 for none.
    pub when: u8,
    /// With [`flag::ABILITIES`], which abilities: the word of `gx_prog::spell::ability_sort`.
    pub which: u8,
    /// A reduction that cannot reduce the whole mana cost below this many mana while the cost
    /// is not zero (CR 601.2f): 0 for none.
    pub floor: u8,
}

impl CostMod {
    /// A modifier that changes nothing.
    pub const NONE: CostMod = CostMod {
        flags: 0,
        per_counter: 0,
        per_type: 0,
        grant: 0,
        pips: [0; 8],
        filter: Filter::ANY,
        counted: Filter::ANY,
        nth: 0,
        tally: 0,
        when: 0,
        which: 0,
        floor: 0,
    };
}
