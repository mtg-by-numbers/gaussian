//! `gx-compile::routine::mana::different`: `n` mana, each of a different colour its
//! controller picks as the effect resolves (CR 106.1, 605.3b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! `Effect::AddManaDifferent(n)` is `n` picks one after another, the k-th among the
//! `5 - k` colours not yet taken (W U B R G are the types 0 to 4):
//!
//! ```text
//! CHOOSE_VALUE rD, #(OPTION_BASE + 5 - k), ctx.controller    the rank among the colours left
//! LE rT, rLow, rD ; ADD rD, rD, rT                           once for each colour taken, lowest first:
//!                                                            a rank at or above it moves up one
//! MUL rU, rD, #256 ; ADD rU, rU, k@F<white> ; ADD_MANA ctx.controller, rU
//! ```
//!
//! The colour taken is that moved rank, so no two picks are the same type. A mana
//! ability refuses it (`engine:distinct pick in a mana ability`, `layout::abilities`).

use crate::filter::Refusal;
use crate::routine::{Compiled, Text};

/// The unit key's attribute nibble: the unit may pay generic pips.
const GENERIC: u16 = 2;
/// The type nibble's place in a word (`gx_state::event::mana`).
const TYPE_STEP: u16 = 256;

/// Compiles `n` (2 or 3) picks of one unit each, no colour taken twice.
pub(super) fn line(n: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !(2..=3).contains(&n) {
        return Err("engine:mana choice outside an ability".into());
    }
    // The white word with one unit; the type nibble steps to the other colours.
    let base = c.words.len();
    c.words.push(u32::from(GENERIC << 12) | 1 << 16);
    c.adds.push((0, 0));
    let (d, tmp, u) = (t.reg()?, t.reg()?, t.reg()?);
    let mut taken: Vec<u8> = Vec::with_capacity(3);
    for k in 0..n {
        t.lines.push(format!(
            "CHOOSE_VALUE r{d}, #{}, ctx.controller",
            gx_prog::op::OPTION_BASE + 5 - u16::from(k)
        ));
        // Lowest taken colour first: a rank at or above it skips it.
        if let [a] = taken[..] {
            t.lines.push(format!("LE r{tmp}, r{a}, r{d}"));
            t.lines.push(format!("ADD r{d}, r{d}, r{tmp}"));
        } else if let [a, b] = taken[..] {
            let (lo, hi) = (t.reg()?, t.reg()?);
            t.lines.push(format!("MIN r{lo}, r{a}, r{b}"));
            t.lines.push(format!("MAX r{hi}, r{a}, r{b}"));
            for bound in [lo, hi] {
                t.lines.push(format!("LE r{tmp}, r{bound}, r{d}"));
                t.lines.push(format!("ADD r{d}, r{d}, r{tmp}"));
            }
        }
        let kept = t.reg()?;
        t.lines.push(format!("ADD r{kept}, r{d}, #0"));
        taken.push(kept);
        t.lines.push(format!("MUL r{u}, r{kept}, #{TYPE_STEP}"));
        t.lines.push(format!("ADD r{u}, r{u}, k@F{base}"));
        t.lines.push(format!("ADD_MANA ctx.controller, r{u}"));
    }
    Ok(())
}
