//! `gx-compile::casting`: ways to cast a spell other than the printed one (CR 601.2b, 601.2f, 118.9, 702.34a) as the face's casting rows.
//!
//! One [`gx_ir::casting::Casting`] becomes one [`gx_prog::casting::Casting`]
//! record in [`Rows::records`], at most [`MAX_PER_FACE`] a face. The engine
//! takes flashback (CR 702.34a): the listing offers the cast from the
//! graveyard at the permission's cost. The cost the `Cast` frame locks at
//! stage `TOTAL` is the printed one until `cast/total.rs` asks the casting
//! family for its base (`origin::base`), so a flashback cost written on the
//! card compiles only when [`TOTAL_HOOK`] says that line is cut; until then
//! it is refused `engine:flashback cost`, counted. The rest lower in the
//! front end and stop here, each under its own name:
//!
//! - `engine:cost of the spell itself`: "this spell costs {N} less" changes
//!   the listing's and the frame's total in the hand (`cast.rs`,
//!   `cast/total.rs`), where a cost modifier row (read from the battlefield)
//!   does not reach;
//! - `engine:additional mana cost`: the program's `Spell.additional` is
//!   written by the real-card program (`real.rs`).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Subtypes};
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::effect::Mana;
use gx_prog::casting::{self as prog, flag};
use gx_prog::spell::{GENERIC, Pips};

pub use prog::MAX_PER_FACE;

/// Whether `cast/total.rs` locks the cost a flashback permission names
/// (`origin::base`). False: the frame would charge the printed cost, so a
/// permission at another cost is refused instead of mispriced.
pub const TOTAL_HOOK: bool = false;

/// A face's casting rows, in printed order.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    /// The records (at most [`MAX_PER_FACE`]).
    pub records: Vec<prog::Casting>,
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
    }
}

fn pips_of(cost: &[(Option<Mana>, u8)]) -> Result<Pips, Refusal> {
    let mut pips: Pips = [0; 8];
    for &(colour, n) in cost {
        let p = pips
            .get_mut(colour.map_or(GENERIC, lane))
            .ok_or_else(|| "engine:flashback cost".to_owned())?;
        *p = p.saturating_add(n);
    }
    Ok(pips)
}

/// Compiles a way to cast `x` into `rows`.
pub fn row(x: &Casting, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let _ = st;
    let r = match x {
        Casting::Flashback(FlashCost::Printed) => prog::Casting {
            flags: flag::FLASHBACK | flag::PRINTED,
            pips: [0; 8],
        },
        Casting::Flashback(FlashCost::Mana(_)) if !TOTAL_HOOK => {
            return Err("engine:flashback cost".into());
        }
        Casting::Flashback(FlashCost::Mana(m)) => prog::Casting {
            flags: flag::FLASHBACK,
            pips: pips_of(m)?,
        },
        Casting::ReduceSelf(_) => return Err("engine:cost of the spell itself".into()),
        Casting::AdditionalMana(_) => return Err("engine:additional mana cost".into()),
    };
    if rows.records.len() >= MAX_PER_FACE {
        return Err("engine:casting records".into());
    }
    rows.records.push(r);
    Ok(())
}
