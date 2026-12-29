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

/// The costs that are of no spell and no activated ability ([`Row::costs`]).
pub mod cost {
    /// A cost an instruction makes (CR 118.12), a tax of combat (CR 508.1h, 509.1d) or a special action (CR 116.2).
    pub const OTHER: u16 = 1;
    /// Every such cost.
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
    /// The [`cost`] bits of the other costs it pays.
    pub costs: u16,
}

impl Row {
    /// Mana that pays nothing.
    pub const NONE: Row = Row {
        spells: None,
        abilities: None,
        any_zone: false,
        costs: 0,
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
        }
    }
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
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: id as i16,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_needs()
}
