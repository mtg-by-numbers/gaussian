//! `gx-prog::repl::body`: what happens in place of replaced damage or of a draw, or follows a
//! prevention of all of the damage, where no single argument of a routine says it (CR 614.1a, 614.6, 615.5).
//!
//! A [`PREVENT`](super::routine::PREVENT) routine whose argument is [`BODY`]` | k` names row `k`
//! of the program's bodies (`gx_view::ce::part::Program::repl_body`). The compiler numbers the
//! rows of each card, and those that make a token apart ([`BODY_TOKENS`]); the program build
//! gives equal rows of all cards one number. No step asks a player anything.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::routine::{EXILE_RIDER, PREVENT, SHIELD_GAIN, arg, code, form};

/// The first argument of a [`PREVENT`] that names a body row; row `k` is `BODY | k`.
pub const BODY: u16 = 0xE00;
/// In a compiled card, the first argument that names a body row with a [`act::TOKENS`] step:
/// it takes a rider index of the face's tokens.
pub const BODY_TOKENS: u16 = 0xE80;
/// How many body rows a program has at most: what the argument names.
pub const ROWS: usize = 0x100;

/// In the argument of an [`EXILE_RIDER`], beside the row: the move to exile is followed by body row `k`,
/// not by a token (`MOVED | k`).
pub const MOVED: u16 = 0x400;

/// The body row routine id `id` names, if it names one.
#[must_use]
pub const fn row(id: u16) -> Option<u8> {
    if form(id) == PREVENT && arg(id) & !0xFF == BODY || is_moved(id) {
        Some((arg(id) & 0xFF) as u8)
    } else {
        None
    }
}

/// The routine id of body row `k`.
#[must_use]
pub const fn routine(k: u8) -> u16 {
    code(PREVENT, BODY | k as u16)
}

/// The routine id of a body row that follows a move to exile.
#[must_use]
pub const fn moved(k: u8) -> u16 {
    code(EXILE_RIDER, MOVED | k as u16)
}

/// Whether `id` names a body row that follows a move to exile.
#[must_use]
pub const fn is_moved(id: u16) -> bool {
    form(id) == EXILE_RIDER && arg(id) & !0xFF == MOVED
}

/// The routine id of a shield whose use is followed by body row `k`, a text, in place of a gain of life.
#[must_use]
pub const fn shield(k: u8) -> u16 {
    code(SHIELD_GAIN, BODY | k as u16)
}

/// The body row that follows a use of the shield with routine `id` ([`shield`]), if one does.
#[must_use]
pub const fn shield_row(id: u16) -> Option<u8> {
    if form(id) == SHIELD_GAIN && arg(id) & !0xFF == BODY {
        Some((arg(id) & 0xFF) as u8)
    } else {
        None
    }
}

/// `id`, which names a body row, with row `k` in its place.
#[must_use]
pub const fn renumbered(id: u16, k: u8) -> u16 {
    if is_moved(id) {
        moved(k)
    } else if shield_row(id).is_some() {
        shield(k)
    } else {
        routine(k)
    }
}

/// The most steps a [`Body`] has.
pub const STEPS: usize = 2;

/// One body: its steps, in printed order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Body {
    /// The damage is prevented (CR 615.1), so that damage that can't be prevented is dealt and
    /// a step that counts the damage prevented counts none (CR 615.12). Without it the damage is
    /// replaced and never happens (CR 614.6).
    pub prevents: bool,
    /// The damage it applies to ([`when`]), read as each source would deal it.
    pub when: u8,
    /// The amount [`when`](Self::when) compares with.
    pub than: u8,
    /// What is done; [`Step::NONE`] for no step.
    pub steps: [Step; STEPS],
}

impl Body {
    /// A body of no steps.
    #[must_use]
    pub const fn of(prevents: bool) -> Self {
        Self {
            prevents,
            when: when::ALWAYS,
            than: 0,
            steps: [Step::NONE; STEPS],
        }
    }
}

/// One step of a [`Body`], done `times` times the damage plus `fixed`; behind a move ([`MOVED`]) the power of
/// what moves stands for the damage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Step {
    /// What it does ([`act`]).
    pub act: u8,
    /// Whom or what it does it to ([`on`]).
    pub on: u8,
    /// How many for each 1 damage.
    pub times: u8,
    /// How many whatever the damage.
    pub fixed: u8,
    /// It counts the damage prevented ("for each 1 damage prevented this way"), not the damage
    /// there was ("that many"; CR 615.12).
    pub prevented: bool,
    /// The counter kind, the token's card id, or a [`number`].
    pub what: u16,
}

impl Step {
    /// No step.
    pub const NONE: Self = Self {
        act: act::NONE,
        on: on::YOU,
        times: 0,
        fixed: 0,
        prevented: false,
        what: 0,
    };

    /// How many of it `n` damage makes.
    #[must_use]
    pub const fn count(&self, n: u32) -> u32 {
        n.saturating_mul(self.times as u32)
            .saturating_add(self.fixed as u32)
    }
}

/// Which damage a [`Body`] applies to, a fact of the damage itself; a fact of the board is a
/// condition of the replacement's row.
pub mod when {
    /// Any damage.
    pub const ALWAYS: u8 = 0;
    /// `than` damage or more.
    pub const AT_LEAST: u8 = 1;
    /// `than` damage or less.
    pub const AT_MOST: u8 = 2;
    /// Damage to an object by another one that shares a colour with it (CR 105.2).
    pub const SHARES_COLOUR: u8 = 3;
    /// Less damage than the [`number`](super::number) its first step, an [`act::SET`](super::act::SET), makes of it.
    pub const BELOW_SET: u8 = 4;
}

/// What a [`Step`] does.
pub mod act {
    /// Nothing.
    pub const NONE: u8 = 0;
    /// Puts counters of kind `what` on an object (CR 122.1).
    pub const PUT: u8 = 1;
    /// Removes counters of kind `what` from an object (CR 122.1).
    pub const REMOVE: u8 = 2;
    /// A player mills cards (CR 701.17a).
    pub const MILL: u8 = 3;
    /// Exiles cards from the top of a player's library.
    pub const EXILE_TOP: u8 = 4;
    /// The controller creates tokens of card id `what` (CR 111.2).
    pub const TOKENS: u8 = 5;
    /// The controller draws cards (CR 121.1).
    pub const DRAW: u8 = 6;
    /// The controller gains life (CR 119.3).
    pub const GAIN: u8 = 7;
    /// The damage stays and [`number`](super::number) `what` is added to it (CR 614.1a).
    pub const MORE: u8 = 8;
    /// [`number`](super::number) `what` of the damage is prevented, the rest stays (CR 615.1).
    pub const PREVENT: u8 = 9;
    /// The damage becomes `fixed`, or [`number`](super::number) `what` where that is not 0 (CR 614.1a).
    pub const SET: u8 = 10;
    /// What the damage would be dealt to is shuffled into its owner's library (CR 701.24).
    pub const SHUFFLE_IN: u8 = 11;
    /// The damage stays, and what was marked on the object before is removed (CR 120.6).
    pub const HEAL: u8 = 12;
    /// Routine `what` of the program, that of a trigger of the card which no event triggers, is run
    /// by the player who would draw in place of the draw (CR 121.6, 614.11), or by the controller of the
    /// effect right after the damage, whose amount is then its event's (CR 615.5). It is the one step of
    /// its body. In a compiled card `what` is the trigger's place on the face.
    pub const RUN: u8 = 13;
    /// What moves to exile is exiled with the source of the effect: link `what` names it (CR 607.2a). A step
    /// behind a move alone ([`MOVED`](super::MOVED)).
    pub const LINK: u8 = 15;
}

/// The number an [`act::MORE`], [`act::PREVENT`] or [`act::SET`] step reads as the damage would be dealt; a
/// value below these is a counter kind, counted on the permanent the replacement belongs to.
pub mod number {
    /// The power of that permanent (CR 208.1).
    pub const POWER: u16 = 0x100;
    /// The creatures the controller of the effect controls (CR 109.2).
    pub const CREATURES: u16 = 0x101;
    /// The number that the effect which made the row kept for it: the X of a spell or ability (CR 107.3a, 608.2h).
    pub const KEPT: u16 = 0x102;
}

/// Whom or what a [`Step`] is about.
pub mod on {
    /// The controller of the effect (CR 109.5).
    pub const YOU: u8 = 0;
    /// The permanent or player the damage would be dealt to; behind a move, the card in exile.
    pub const AFFECTED: u8 = 1;
    /// The permanent the replacement belongs to.
    pub const SOURCE: u8 = 2;
    /// The controller of the source of the damage, the last one of a source that is gone.
    pub const DEALER: u8 = 3;
    /// Of a text behind a shield ([`shield`](super::shield)): the source of the damage, which it is followed for
    /// apart.
    pub const DAMAGE_SOURCE: u8 = 4;
    /// Of a text behind a shield: what the shield row keeps.
    pub const KEPT: u8 = 5;
}

#[cfg(test)]
mod tests {
    use super::super::routine::{
        ALL, ALL_BUT, ALL_EXILE_TOP, ALL_GAIN_LIFE, ALL_MILL, ALL_PUT_COUNTERS, ALL_PUT_THAT_MANY,
        ALL_REMOVE_COUNTER, ALL_REMOVE_THAT_MANY, HALF_DOWN, HALF_UP, OPP_MILL, TOKENS, TOKENS_END,
    };
    use super::*;

    #[test]
    fn no_other_prevention_argument_names_a_body() {
        let one = [
            ALL,
            ALL_REMOVE_COUNTER,
            ALL_PUT_COUNTERS,
            HALF_UP,
            HALF_DOWN,
            ALL_GAIN_LIFE,
            ALL_EXILE_TOP,
            ALL_REMOVE_THAT_MANY,
            ALL_PUT_THAT_MANY,
        ];
        let ranges = [
            0..0x100,
            ALL_BUT..ALL_BUT + 0x100,
            ALL_MILL..ALL_MILL + 10,
            OPP_MILL..OPP_MILL + 10,
            TOKENS..TOKENS_END,
        ];
        for a in one.into_iter().chain(ranges.into_iter().flatten()) {
            assert_eq!(row(code(PREVENT, a)), None, "{a:#x}");
        }
        for k in 0..=0xFF {
            assert_eq!(row(routine(k)), Some(k));
            assert_eq!(row(moved(k)), Some(k));
            assert_eq!(row(code(EXILE_RIDER, u16::from(k))), None);
            assert_eq!(renumbered(moved(k), 1), moved(1));
            assert_eq!(renumbered(routine(k), 1), routine(1));
            assert_eq!((row(shield(k)), shield_row(shield(k))), (None, Some(k)));
            assert_eq!(shield_row(routine(k)), None);
            assert_eq!(renumbered(shield(k), 1), shield(1));
        }
        for f in (0..16).filter(|&f| f != PREVENT) {
            assert_eq!(row(code(f, BODY)), None);
        }
    }
}
