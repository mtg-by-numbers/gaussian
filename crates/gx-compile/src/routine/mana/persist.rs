//! `gx-compile::routine::mana::persist`: mana that does not empty as steps end until the cleanup
//! step's end-of-turn stage, or until end of combat (CR 106.4, 500.5, 511.3, 514.2, 611.2a) as
//! routine ops.
//!
//! `Effect::AddManaPersists(inner, EndOfTurn)` compiles `inner`'s production with the class byte
//! `gx_prog::mana_rider::PERSIST_CLASS` (row 127 of the program's mana-unit table, test
//! `PERSISTS`), or for `EndOfCombat` `PERSIST_COMBAT_CLASS` (row 126), in every word: a fixed production is one `ADD_MANA` per type; a choice of one type
//! is a `CHOOSE_VALUE` with one `ADD_MANA` per type. Any restriction inside, or a mana ability,
//! refuses by name. The engine keeps those units through step ends (`gx-core`
//! `control::step::pool`), turns them into plain mana at 514.2, and pays with them last.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, GENERIC, Text};
use crate::filter::{Refusal, RiderKey};
use gx_ir::continuous::Duration;
use gx_ir::effect::{Effect, Mana};

/// Compiles `inner` as mana that persists for `d` (CR 106.4, 611.2a).
pub(super) fn line(
    inner: &Effect,
    d: Duration,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !matches!(d, Duration::EndOfTurn | Duration::EndOfCombat) {
        return Err("compile:mana persists duration".into());
    }
    let key = RiderKey::Persist(d);
    let class = if crate::toggle::on("mana-persists-plain") {
        0
    } else {
        t.st.rider_class(&key)?
    };
    match inner {
        Effect::AddMana(list) => {
            for &(m, n) in list {
                let off = word(m, n, class, c)?;
                t.lines
                    .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
            }
        }
        Effect::AddManaChoice {
            colours,
            amount,
            identity: false,
        } => pick(colours, *amount, class, c, t)?,
        Effect::AddManaCounted { mana, per, count } => {
            // Wrong engine: the counted words keep class 0.
            let class = if crate::toggle::on("mana-persists-counted-plain") {
                0
            } else {
                class
            };
            super::counted(*mana, *per, count, class, c, t)?;
        }
        Effect::AddManaCountedEach { colours, count } => {
            let class = if crate::toggle::on("mana-persists-counted-plain") {
                0
            } else {
                class
            };
            super::each::line(colours, count, class, c, t)?;
        }
        Effect::AddManaMore(_) | Effect::AddManaRider(_) | Effect::AddManaWhenSpent(_) => {
            return Err("compile:mana persists restriction".into());
        }
        _ => return Err("compile:mana persists production".into()),
    }
    t.st.rider_note(key, None);
    Ok(())
}

/// The constant word of `n` units of `m` with `class`: its offset among the words.
fn word(m: Mana, n: u8, class: u8, c: &mut Compiled) -> Result<usize, Refusal> {
    if matches!(m, Mana::Any | Mana::Chosen) {
        return Err("compile:mana persists colour".into());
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
fn pick(
    colours: &[Mana],
    amount: u8,
    class: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = u16::try_from(colours.len()).unwrap_or(u16::MAX);
    if !(2..=gx_prog::op::OPTION_MAX).contains(&n) {
        return Err("compile:mana persists choice".into());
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
