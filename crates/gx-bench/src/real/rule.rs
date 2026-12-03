//! `gx-bench::real::rule`: the real-card program's rule changes of the game (CR 613.11)
//! and its combat checks (CR 508.1g-508.1h, 509.1d), as `Program::has_rules` and
//! `Program::has_combat_checks` of [`super::RealBook`] read them.
//!
//! Two facts: whether some card has a rule part, in a static or in an
//! effect a spell or an ability makes, and whether some card carries a combat
//! requirement or cost check. The parts themselves are read like any layer
//! part (`super::statics`, `super::effects`: `layer::RULES`); the checks are
//! the row's `Row::combat` (`gx_compile::combat`), served by
//! `Program::combat_checks`.
//!
//! Cost: built once with the program; a read is one flag.

use gx_compile::effects::Table;
use gx_compile::layout::Row;
use gx_compile::statics::Op;

/// Whether the program has any rule fact.
pub struct Rules {
    any: bool,
}

/// Whether `t` has a rule part.
fn table(t: &Table) -> bool {
    t.iter().flatten().any(|p| matches!(p.op, Op::Rule(_)))
}

/// Whether `row` has a rule part.
fn has(row: &Row) -> bool {
    let e = &row.effects;
    row.statics
        .iter()
        .flat_map(|s| &s.parts)
        .any(|p| matches!(p.op, Op::Rule(_)))
        || table(&e.spell)
        || e.abilities.iter().chain(&e.triggers).any(table)
}

impl Rules {
    /// The rule facts of `rows`.
    pub fn of(rows: &[Row]) -> Self {
        Self {
            any: rows.iter().any(has),
        }
    }

    /// Whether some card has one (`Program::has_rules`).
    pub fn any(&self) -> bool {
        self.any
    }
}

/// Whether the program has any combat check (CR 508.1d, 508.1g-508.1j, 509.1c-509.1f).
pub struct Combat {
    any: bool,
}

impl Combat {
    /// The combat-check fact of `rows`.
    pub fn of(rows: &[Row]) -> Self {
        Self {
            any: rows.iter().any(|r| !r.combat.is_empty()),
        }
    }

    /// Whether some card has one (`Program::has_combat_checks`).
    pub fn any(&self) -> bool {
        self.any
    }
}
