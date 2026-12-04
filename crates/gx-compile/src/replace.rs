//! `gx-compile::replace`: a face's replacement and prevention definitions
//! (CR 614.1, 614.1a, 615.1) as `ReplDef` row codes, the shape
//! `gx-view::repl_index` reads.
//!
//! The codes here mirror `gx_view::repl_index::{kind, class, flags, qual,
//! filter, routine}`, because `gx-compile` has no `gx-view` edge (02's
//! module map); `gx-bench::real::replace` maps one table onto the other and
//! asserts every code equal. The two variants carry the two M1 shapes:
//! `PreventCombatDamageToSelf` is a `DamageDealt` row of the prevention
//! class, combat damage only, affected the source; `GainLifePlus(n)` is a
//! `GainLife` modified amount, affected the source's controller.

use crate::filter::Refusal;
use gx_ir::ability::Repl;
use gx_ir::filter::{CardType, Filter, Relation};

/// The event kind codes (`gx_state::event::EventKind` ordinals, D5).
pub mod kind {
    /// A damage event (`DamageDealt`).
    pub const DAMAGE_DEALT: u8 = 25;
    /// A life gain (`GainLife`).
    pub const GAIN_LIFE: u8 = 21;
    /// A zone move (`ZoneMove`).
    pub const ZONE_MOVE: u8 = 0;
}

/// The replacement classes (`gx_view::repl_index::class`).
pub mod class {
    /// Every other replacement and prevention effect (CR 616.1e).
    pub const OTHER: u8 = 4;
}

/// The entry flags (`gx_view::repl_index::flags`).
pub mod flags {
    /// A prevention effect (CR 615).
    pub const PREVENTION: u8 = 2;
}

/// The qualifier rows (`gx_view::repl_index::qual`).
pub mod qual {
    /// No qualifier: every event of the bucket.
    pub const ANY: u8 = 0;
    /// Combat damage only (CR 510.2): a `DamageDealt` row with its flag set.
    pub const COMBAT: u8 = 5;
}

/// The affected and source filters (`gx_view::repl_index::filter`).
pub mod filter {
    /// Anything.
    pub const ANY: u16 = 0;
    /// The source object itself.
    pub const SELF: u16 = 1;
    /// The source's controller.
    pub const YOU: u16 = 2;
    /// A nontoken creature a player other than the source's controller controls.
    pub const OPPONENT_NONTOKEN_CREATURE: u16 = 4;
}

/// The entry routines (`gx_view::repl_index::routine`).
pub mod routine {
    /// Prevent `arg` of the amount, `ALL` = all (CR 615.1).
    pub const PREVENT: u8 = 2;
    /// Add `arg` to the amount (a modified event, CR 614.1a).
    pub const ADD: u8 = 4;
    /// Exile instead and create the rider's token (CR 614.1a, 614.6, 111.1).
    pub const EXILE_RIDER: u8 = 10;
    /// "All" for [`PREVENT`].
    pub const ALL: u16 = 0xFFF;

    /// The routine id of `form` with `arg` (12 bits).
    pub const fn code(form: u8, arg: u16) -> u16 {
        (form as u16) << 12 | (arg & 0xFFF)
    }
}

/// One replacement definition of a face: an entry without its source,
/// field for field `gx_view::repl_index::ReplDef`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReplDef {
    /// The event kind it replaces ([`kind`]).
    pub kind: u8,
    /// For a zone move: the zone-move classes it can hit (0 here).
    pub zq: u16,
    /// Its [`qual`] row id, 0 = any.
    pub qualifier: u8,
    /// Its [`class`].
    pub class: u8,
    /// Its [`flags`].
    pub flags: u8,
    /// Its [`routine`].
    pub routine: u16,
    /// Its affected [`filter`].
    pub affected: u16,
    /// Its source [`filter`].
    pub source: u16,
}

/// The zone-move class bit of battlefield to graveyard (`ZoneClass::Die`,
/// CR 700.4).
pub const DIE: u16 = 1 << 1;

/// Compiles `r` into `out`, a face's replacement definitions in printed
/// order (CR 614.1, 615.1). A [`Repl::DiesExileInstead`] takes the next rider
/// index, the order of the face's token faces (`crate::tokens::Rows::repl`).
pub fn row(r: &Repl, out: &mut Vec<ReplDef>) -> Result<(), Refusal> {
    out.push(match r {
        Repl::DiesExileInstead { objects, .. } => {
            let want = Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::Opponent),
                Filter::Not(Box::new(Filter::Token)),
            ]);
            if *objects != want {
                return Err("engine:replacement objects".into());
            }
            let rider = out
                .iter()
                .filter(|d| (d.routine >> 12) as u8 == routine::EXILE_RIDER)
                .count();
            let rider = u16::try_from(rider).map_err(|_| "engine:replacement riders")?;
            ReplDef {
                kind: kind::ZONE_MOVE,
                zq: DIE,
                qualifier: qual::ANY,
                class: class::OTHER,
                flags: 0,
                routine: routine::code(routine::EXILE_RIDER, rider),
                affected: filter::OPPONENT_NONTOKEN_CREATURE,
                source: filter::ANY,
            }
        }
        Repl::PreventCombatDamageToSelf => ReplDef {
            kind: kind::DAMAGE_DEALT,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::PREVENT, routine::ALL),
            affected: filter::SELF,
            source: filter::ANY,
        },
        Repl::GainLifePlus(n) => ReplDef {
            kind: kind::GAIN_LIFE,
            zq: 0,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::ADD, u16::from(*n)),
            affected: filter::YOU,
            source: filter::ANY,
        },
    });
    Ok(())
}
