//! `gx-compile::routine::choose_among`: one of `n` instruction lists chosen as
//! the ability resolves (CR 608.2d), such as "the colour of your choice"
//! (CR 105.1).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `ChooseAmong(lists)` | `CHOOSE_VALUE rD, #(OPTION_BASE + n), ctx.controller`, then per list but the last `EQ rE, rD, #i`, `JUMP_IF_NOT rE, #next`, the list, `JUMP #end`; the last list runs unguarded | 608.2d, 700.2 |
//!
//! One decision of `n` options, option `i` the `i`th list (a colour choice
//! poses W U B R G in that order). The answer is delivered before any list
//! runs, so a list's effects see the choice made (CR 608.2d).
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::Effect;

/// Compiles "choose one of `lists`" into `t`.
pub(super) fn line(
    lists: &[Vec<Effect>],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = u16::try_from(lists.len()).unwrap_or(u16::MAX);
    if !(2..=gx_prog::op::OPTION_MAX).contains(&n) {
        return Err("engine:choose among".into());
    }
    if crate::toggle::on("chosen-colour-is-white") {
        return lists[0].iter().try_for_each(|x| super::line(x, c, t));
    }
    let d = t.reg()?;
    let e = t.reg()?;
    let mark = t.next;
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, ctx.controller",
        gx_prog::op::OPTION_BASE + n
    ));
    let saved_look = t.look_used;
    let mut any_look = false;
    let mut ends = Vec::new();
    for (i, list) in lists.iter().enumerate() {
        t.look_used = saved_look;
        let last = i + 1 == lists.len();
        let skip = (!last).then(|| {
            t.lines.push(format!("EQ r{e}, r{d}, #{i}"));
            hole(t)
        });
        super::created::lines(list, c, t)?;
        any_look |= t.look_used;
        t.release(mark, c);
        if let Some(at) = skip {
            ends.push(hole(t));
            let next = t.pc();
            fill(t, at, format!("JUMP_IF_NOT r{e}, #{next}"));
        }
    }
    t.look_used = saved_look || any_look;
    let end = t.pc();
    for at in ends {
        fill(t, at, format!("JUMP #{end}"));
    }
    Ok(())
}

/// A placeholder line, filled once the jump's target is known.
fn hole(t: &mut Text<'_>) -> usize {
    let at = t.pc();
    t.lines.push(String::new());
    at
}

fn fill(t: &mut Text<'_>, at: usize, l: String) {
    if let Some(x) = t.lines.get_mut(at) {
        *x = l;
    }
}
