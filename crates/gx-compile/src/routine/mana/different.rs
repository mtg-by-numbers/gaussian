//! `gx-compile::routine::mana::different`: `n` mana, each of a different colour its
//! controller picks as the effect resolves (CR 106.1, 605.3b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! `Effect::AddManaDifferent(n)` picks its colours lowest first (W U B R G are the
//! types 0 to 4): each pick is among the colours above the last one taken that
//! still leave room for the rest, its unit is added at once, and the next pick
//! is in the arm of that colour, so no colour repeats and every set of `n` is
//! one sequence of answers. A pick of one colour is no pick:
//!
//! ```text
//! CHOOSE_VALUE rD, #(OPTION_BASE + k), ctx.controller   k colours to pick from
//! EQ rE, rD, #i ; JUMP_IF_NOT rE, #next                  each colour but the last
//! ADD_MANA ctx.controller, k@F<colour>                   then the next pick, in this arm
//! JUMP #end
//! ```
//!
//! The arm, not a register, holds the colours taken, so a mana ability runs it
//! in its activation (`gx-core` `control::activate` keeps only the answered
//! register past a pick); the mana potential reads the layout back by its
//! counts (`gx-core` `potential::each::Distinct`): two colours are 4 picks and
//! 14 words, three are 6 picks and 19 words.

use crate::filter::Refusal;
use crate::routine::{Compiled, Text};

/// The unit key's attribute nibble: the unit may pay generic pips.
const GENERIC: u16 = 2;

/// Compiles `n` (2 or 3) units of restriction `class` (0 for none, CR 106.6),
/// no colour taken twice.
pub(super) fn line(n: u8, class: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !(2..=3).contains(&n) {
        return Err("engine:mana choice outside an ability".into());
    }
    // One word of one unit per colour, of the production's class.
    let base = c.words.len();
    for ty in 0..5u8 {
        c.words
            .push(u32::from(u16::from(class) | u16::from(ty) << 8 | GENERIC << 12) | 1 << 16);
        c.adds.push((ty, 0));
    }
    let (d, e) = (t.reg()?, t.reg()?);
    let mut ends = Vec::new();
    pick(n, 0, None, (base, d, e), &mut ends, t);
    let end = t.pc();
    for at in ends {
        t.lines[at] = format!("JUMP #{end}");
    }
    Ok(())
}

/// The pick of one of `left` colours still to take, from colour `low` up,
/// leaving room for the rest; `first` is the first colour taken, if any.
fn pick(
    left: u8,
    low: u8,
    first: Option<u8>,
    (base, d, e): (usize, u8, u8),
    ends: &mut Vec<usize>,
    t: &mut Text<'_>,
) {
    let high = 5 - left;
    if high > low {
        t.lines.push(format!(
            "CHOOSE_VALUE r{d}, #{}, {}",
            gx_prog::op::OPTION_BASE + u16::from(high - low + 1),
            t.mana_seat()
        ));
    }
    for ty in low..=high {
        let skip = (ty < high).then(|| {
            t.lines.push(format!("EQ r{e}, r{d}, #{}", ty - low));
            t.lines.push(String::new());
            t.pc() - 1
        });
        // Wrong compile (CR 106.1): every unit is the first colour taken.
        let unit = match first {
            Some(f) if crate::toggle::on("different-colours-may-repeat") => f,
            _ => ty,
        };
        t.lines.push(format!(
            "ADD_MANA {}, k@F{}",
            t.mana_seat(),
            base + usize::from(unit)
        ));
        if left > 1 {
            pick(left - 1, ty + 1, first.or(Some(ty)), (base, d, e), ends, t);
        }
        if let Some(at) = skip {
            ends.push(t.pc());
            t.lines.push(String::new());
            t.lines[at] = format!("JUMP_IF_NOT r{e}, #{}", t.pc());
        }
    }
}
