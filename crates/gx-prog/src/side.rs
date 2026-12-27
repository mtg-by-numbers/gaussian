//! `gx-prog::side`: the side tables of a program: what a few cards need beside the
//! packed records every card has.
//!
//! A table holds one kind of row, found by a packed [`key`]. A program says which
//! tables have a row in one word (`gx_view::ce::part::Program::side_flags`, a
//! [`flag`] for each table), so a program with no such card pays one test. There is
//! one `Program` method for each kind of row, not one for each table: every table
//! of filters is read by `side_filter`. The real program builds them all in
//! `gx-bench::real::side`.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::spell::{Cond, CountRead, Leg};

/// Filters: the scope of part `b` of static routine `a` (CR 611.3a).
pub const PART: u8 = 0;
/// Filters: row `c` of the replacement definitions routine `a` makes (CR 611.2, 614.1, 615.1).
pub const SHIELD_ROW: u8 = 1;
/// Filters: the other object of the event of trigger routine `a` (CR 603.2).
pub const TRIGGER_OTHER: u8 = 2;
/// How many tables of filters there are: their numbers are below it.
pub const FILTERS: u8 = 3;
/// [`CastExtra`] of record `c` of card row `a` (CR 601.2f).
pub const CAST_EXTRA: u8 = 3;
/// [`PickRules`] of routine `a` (CR 601.2c).
pub const PICK_RULES: u8 = 4;
/// [`Permit`]s, by index: at most [`PERMIT_ROWS`], since a mark in play keeps the index
/// (CR 601.3). A permission a card prints and one a routine makes are found apart, as a
/// spell's routine id is its card row.
pub const PERMIT: u8 = 5;
/// Player rules a given static has, in `Program::granted_static` (CR 113.10, 402.2): the bit
/// says that some has, so that a game where none has reads the printed ones alone.
pub const GIVEN_RULES: u8 = 6;

/// The most rows table [`PERMIT`] holds: what 12 bits name.
pub const PERMIT_ROWS: usize = 1 << 12;

/// The bit of table `table` in the word of tables that have a row.
#[must_use]
pub const fn flag(table: u8) -> u32 {
    1 << table
}

/// The key of a row, from the three numbers that name it in its table.
#[inline]
#[must_use]
pub const fn key(a: u16, b: u8, c: u8) -> u32 {
    (a as u32) << 16 | (b as u32) << 8 | c as u32
}

/// The most cost parts a [`CastExtra`] holds.
pub const CAST_PARTS: usize = 3;

/// What a cost record of a spell says beyond its packed
/// [`Casting`](crate::casting::Casting) (CR 601.2b, 601.2f).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CastExtra {
    /// The record counts only while this holds; [`Cond::NONE`] for always.
    pub cond: Cond,
    /// Its amount, when it is read from the game.
    pub amount: Option<CountRead>,
    /// Its parts beside the record's own, in printed order.
    pub parts: [Option<Leg>; CAST_PARTS],
}

/// Rules over the picks of a target or a choice made together. No card has one yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickRules {}

/// One permission to play cards. No card has one yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permit {}
