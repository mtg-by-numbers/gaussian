//! `gx-prog::mana_only`: the program's table of what restricted mana may be spent on (CR 106.6, 601.2h, 602.2b,
//! 118.12).
//!
//! A unit whose class byte is `64 + k` ([`class`]) pays only what row `k` of `Program::mana_only` says: a spell
//! that passes one filter, an ability whose source passes another, or a cost that is neither. "Can't be spent
//! to cast ..." is the same row read from the other side: every spell but those, every ability and every other
//! cost. The classes 1 to 63, by card type alone, need no row (`gx-core::control::admit`).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Atom, Filter, atom, cmp, patch, sig};

/// The class of the first row.
pub const FIRST: u8 = 64;
/// The most rows of a program: the payment mask has a bit for each.
pub const ROWS: usize = 64;

/// The class byte of row `k`.
#[inline]
#[must_use]
pub const fn class(k: u8) -> u8 {
    FIRST + k
}

/// The kinds of a cost that a row names beside its filters ([`Row::costs`]).
pub mod cost {
    /// A cost of no spell and no activated ability: one an instruction makes (CR 118.12), a tax of combat (CR
    /// 508.1h, 509.1d) or a special action (CR 116.2).
    pub const OTHER: u16 = 1;
    /// The cost to foretell a card (CR 702.143a).
    pub const FORETELL: u16 = 1 << 1;
    /// The cost to turn a permanent face up (CR 116.2b, 708.7).
    pub const TURN_UP: u16 = 1 << 2;
    /// The same for a permanent that is a creature.
    pub const TURN_CREATURE_UP: u16 = 1 << 3;
    /// The cost to unlock a door (CR 709.5e).
    pub const DOOR: u16 = 1 << 4;
    /// The cost of an equip ability (CR 702.6a).
    pub const EQUIP: u16 = 1 << 5;
    /// The cost to gain a level of a Class (CR 717.2a).
    pub const CLASS_LEVEL: u16 = 1 << 6;
    /// The cost of a power-up ability (CR 702.193a).
    pub const POWER_UP: u16 = 1 << 7;
    /// The cost of a spell cast for its disturb cost (CR 702.146a).
    pub const DISTURB: u16 = 1 << 8;
    /// Any cost with a {C} in it (CR 107.4c).
    pub const COLOURLESS: u16 = 1 << 9;
    /// Every cost of no spell and no ability: a prohibition, which names no cost of a spell or an ability.
    pub const ALL: u16 = u16::MAX;
}

/// What mana of one class may be spent on: any of what its fields name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// The spells whose cost it pays, `None` for no spell.
    pub spells: Option<Filter>,
    /// The sources whose activated abilities' costs it pays, `None` for no ability.
    pub abilities: Option<Filter>,
    /// Those sources may be in any zone (CR 109.2c, 113.7), else on the battlefield (CR 109.2).
    pub any_zone: bool,
    /// The [`cost`] bits of the costs it pays whatever its filters say.
    pub costs: u16,
    /// What a unit gives the spell it is spent on ([`crate::mana_rider::gives`]), which is always one of `spells`:
    /// `NONE` or `CANT_BE_COUNTERED` (CR 101.2).
    pub gives: u8,
    /// Where the unit came from, for a row that is another class but for that.
    pub mark: crate::mana_rider::Mark,
}

impl Row {
    /// Mana that pays nothing.
    pub const NONE: Row = Row {
        spells: None,
        abilities: None,
        any_zone: false,
        costs: 0,
        gives: crate::mana_rider::gives::NONE,
        mark: crate::mana_rider::Mark { of: 0, from: 0 },
    };

    /// Mana for the spells of `f` alone.
    #[must_use]
    pub const fn spells(f: Filter) -> Row {
        Row {
            spells: Some(f),
            ..Row::NONE
        }
    }

    /// Mana for everything but the spells that `f` does not pass.
    #[must_use]
    pub const fn all_but(f: Option<Filter>) -> Row {
        Row {
            spells: f,
            abilities: Some(Filter::ANY),
            any_zone: true,
            costs: cost::ALL,
            ..Row::NONE
        }
    }
}

/// The attribute nibble of a mana word of row `k` of `Program::typed_mana` (`gx_state::event::mana::typed_row`).
#[must_use]
pub const fn typed_attr(k: u8) -> u16 {
    (k as u16 + 1) << 2
}

/// The most rows of `Program::typed_mana`.
pub const TYPED_ROWS: usize = 3;

/// What mana of the creature type its source chose may be spent on, where the unit's attributes have no name for
/// it (CR 106.6, 205.3m, 607.2d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Typed {
    /// The spells and sources it pays for if they are of the type; what it gives such a spell.
    pub of_type: Row,
    /// The spells it pays for whatever their types.
    pub any: Option<Filter>,
}

impl Row {
    /// Whether two copies of one card may differ in what this row says of them as spells: it reads something
    /// besides the printed types, colours, mana value and subtypes (the zone a spell is cast from, whose card it
    /// is, a commander, a keyword that may be given).
    #[must_use]
    pub fn tells_copies_apart(&self) -> bool {
        const PRINTED: u128 = (1 << sig::CTL) - 1;
        self.spells.is_some_and(|f| {
            let clauses = f.clauses.iter().take(usize::from(f.n));
            let atoms = f.atoms.iter().take(usize::from(f.atoms_n));
            clauses
                .into_iter()
                .any(|c| c.mask & !PRINTED != 0 || c.patch != patch::NONE)
                || atoms.into_iter().any(|a| {
                    !matches!(
                        a.kind,
                        atom::MANA_VALUE | atom::SUBTYPE | atom::SUBTYPE_IN | atom::TYPE_ANY
                    )
                })
        })
    }
}

/// The filter "of the subtype with this id" (CR 205.3).
#[must_use]
pub const fn of_subtype(id: u16) -> Filter {
    one(atom::SUBTYPE, cmp::EQ, id as i16)
}

/// The filter "of a card type in `types`" (CR 205.2).
#[must_use]
pub const fn of_types(types: u16) -> Filter {
    one(atom::TYPE_ANY, cmp::EQ, types as i16)
}

/// The filter of one atom.
#[must_use]
pub const fn one(kind: u8, cmp: u8, value: i16) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp,
        value,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_needs()
}
