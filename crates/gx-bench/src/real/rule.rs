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
use gx_prog::again::Again;

/// Whether the program has any rule fact, and the extra-trigger abilities
/// (CR 603.2d) of each row.
pub struct Rules {
    any: bool,
    any_again: bool,
    any_made_again: bool,
    again: Vec<Vec<Again>>,
}

/// Whether `t` has a rule part.
fn table(t: &Table) -> bool {
    t.iter().flatten().any(|p| {
        matches!(
            p.op,
            Op::Rule(_) | Op::BanStatic(_) | Op::RingBearer(_) | Op::Suspect(_)
        )
    })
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
            any_again: rows.iter().any(|r| {
                !r.again.is_empty()
                    || r.effects
                        .spell
                        .iter()
                        .chain(r.effects.abilities.iter().flatten())
                        .chain(r.effects.triggers.iter().flatten())
                        .flatten()
                        .any(|p| p.trigger_again)
            }),
            any_made_again: rows.iter().any(|r| {
                r.effects
                    .spell
                    .iter()
                    .chain(r.effects.abilities.iter().flatten())
                    .chain(r.effects.triggers.iter().flatten())
                    .flatten()
                    .any(|p| p.trigger_again)
            }),
            again: rows.iter().map(|r| r.again.clone()).collect(),
        }
    }

    /// Whether some card makes an ability trigger an additional time
    /// (`Program::has_trigger_again`).
    pub fn any_again(&self) -> bool {
        self.any_again
    }

    /// Whether some effect is a made trigger rule (`Program::has_made_trigger_rule`, CR 603.2d).
    pub fn any_made_again(&self) -> bool {
        self.any_made_again
    }

    /// Extra-trigger ability `k` of row `row` (`Program::trigger_again`).
    pub fn again_of(&self, row: u16, k: u8) -> Option<Again> {
        let at = usize::from(row).checked_sub(1)?;
        self.again.get(at)?.get(usize::from(k)).copied()
    }

    /// Whether some card has one (`Program::has_rules`).
    pub fn any(&self) -> bool {
        self.any
    }
}

/// Whether the program has any combat check (CR 508.1d, 508.1g-508.1j, 509.1c-509.1f).
pub struct Combat {
    any: bool,
    as_unblocked: bool,
    bars_targets: bool,
}

impl Combat {
    /// The combat-check facts of `rows`: of their statics and of the effects they make.
    pub fn of(rows: &[Row]) -> Self {
        use gx_prog::combat::Kind;
        let checks = || {
            rows.iter()
                .flat_map(|r| r.combat.iter().chain(r.effects.block_checks()))
        };
        Self {
            any: checks().any(|c| c.kind != Kind::CantBeTargeted),
            as_unblocked: checks().any(|c| c.kind == Kind::AssignAsUnblocked),
            bars_targets: checks().any(|c| c.kind == Kind::CantBeTargeted),
        }
    }

    /// Whether some effect bars a target (`Program::effects_bar_targets`, CR 115.1).
    pub fn bars_targets(&self) -> bool {
        self.bars_targets
    }

    /// Whether some card has an attacker assign its damage as though it weren't blocked
    /// (`Program::has_as_unblocked`, CR 510.1c, 609.4).
    pub fn as_unblocked(&self) -> bool {
        self.as_unblocked
    }

    /// Whether some card has one (`Program::has_combat_checks`).
    pub fn any(&self) -> bool {
        self.any
    }
}

/// Whether the static `s` gives cards flash off the battlefield, where they are cast from (CR 611.3a, 702.8a).
fn gives_flash(s: &gx_compile::statics::StaticRow) -> bool {
    let flash = gx_view::chars::kw::FLASH;
    s.parts.iter().any(|p| {
        matches!(p.op, gx_compile::statics::Op::AddKeywords(k) if k & flash != 0)
            && p.scope.prog.as_ref().is_some_and(|f| f.reads_zone())
    })
}

/// Whether the program has any player rule (CR 402.2, 305.2, 601.3e, 702.11c).
pub struct Players {
    any: bool,
    permits: bool,
    loyalty: bool,
    retains: bool,
    flash: bool,
    first_draw: bool,
    search_top: bool,
}

impl Players {
    /// The player-rule fact of `rows`.
    pub fn of(rows: &[Row]) -> Self {
        fn all(r: &Row) -> impl Iterator<Item = &gx_prog::player_rule::PlayerRule> {
            r.player_rules
                .iter()
                .chain(r.statics.iter().flat_map(|s| s.player_rules.iter()))
        }
        let flash = gx_prog::player_rule::kind::FLASH_FOR;
        Self {
            flash: rows.iter().flat_map(all).any(|p| p.what() == flash)
                || rows.iter().flat_map(|r| &r.statics).any(gives_flash),
            first_draw: rows
                .iter()
                .flat_map(all)
                .any(|p| p.what() == gx_prog::player_rule::kind::REVEAL_FIRST_DRAW),
            any: rows.iter().any(|r| all(r).next().is_some()),
            retains: rows
                .iter()
                .flat_map(all)
                .any(|p| p.what() == gx_prog::player_rule::kind::RETAIN_MANA),
            loyalty: rows
                .iter()
                .flat_map(all)
                .any(|p| p.what() == gx_prog::player_rule::kind::LOYALTY_GRANT),
            permits: rows
                .iter()
                .flat_map(all)
                .any(|p| gx_prog::player_rule::kind::is_permit_or_shown(p.what())),
            search_top: rows
                .iter()
                .flat_map(all)
                .any(|p| p.what() == gx_prog::player_rule::kind::SEARCH_TOP),
        }
    }

    /// Whether some card limits a search to the top cards of a library
    /// (`Program::has_search_top`, CR 701.23, 614.1a).
    pub fn search_top(&self) -> bool {
        self.search_top
    }

    /// Whether some card has a play permission (`Program::has_play_permits`,
    /// CR 601.3).
    pub fn permits(&self) -> bool {
        self.permits
    }

    /// Whether some card gives more freedom with loyalty abilities (`Program::has_loyalty_grants`, CR 606.3).
    pub fn loyalty(&self) -> bool {
        self.loyalty
    }

    /// Whether some card has the first card a player draws in a turn revealed (`Program::has_miracle`,
    /// CR 121.2).
    pub fn first_draw(&self) -> bool {
        self.first_draw
    }

    /// Whether some card has a retained-mana rule (`Program::has_retain_mana`,
    /// CR 500.5).
    pub fn retains(&self) -> bool {
        self.retains
    }

    /// Whether some card lets spells be cast as though they had flash, or gives them flash
    /// (`Program::has_flash_for`, CR 601.3e).
    pub fn flash(&self) -> bool {
        self.flash
    }

    /// Whether some card has one (`Program::has_player_rules`).
    pub fn any(&self) -> bool {
        self.any
    }
}

/// The two `Program` methods of the extra-trigger abilities (CR 603.2d), read
/// from `$s.rules` by the face's row (`$s.dfc`).
macro_rules! again_methods {
    ($s:ident) => {
        fn has_trigger_again(&$s) -> bool {
            $s.rules.any_again()
        }
        fn has_made_trigger_rule(&$s) -> bool {
            $s.rules.any_made_again()
        }
        fn trigger_again(&$s, card: u16, f: u8, k: u8) -> Option<gx_prog::again::Again> {
            $s.rules.again_of($s.dfc.row_of(card, f), k)
        }
    };
}
pub(crate) use again_methods;
