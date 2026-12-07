//! `gx-bench::real::rule`: the real-card program's rule changes of the game (CR 613.11),
//! its combat checks (CR 508.1g-508.1h, 509.1d) and its player rules
//! (CR 402.2, 305.2, 601.3e, 702.11c), as `Program::has_rules`,
//! `Program::has_combat_checks` and `Program::has_player_rules` of
//! [`super::RealBook`] read them.
//!
//! Three facts: whether some card has a rule part, in a static or in an
//! effect a spell or an ability makes; whether some card carries a combat
//! requirement or cost check; and whether some card carries a rule of a seat.
//! The parts themselves are read like any
//! layer part (`super::statics`, `super::effects`: `layer::RULES`); the checks
//! are the row's `Row::combat` (`gx_compile::combat`), and the player rules the
//! row's `Row::player_rules` (`gx_compile::player_rule`); a card that can't be
//! countered is asked per counter (`Program::cant_be_countered`, CR 101.2), so
//! it has no fact.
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

/// Whether the program has any player rule (CR 402.2, 305.2, 601.3e, 702.11c).
pub struct Players {
    any: bool,
    permits: bool,
    retains: bool,
}

impl Players {
    /// The player-rule fact of `rows`.
    pub fn of(rows: &[Row]) -> Self {
        Self {
            any: rows.iter().any(|r| !r.player_rules.is_empty()),
            retains: rows.iter().any(|r| {
                r.player_rules
                    .iter()
                    .any(|p| p.kind == gx_prog::player_rule::kind::RETAIN_MANA)
            }),
            permits: rows.iter().any(|r| {
                r.player_rules
                    .iter()
                    .any(|p| gx_prog::player_rule::kind::is_permit(p.kind))
            }),
        }
    }

    /// Whether some card has a play permission (`Program::has_play_permits`,
    /// CR 601.3).
    pub fn permits(&self) -> bool {
        self.permits
    }

    /// Whether some card has a retained-mana rule (`Program::has_retain_mana`,
    /// CR 500.5).
    pub fn retains(&self) -> bool {
        self.retains
    }

    /// Whether some card has one (`Program::has_player_rules`).
    pub fn any(&self) -> bool {
        self.any
    }
}
