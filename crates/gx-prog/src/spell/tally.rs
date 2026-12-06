//! `gx-prog::spell::tally`: the this-turn tallies a trigger condition can name
//! (CR 603.2).
//!
//! The ids are those of the seat's `history` row, which `gx_state::event::tally`
//! owns and `GET_TALLY` reads. They are restated here because `gx-compile` has
//! no `gx-state` edge; renumbering the row in `gx-state` must renumber these
//! too (the scenarios under `scenarios/603/` fail otherwise).

/// Life gained this turn (CR 119.9): its points, so "the first time" compares
/// the tally with the gain's own amount.
pub const LIFE_GAINED: u16 = 0;
/// Cards drawn this turn (CR 121.2), one tally per card.
pub const DRAWS: u16 = 2;
/// Damage dealt to the seat as a player this turn, the amount summed
/// (CR 120.3a); every source, combat or not.
pub const DAMAGE_TAKEN: u16 = 6;
/// Life lost this turn (CR 119.3), the points summed.
pub const LIFE_LOST: u16 = 1;
/// Creatures the seat owned that died this turn (CR 700.4), a token included
/// (CR 111.7).
pub const CREATURES_DIED: u16 = 5;
/// Nonland permanents that entered the battlefield under the seat's control
/// this turn, one each (CR 110.1, 205.2a).
pub const NONLAND_ENTERED: u16 = 7;
/// Permanents the seat controlled that left the battlefield this turn, one
/// each (CR 400.7), whatever zone they went to: the first open id of the row
/// (`gx_state::event::tally::FIRST`), which gx-core's `act` writes beside the
/// move.
pub const LEFT_BATTLEFIELD: u16 = 8;
/// Creatures the seat controlled that left the battlefield this turn, one
/// each (CR 400.7): the row's second open id, written beside
/// [`LEFT_BATTLEFIELD`].
pub const CREATURE_LEFT_BATTLEFIELD: u16 = 9;
/// A flag on an id `GET_TALLY` and a [`super::cond::TURN_HISTORY`] row read:
/// the tally summed over every seat of the game, a seat that left included,
/// in place of the named seat's ("a creature died this turn", CR 700.4).
pub const EVERY_SEAT: u16 = 0x100;
/// A flag on a [`super::cond::TURN_HISTORY`] row's id: the row holds when
/// some opponent of the controller still in the game has a tally that
/// compares as the row says ("if an opponent lost life this turn", CR 102.2,
/// 800.4a).
pub const ANY_OPPONENT: u16 = 0x400;
/// A flag on a [`super::cond::TALLY_NTH`] row's id: the count holds only
/// while the controller is the active player ("the first time during each of
/// your turns", CR 102.1, 603.2).
pub const YOUR_TURN: u16 = 0x200;

/// Set in the `n` of a [`super::leg::REQUIRES_CONTROL`] leg that compares a
/// this-turn tally with a constant instead of counting permanents (CR 602.5b,
/// 500.4): `n & 0xFF` is the constant; the leg's filter slot carries the tally
/// id and comparison ([`history_filter`]).
pub const ACT_HISTORY: u16 = 0x0200;

/// The filter slot of an [`ACT_HISTORY`] leg: tally `id` (with
/// [`EVERY_SEAT`] for every seat's sum) in the low twelve bits of the first
/// clause's `want`, and the `crate::filter::cmp` code above them. Nothing
/// tests that filter.
pub const fn history_filter(id: u16, cmp: u8) -> crate::filter::Filter {
    let none = crate::filter::Clause {
        mask: 0,
        want: 0,
        patch: crate::filter::patch::NONE,
    };
    crate::filter::Filter {
        clauses: [
            crate::filter::Clause {
                want: id as u128 | (cmp as u128) << 12,
                ..none
            },
            none,
            none,
            none,
        ],
        n: 1,
        ..crate::filter::Filter::ANY
    }
}

/// The tally id and comparison code a [`history_filter`] carries.
pub const fn history_of(f: &crate::filter::Filter) -> Option<(u16, u8)> {
    let c = &f.clauses[0];
    if f.n == 1 && c.mask == 0 && c.want <= u16::MAX as u128 {
        Some(((c.want & 0xFFF) as u16, (c.want >> 12) as u8))
    } else {
        None
    }
}
