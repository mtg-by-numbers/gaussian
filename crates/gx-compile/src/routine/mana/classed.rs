//! `gx-compile::routine::mana::classed`: any production whose every unit has one class byte: what mana that
//! persists (`persist`) and mana that is spent only on some things (`class`) have in common (CR 106.1, 106.4,
//! 106.6). A fixed production is one `ADD_MANA` per type, a choice of one type a `CHOOSE_VALUE` with one `ADD_MANA`
//! per type, a count is read as the effect resolves.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, GENERIC, Text};
use crate::filter::Refusal;
use gx_ir::effect::{Effect, Mana};

/// Compiles the production `made` with `class` in every word.
pub(super) fn line(
    made: &Effect,
    class: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match made {
        Effect::AddMana(list) => {
            for &(m, n) in list {
                let off = word(m, n, class, c)?;
                t.lines
                    .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
            }
            Ok(())
        }
        Effect::AddManaChoice {
            colours,
            amount,
            identity: false,
        } => pick(colours, *amount, class, c, t),
        Effect::AddManaCounted { mana, per, count } => {
            super::counted(*mana, *per, count, class, c, t)
        }
        Effect::AddManaCountedEach { colours, count } => {
            super::each::line(colours, count, class, c, t)
        }
        _ => Err("compile:mana of one class production".into()),
    }
}

/// The constant word of `n` units of `m` with `class`: its offset among the words.
fn word(m: Mana, n: u8, class: u8, c: &mut Compiled) -> Result<usize, Refusal> {
    if matches!(m, Mana::Any | Mana::Chosen) {
        return Err("compile:mana of one class colour".into());
    }
    let ty = m as u8;
    let key = u16::from(class) | u16::from(ty) << 8 | GENERIC << 12;
    let off = c.words.len();
    c.words.push(u32::from(key) | u32::from(n) << 16);
    c.adds.push((ty, 0));
    Ok(off)
}

/// One choice among `colours`, as the effect resolves (CR 106.1, 608.2d): `CHOOSE_VALUE`, then
/// per option an `EQ`, a `JUMP_IF_NOT` over its `ADD_MANA`, and a `JUMP` to the end.
pub(super) fn pick(
    colours: &[Mana],
    amount: u8,
    class: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = u16::try_from(colours.len()).unwrap_or(u16::MAX);
    if !(2..=gx_prog::op::OPTION_MAX).contains(&n) {
        return Err("compile:mana of one class choice".into());
    }
    let offs = colours
        .iter()
        .map(|&m| word(m, amount, class, c))
        .collect::<Result<Vec<_>, _>>()?;
    let (d, e) = (t.reg()?, t.reg()?);
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, {}",
        gx_prog::op::OPTION_BASE + n,
        t.mana_seat()
    ));
    let mut ends = Vec::new();
    for (i, off) in offs.iter().enumerate() {
        let skip = (i + 1 < offs.len()).then(|| {
            t.lines.push(format!("EQ r{e}, r{d}, #{i}"));
            super::super::flow::hole(t)
        });
        t.lines
            .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
        if let Some(at) = skip {
            ends.push(super::super::flow::hole(t));
            let next = t.pc();
            super::super::flow::fill(t, at, format!("JUMP_IF_NOT r{e}, #{next}"));
        }
    }
    let end = t.pc();
    for at in ends {
        super::super::flow::fill(t, at, format!("JUMP #{end}"));
    }
    Ok(())
}
