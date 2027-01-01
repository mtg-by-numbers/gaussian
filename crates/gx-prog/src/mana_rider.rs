//! `gx-prog::mana_rider`: rider mana units and the program's table of riders (CR 106.6,
//! 601.2h, 603.7a, 611.2c, 702.10, 205.3).
//!
//! A rider unit's class byte is `0x80 | row`: row `row` of `Program::mana_riders`
//! (at most [`ROWS`]) says which spells it counts for ([`Row::spells`]) and what a unit
//! spent on one does: it gives it something ([`Row::gives`]) or makes a delayed trigger ([`Row::routine`]).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Filter;

/// Bit 7 of a mana unit's class byte: marks a rider unit (CR 106.6).
pub const RIDER: u8 = 0x80;
/// The row number's mask in a rider class byte (bits 0 to 6).
pub const ROW_MASK: u8 = 0x7F;
/// The most rows a program's table holds.
pub const ROWS: usize = 128;

/// The row of the unit that persists until end of turn.
pub const PERSIST_ROW: u8 = 127;
/// The row of the unit that persists until end of combat.
pub const PERSIST_COMBAT_ROW: u8 = 126;
/// The first of the rows of persisting units, the odd ones until end of turn and the even ones until end of combat:
/// below 126 and 127 stand those that are the same but for where they came from ([`Row::mark`]). The rows a
/// program's riders number are those before it.
pub const PERSIST_FROM: u8 = 96;
/// The class byte of a persisting unit, `0x80 | 127`: it pays anything, like any rider class.
pub const PERSIST_CLASS: u8 = class(PERSIST_ROW);
/// The class byte of a unit that persists until end of combat, `0x80 | 126`.
pub const PERSIST_COMBAT_CLASS: u8 = class(PERSIST_COMBAT_ROW);

/// Whether class byte `c` names a unit that persists, until end of turn or of combat.
#[inline]
pub const fn persists(c: u8) -> bool {
    c >= class(PERSIST_FROM)
}

/// Whether class byte `c` names a unit that persists until end of turn, wherever it came from.
#[inline]
pub const fn persists_turn(c: u8) -> bool {
    persists(c) && c & 1 == PERSIST_CLASS & 1
}

/// Whether class byte `c` names a unit that persists until end of combat, wherever it came from.
#[inline]
pub const fn persists_combat(c: u8) -> bool {
    persists(c) && c & 1 == PERSIST_COMBAT_CLASS & 1
}

/// What a unit of a row gives a spell it is spent on, beside the row's trigger ([`Row::gives`]).
pub mod gives {
    /// Nothing.
    pub const NONE: u8 = 0;
    /// Haste until end of turn, for the permanent the spell becomes (CR 702.10, 611.2a).
    pub const HASTE_EOT: u8 = 1;
    /// Haste while that permanent stays on the battlefield (CR 611.2c).
    pub const HASTE_INDEF: u8 = 2;
    /// An additional +1/+1 counter to enter with (CR 614.1c).
    pub const COUNTER: u8 = 3;
    /// One for each time the spell, a commander, was cast from the command zone this game (CR 903.8).
    pub const COUNTER_PER_CAST: u8 = 4;
    /// That it can't be countered (CR 101.2).
    pub const CANT_BE_COUNTERED: u8 = 5;
}

/// One rider of a program (CR 106.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// The spells it counts for, as they are on the stack; `None` for a creature spell that shares a creature type
    /// with a commander its controller owns, in any zone (CR 903.3, 205.3m, 702.73a), which no filter says.
    /// Not read for a row that does nothing to a spell ([`Row::acts`]).
    pub spells: Option<Filter>,
    /// What each unit gives such a spell ([`gives`]).
    pub gives: u8,
    /// The trigger row's routine, pended once for each unit spent on a spell the
    /// row counts for (CR 603.7a); `0` for none.
    pub routine: u16,
    /// Where the unit came from, for a row that is another class but for that.
    pub mark: Mark,
}

impl Row {
    /// Whether a unit of the row does something to a spell; one that does not persists, or is plain but for
    /// where it came from ([`Row::mark`]).
    #[must_use]
    pub const fn acts(&self) -> bool {
        self.gives != gives::NONE || self.routine != 0
    }
}

/// What a unit says of the object whose ability made it, for the cards that ask it ("mana from a Treasure",
/// CR 106.3, 601.2h): beside a class that some routine adds stand rows that are the same but for this.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    /// The class it is but for this: 0 for plain mana.
    pub of: u8,
    /// The questions of `Program::mana_sources` that its source passed, bit `k` for question `k`; 0 for a row
    /// that says nothing of the source.
    pub from: u8,
}

/// The most questions a program asks about where mana came from: a bit of [`Mark::from`] each.
pub const SOURCES: usize = 8;

/// The questions of `sources` that ask of one permanent alone, bit `k` for question `k`: those of a name
/// (`gx_compile`'s `Subtypes::mana_source`), which only the permanent itself asks.
#[must_use]
pub fn of_itself(sources: &[crate::filter::Filter]) -> u8 {
    use crate::filter::atom::NAME_IS;
    let named = |f: &crate::filter::Filter| {
        (f.atoms.iter().take(usize::from(f.atoms_n))).any(|a| a.kind == NAME_IS)
    };
    (sources.iter().take(SOURCES).enumerate()).fold(0, |m, (k, f)| m | u8::from(named(f)) << k)
}

/// The class of the mana that is of class `of` and whose source passed the questions `from`, `None` when the
/// tables hold no such row.
#[must_use]
pub fn marked(riders: &[Row], only: &[crate::mana_only::Row], of: u8, from: u8) -> Option<u8> {
    if from == 0 {
        return Some(of);
    }
    let mark = Mark { of, from };
    let k = (riders.iter().position(|r| r.mark == mark)).map(|k| class(k as u8));
    k.or_else(|| {
        Some(crate::mana_only::class(
            only.iter().position(|r| r.mark == mark)? as u8,
        ))
    })
}

/// The questions that the source of a unit of class `c` passed ([`Mark::from`]).
#[must_use]
pub fn from_of(riders: &[Row], only: &[crate::mana_only::Row], c: u8) -> u8 {
    let mark = match (row_of(c), c.checked_sub(crate::mana_only::FIRST)) {
        (Some(r), _) => riders.get(usize::from(r)).map(|r| r.mark),
        (None, Some(k)) => only.get(usize::from(k)).map(|r| r.mark),
        (None, None) => None,
    };
    mark.map_or(0, |m| m.from)
}

/// Whether class byte `c` names a rider mana unit (bit 7 set).
#[inline]
pub const fn is_rider(c: u8) -> bool {
    c & RIDER != 0
}

/// The class byte of row `row`.
#[inline]
pub const fn class(row: u8) -> u8 {
    RIDER | (row & ROW_MASK)
}

/// The row of rider class byte `c`, or `None` for a unit that is no rider.
#[inline]
pub const fn row_of(c: u8) -> Option<u8> {
    if is_rider(c) {
        Some(c & ROW_MASK)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_marked_class_is_found_by_what_it_stands_for() {
        let rider = |of, from| Row {
            mark: Mark { of, from },
            ..Row::default()
        };
        let riders = [Row::default(), rider(0, 1), rider(0, 3)];
        let only = [crate::mana_only::Row {
            mark: Mark { of: 16, from: 1 },
            ..crate::mana_only::Row::NONE
        }];
        assert_eq!(marked(&riders, &only, 0, 0), Some(0));
        assert_eq!(marked(&riders, &only, 0, 3), Some(class(2)));
        assert_eq!(marked(&riders, &only, 16, 1), Some(64));
        assert_eq!(marked(&riders, &only, 0, 2), None);
        let from = [0, 0x80, 0x81, 0x82, 64, 16].map(|c| from_of(&riders, &only, c));
        assert_eq!(from, [0, 0, 1, 3, 1, 0]);
    }

    #[test]
    fn round_trip_encoding() {
        assert!((0..128u8).all(|c| row_of(c).is_none()));
        assert!((0..ROWS as u8).all(|r| row_of(class(r)) == Some(r)));
        assert_eq!((class(0), class(127)), (0x80, 0xFF));
        assert!((0..=255u8).all(|c| persists(c) == matches!(row_of(c), Some(96..=127))));
        assert!((0..=255u8).all(|c| persists(c) == (persists_turn(c) != persists_combat(c))));
        assert!(persists_turn(PERSIST_CLASS) && persists_combat(PERSIST_COMBAT_CLASS));
    }
}
