//! `gx-compile::costred`: static abilities that change what spells cost
//! (CR 601.2f, 118.7) as the face's cost modifier rows
//! (`gx_prog::costmod::CostMod`).
//!
//! One [`gx_ir::costred::CostMod`] becomes one row: whose spells (`YOU`,
//! `OPPONENTS` or both, `flag`), the pips moved, and the spell filter
//! compiled like any other (`crate::filter::compile`, subtypes numbered
//! with the program's). A face has at most [`MAX_PER_FACE`] rows, else
//! `engine:cost modifiers`; a filter on the spell itself ("this spell") is
//! refused `engine:cost modifier of the spell itself`: a row is read from
//! the battlefield.

use crate::filter::{Refusal, Site, Subtypes};
use crate::routine::counter;
use gx_ir::costred::{CostMod, Scale, Who};
use gx_ir::effect::{Counter, Mana};
use gx_prog::costmod::{self, flag};
use gx_prog::filter::atom;
use gx_prog::spell::{GENERIC, Pips};

pub use costmod::MAX_PER_FACE;

/// A face's cost modifier rows, in printed order.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    /// The rows (at most [`MAX_PER_FACE`]).
    pub mods: Vec<costmod::CostMod>,
}

/// The [`Pips`] index of a coloured type: W U B R G C.
const fn lane(m: Mana) -> usize {
    match m {
        Mana::W => 0,
        Mana::U => 1,
        Mana::B => 2,
        Mana::R => 3,
        Mana::G => 4,
        Mana::C => 5,
        // Never a cost symbol: past the lanes, so a cost naming it is refused.
        Mana::Chosen | Mana::Any => 8,
    }
}

/// Compiles the cost modifier `m` into `rows`.
pub fn row(m: &CostMod, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    if rows.mods.len() >= MAX_PER_FACE {
        return Err("engine:cost modifiers".into());
    }
    let mut pips: Pips = [0; 8];
    for &(colour, n) in &m.pips {
        let at = colour.map_or(GENERIC, lane);
        let p = pips
            .get_mut(at)
            .ok_or_else(|| "engine:cost modifiers".to_owned())?;
        *p = p.saturating_add(n);
    }
    let who = match m.who {
        Who::You => flag::YOU,
        Who::Opponents => flag::OPPONENTS,
        Who::All => flag::YOU | flag::OPPONENTS,
    };
    let filter =
        crate::filter::compile_with(&m.spells, Site::SpellCost, st, crate::filter::fills::CHOICE)?;
    // A row is read from the battlefield, where "this spell" is no spell.
    if filter
        .atoms
        .iter()
        .take(usize::from(filter.atoms_n))
        .any(|a| matches!(a.kind, atom::SOURCE | atom::ATTACHED))
    {
        return Err("engine:cost modifier of the spell itself".into());
    }
    let per_counter = match m.scale {
        Scale::Fixed => 0,
        Scale::PerSourceCounter(Counter::PlusOne) => counter::PLUS_ONE,
        Scale::PerSourceCounter(Counter::MinusOne) => counter::MINUS_ONE,
        Scale::PerSourceCounter(_) => return Err("engine:cost modifier counter".into()),
        Scale::PerControlled(_) | Scale::PerCommanderCast => 0,
    };
    let per_type = match m.scale {
        Scale::PerControlled(t) if !m.increase => 1u16 << crate::filter::type_bit(t),
        Scale::PerControlled(_) => return Err("engine:cost modifier count increase".into()),
        Scale::PerCommanderCast if m.increase => {
            return Err("engine:cost modifier count increase".into());
        }
        _ => 0,
    };
    // A coloured-only mark on an increase has no meaning: refused.
    if m.coloured_only && (m.increase || pips[GENERIC] != 0) {
        return Err("engine:cost modifier coloured only".into());
    }
    rows.mods.push(costmod::CostMod {
        flags: who
            | if m.increase { flag::INCREASE } else { 0 }
            | if m.coloured_only {
                flag::COLOURED_ONLY
            } else {
                0
            }
            | if m.scale == Scale::PerCommanderCast {
                flag::PER_CMDR_CAST
            } else {
                0
            },
        per_counter,
        per_type,
        pips,
        filter,
    });
    Ok(())
}
