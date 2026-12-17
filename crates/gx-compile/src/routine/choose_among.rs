//! `gx-compile::routine::choose_among`: one of `n` instruction lists chosen as
//! the ability resolves (CR 608.2d), such as "the colour of your choice"
//! (CR 105.1).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `ChooseSubset(lists)` | `CHOOSE_VALUE rD, #choose_option::pack(n, 1, n), ctx.controller` (`2^n - 1` lists), then per list but the last `EQ rE, rD, #(i + 1)`, `JUMP_IF_NOT rE, #next`, the list, `JUMP #end`; the last list runs unguarded | 105.1, 608.2d |
//! | `ChooseAmong(lists)` | `CHOOSE_VALUE rD, #(OPTION_BASE + n), ctx.controller`, then per list but the last `EQ rE, rD, #i`, `JUMP_IF_NOT rE, #next`, the list, `JUMP #end`; the last list runs unguarded | 608.2d, 700.2 |
//!
//! One decision of `n` options, option `i` the `i`th list (a colour choice
//! poses W U B R G in that order). The answer is delivered before any list
//! runs, so a list's effects see the choice made (CR 608.2d).
//!
//! `ChooseSubset` is one decision too: the picks of one or more of `n` options
//! are one pick list (a chosen option leaves it, `DONE` follows the first),
//! delivered as the bitmask of the options chosen, and list `m - 1` is the one
//! for mask `m`.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::Effect;

/// The choice `e` (`ChooseAmong` or `ChooseSubset`) with `f` applied to each step of each list.
pub(super) fn map(e: &Effect, f: impl Fn(&Effect) -> Effect) -> Effect {
    let (Effect::ChooseAmong(a) | Effect::ChooseSubset(a)) = e else {
        return e.clone();
    };
    let v = a.iter().map(|l| l.iter().map(&f).collect()).collect();
    match e {
        Effect::ChooseAmong(_) => Effect::ChooseAmong(v),
        _ => Effect::ChooseSubset(v),
    }
}

/// Compiles the choice `e` (`ChooseAmong` or `ChooseSubset`) into `t`.
pub(super) fn effect(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::ChooseAmong(lists) => line(lists, c, t),
        Effect::ChooseSubset(lists) => subset(lists, c, t),
        _ => Err("engine:choose among".into()),
    }
}

/// Compiles "choose one of `lists`" into `t`.
fn line(lists: &[Vec<Effect>], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = u16::try_from(lists.len()).unwrap_or(u16::MAX);
    if !(2..=gx_prog::op::OPTION_MAX).contains(&n) {
        return Err("engine:choose among".into());
    }
    if crate::toggle::on("chosen-colour-is-white") {
        return lists[0].iter().try_for_each(|x| super::line(x, c, t));
    }
    pick(lists, gx_prog::op::OPTION_BASE + n, 0, c, t)
}

/// Compiles "choose one or more of `n` options" into `t`: `lists` holds one
/// per non-empty set, `2^n - 1` of them (CR 608.2d, 105.1).
fn subset(lists: &[Vec<Effect>], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = (2..=gx_prog::op::OPTION_MAX)
        .find(|n| lists.len() + 1 == 1 << n)
        .ok_or("engine:choose subset")?;
    let n = u8::try_from(n).map_err(|_| "engine:choose subset")?;
    // Wrong on purpose (test-only): the empty set is a legal answer.
    let min = u8::from(!crate::toggle::on("chosen-colours-none-offered"));
    let imm = gx_prog::op::choose_option::pack(n, min, n);
    pick(lists, imm, 1, c, t)
}

/// One `CHOOSE_VALUE` of immediate `imm`, then the list answered `i + first`.
fn pick(
    lists: &[Vec<Effect>],
    imm: u16,
    first: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let d = t.reg()?;
    let e = t.reg()?;
    let mark = t.next;
    t.lines
        .push(format!("CHOOSE_VALUE r{d}, #{imm}, ctx.controller"));
    let saved_look = t.look_used;
    let mut any_look = false;
    let mut ends = Vec::new();
    for (i, list) in lists.iter().enumerate() {
        t.look_used = saved_look;
        let last = i + 1 == lists.len();
        let skip = (!last).then(|| {
            t.lines.push(format!("EQ r{e}, r{d}, #{}", i + first));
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
