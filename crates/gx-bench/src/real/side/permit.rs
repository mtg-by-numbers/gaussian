//! Side table `PERMIT`: permissions to play cards (CR 601.3).
//!
//! Its rows are read by index, which a mark in play keeps, so there are at most
//! [`side::PERMIT_ROWS`]. What a card prints and what a routine makes have an index table
//! each: a spell's routine id is its card row, so the two would share keys.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{RealBook, ability_routine, trigger_routine};
use super::SideTable;
use gx_compile::layout::Row;
use gx_prog::side::{self, Permit};

/// What has a permission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Record `1` of card row `0` prints it.
    Printed(u16, u8),
    /// Routine `0` makes it, its permission `1`.
    Made(u16, u8),
}

/// The permissions of a program.
pub struct Permits {
    rows: Vec<Permit>,
    printed: SideTable<u16>,
    made: SideTable<u16>,
}

impl Permits {
    /// The table of these rows, each at its place in the list. More rows than an index
    /// names, and two rows of one maker and number, are errors.
    pub fn of(rows: Vec<(By, Permit)>) -> Result<Self, String> {
        if rows.len() > side::PERMIT_ROWS {
            return Err(format!(
                "{} permissions, at most {}",
                rows.len(),
                side::PERMIT_ROWS
            ));
        }
        let (mut printed, mut made) = (Vec::new(), Vec::new());
        for (at, (by, _)) in (0u16..).zip(&rows) {
            match *by {
                By::Printed(card, record) => printed.push((side::key(card, 0, record), at)),
                By::Made(routine, index) => made.push((side::key(routine, 0, index), at)),
            }
        }
        Ok(Self {
            rows: rows.into_iter().map(|r| r.1).collect(),
            printed: SideTable::of(printed)?,
            made: SideTable::of(made)?,
        })
    }

    /// `Program::permit_printed` of record `record` of card row `card`.
    #[inline]
    pub fn printed(&self, card: u16, record: u8) -> Option<u16> {
        self.printed.get(side::key(card, 0, record)).copied()
    }

    /// `Program::permit_made`.
    #[inline]
    pub fn made(&self, routine: u16, index: u8) -> Option<u16> {
        self.made.get(side::key(routine, 0, index)).copied()
    }

    /// `Program::permit`.
    #[inline]
    pub fn get(&self, at: u16) -> Option<&Permit> {
        self.rows.get(usize::from(at))
    }

    /// Whether some permission is for a cost of its own rather than the mana cost (CR 118.9).
    pub fn any_cost(&self) -> bool {
        self.rows.iter().any(|p| p.price == side::price::COST)
    }

    /// Whether it has no row.
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

impl RealBook {
    /// This program with the permissions `rows` in place of those its cards have.
    pub fn with_permits(mut self, rows: Vec<(By, Permit)>) -> Result<Self, String> {
        self.side = self.side.with_permits(Permits::of(rows)?);
        Ok(self)
    }
}

/// The rows of the table: permission `i` of each routine, numbered as `shield_row` numbers them.
pub(super) fn rows(rows: &[Row]) -> Result<Vec<(By, Permit)>, String> {
    let mut out = Vec::new();
    let mut put = |routine: Option<u16>, made: &[Permit]| {
        for (i, p) in made.iter().enumerate() {
            let (Some(routine), Ok(i)) = (routine, u8::try_from(i)) else {
                return Err(format!("no key for permission {i}"));
            };
            out.push((By::Made(routine, i), *p));
        }
        Ok(())
    };
    for (card, r) in (1u16..).zip(rows) {
        put(Some(card), &r.permits)?;
        for (i, a) in (0u8..).zip(&r.abilities) {
            put(ability_routine(card, i), &a.permits)?;
        }
        for (i, t) in (0u8..).zip(&r.triggers) {
            put(trigger_routine(card, i), &t.permits)?;
        }
    }
    Ok(out)
}
