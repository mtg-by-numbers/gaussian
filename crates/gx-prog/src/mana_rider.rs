//! `gx-prog::mana_rider`: rider mana units and the program's table of riders (CR 106.6,
//! 601.2h, 603.7a, 611.2c, 702.10, 205.3).
//!
//! A rider unit's class byte is `0x80 | row`: row `row` of `Program::mana_riders`
//! (at most [`ROWS`]) says which spells it counts for ([`Row::test`]) and what a unit
//! spent on one does: haste ([`Row::grant`]) or a delayed trigger ([`Row::routine`]).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// Bit 7 of a mana unit's class byte: marks a rider unit (CR 106.6).
pub const RIDER: u8 = 0x80;
/// The row number's mask in a rider class byte (bits 0 to 6).
pub const ROW_MASK: u8 = 0x7F;
/// The most rows a program's table holds.
pub const ROWS: usize = 128;

/// [`Row::test`]: any creature spell.
pub const ANY_CREATURE: u8 = 0;
/// [`Row::test`]: a creature spell with the subtype id [`Row::arg`] (CR 205.3, 702.73a).
pub const CREATURE_SUBTYPE: u8 = 1;
/// [`Row::test`]: a creature spell that shares a creature type with a commander its
/// controller owns, in any zone ([`Row::arg`] unused; CR 903.3, 205.3m, 702.73a).
pub const SHARES_COMMANDER_TYPE: u8 = 2;
/// [`Row::test`]: a spell of any kind whose mana value on the stack is [`Row::arg`] or more
/// (CR 106.6, 202.3e; a face-down spell has 0, CR 708.2).
pub const MANA_VALUE_AT_LEAST: u8 = 3;

/// [`Row::test`]: a unit that counts no spell: mana that does not empty as steps end until the
/// cleanup step's end-of-turn stage ([`PERSIST_ROW`]; CR 106.4, 500.5, 514.2), or until the
/// combat phase ends ([`PERSIST_COMBAT_ROW`]; CR 511.3, 702.189a).
pub const PERSISTS: u8 = 4;
/// [`Row::test`]: a unit that counts no spell and is plain but for where it came from ([`Row::mark`]).
pub const MARKED: u8 = 5;
/// The row of the unit that persists until end of turn ([`Row::arg`] 1).
pub const PERSIST_ROW: u8 = 127;
/// The row of the unit that persists until end of combat ([`Row::arg`] 2). The rows a program's
/// riders number are those below it.
pub const PERSIST_COMBAT_ROW: u8 = 126;
/// The class byte of a persisting unit, `0x80 | 127`: it pays anything, like any rider class.
pub const PERSIST_CLASS: u8 = class(PERSIST_ROW);
/// The class byte of a unit that persists until end of combat, `0x80 | 126`.
pub const PERSIST_COMBAT_CLASS: u8 = class(PERSIST_COMBAT_ROW);

/// Whether class byte `c` names a unit that persists, until end of turn or of combat.
#[inline]
pub const fn persists(c: u8) -> bool {
    c >= PERSIST_COMBAT_CLASS
}

/// [`Row::grant`]: no haste.
pub const NO_GRANT: u8 = 0;
/// [`Row::grant`]: haste until end of turn (CR 702.10, 611.2a).
pub const HASTE_EOT: u8 = 1;
/// [`Row::grant`]: haste while the permanent stays on the battlefield (CR 611.2c).
pub const HASTE_INDEF: u8 = 2;

/// One rider of a program (CR 106.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Row {
    /// The spell test ([`ANY_CREATURE`], [`CREATURE_SUBTYPE`], [`SHARES_COMMANDER_TYPE`], [`MANA_VALUE_AT_LEAST`], [`MARKED`]).
    pub test: u8,
    /// The test's operand: a subtype id, or a mana value.
    pub arg: u16,
    /// Haste granted to the permanent the spell becomes.
    pub grant: u8,
    /// The trigger row's routine, pended once for each unit spent on a spell the
    /// row counts for (CR 603.7a); `0` for none.
    pub routine: u16,
    /// Where the unit came from, for a row that is another class but for that.
    pub mark: Mark,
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
        assert!((0..=255u8).all(|c| persists(c) == matches!(row_of(c), Some(126 | 127))));
    }
}
