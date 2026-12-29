//! `gx-compile::routine::mana::each`: one mana for each of a counted amount, each
//! unit of a type its controller picks (CR 106.1, 106.4, 605.3b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! `Effect::AddManaCountedEach` is a loop over the count, so the number of
//! choices is known only when the routine runs:
//!
//! ```text
//! MAX rW, <count>, #0 ; MIN rW, rW, #255     the units, 0 for a negative count
//! head: JUMP_IF_NOT rW, #end                 a count of 0 adds nothing (CR 106.5)
//!       CHOOSE_VALUE rD, #(OPTION_BASE + n), ctx.controller
//!       per type but the last: EQ rE, rD, #i; JUMP_IF_NOT rE, #next; ADD_MANA word; JUMP #cont
//!       the last type: ADD_MANA word
//! cont: SUB rW, rW, #1 ; JUMP #head
//! end:
//! ```
//!
//! A mana ability refuses it (`engine:counted pick in a mana ability`,
//! `layout::abilities`): its frame keeps no register across a pick, so the
//! loop would not end. The mana potential therefore never meets this layout.

use super::{GENERIC, MOST};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::effect::Mana;
use gx_ir::value::Value;

/// Compiles `count` choices among `colours`, one unit each.
pub(super) fn line(
    colours: &[Mana],
    count: &Value,
    class: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = u16::try_from(colours.len()).unwrap_or(u16::MAX);
    if !(2..=gx_prog::op::OPTION_MAX).contains(&n) {
        return Err("engine:mana choice outside an ability".into());
    }
    let amount = crate::routine::amount(count, c, t)?;
    let mut offs = Vec::with_capacity(colours.len());
    for &m in colours {
        let ty = m as u8;
        offs.push(c.words.len());
        c.words
            .push(u32::from(class) | u32::from(u16::from(ty) << 8 | GENERIC << 12) | 1 << 16);
        c.adds.push((ty, 0));
    }
    let (w, d, e) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("MAX r{w}, {amount}, #0"));
    t.lines.push(format!("MIN r{w}, r{w}, #{MOST}"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, {}",
        gx_prog::op::OPTION_BASE + n,
        t.mana_seat()
    ));
    let mut ends = Vec::with_capacity(colours.len());
    for (i, off) in offs.iter().enumerate() {
        let skip = (i + 1 < offs.len()).then(|| {
            t.lines.push(format!("EQ r{e}, r{d}, #{i}"));
            let at = t.pc();
            t.lines.push(String::new());
            at
        });
        // Wrong engine: every unit is the first type.
        let off = if crate::toggle::on("mana-each-first-type-only") {
            offs[0]
        } else {
            *off
        };
        t.lines
            .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
        if let Some(at) = skip {
            ends.push(t.pc());
            t.lines.push(String::new());
            let next = t.pc();
            t.lines[at] = format!("JUMP_IF_NOT r{e}, #{next}");
        }
    }
    let cont = t.pc();
    for at in ends {
        t.lines[at] = format!("JUMP #{cont}");
    }
    // Wrong engine: the one pick empties the count.
    if crate::toggle::on("mana-each-pick-once") {
        t.lines.push(format!("LOAD r{w}, #0"));
    } else {
        t.lines.push(format!("SUB r{w}, r{w}, #1"));
    }
    t.lines.push(format!("JUMP #{head}"));
    let end = t.pc();
    t.lines[head] = format!("JUMP_IF_NOT r{w}, #{end}");
    Ok(())
}
