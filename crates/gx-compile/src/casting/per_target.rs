//! `gx-compile::casting::per_target`: compiles [`gx_ir::casting::Casting::PerTarget`]
//! into a [`gx_prog::casting::flag::PER_TARGET`] record (CR 601.2c, 601.2f, 118.9d).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#total-cost-6012f).

use crate::filter::Refusal;
use gx_ir::cost::{Cost, CostPart};
use gx_prog::casting::{self as prog, flag};
use gx_prog::spell::{Leg, Pips, leg};

/// Compiles a per-target additional cost (mana parts and one fixed life payment, the `alt`
/// leg [`leg::LIFE`] paid per target at stage `COSTS`; CR 119.4) to one
/// [`flag::PER_TARGET`] record with its `beyond` count.
pub(super) fn row(c: &Cost, beyond: u8) -> Result<prog::Casting, Refusal> {
    if c.parts.is_empty() {
        return Err("engine:per-target cost".into());
    }
    let mut pips: Pips = [0; 8];
    let mut alt = prog::Casting::NONE.alt;
    for part in &c.parts {
        match part {
            CostPart::Mana(m) if m.x == 0 && m.flex.is_empty() => {
                for (d, s) in pips.iter_mut().zip(crate::layout::pips(m)) {
                    *d = d.saturating_add(s);
                }
            }
            CostPart::PayLife(gx_ir::value::Value::Fixed(n)) if alt.kind == 0 => {
                match u16::try_from(*n) {
                    Ok(n) if n > 0 => {
                        alt = Leg {
                            kind: leg::LIFE,
                            n,
                            ..alt
                        }
                    }
                    _ => return Err("engine:per-target cost".into()),
                }
            }
            _ => return Err("engine:per-target cost".into()),
        }
    }
    Ok(prog::Casting {
        flags: flag::PER_TARGET,
        pips,
        alt,
        beyond,
        ..Default::default()
    })
}
