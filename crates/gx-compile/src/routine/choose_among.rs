//! `gx-compile::routine::choose_among`: one of `n` instruction lists chosen as
//! the ability resolves (CR 608.2d), such as "the colour of your choice"
//! (CR 105.1).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `ChooseSubset(lists)` | `CHOOSE_VALUE rD, #choose_option::pack(n, 1, n), ctx.controller` (`2^n - 1` lists), then per list but the last `EQ rE, rD, #(i + 1)`, `JUMP_IF_NOT rE, #next`, the list, `JUMP #end`; the last list runs unguarded | 105.1, 608.2d |
//! | `ChooseAmong(lists)` | `CHOOSE_VALUE rD, #(OPTION_BASE + n), ctx.controller`, then per list but the last `EQ rE, rD, #i`, `JUMP_IF_NOT rE, #next` (`JUMP_IF rD, #next` for list 0), the list, `JUMP #end`; the last list runs unguarded | 608.2d, 700.2 |
//! | `ChooseOne([a, b])`, alone or in a `May` ([`lists`]) | `ChooseAmong` of the two, in a `May` with an empty third list | 608.2d |
//! | `ChooseAmongBy(who, lists)` | as `ChooseAmong`, the seat of `who` in place of `ctx.controller` | 608.2d, 701.55a, 800.4g |
//!
//! An option whose first action can't be done is not offered (CR 608.2d; [`barred`]).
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

use super::flow::{can, can_be_impossible, test};
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::effect::{Effect, MAX_LISTS};
use gx_ir::filter::PlayerRef;
use gx_ir::flow::Cond;
use gx_ir::value::Value;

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

/// A choice of one of `lists`, as an effect says it.
pub(super) struct One<'a> {
    lists: &'a [Vec<Effect>],
    /// The player who chooses, `None` for the controller.
    who: Option<PlayerRef>,
    /// Whether "neither" is offered after the lists ("you may").
    neither: bool,
}

/// The choice of one list that `e` is, `None` for any other effect.
pub(super) fn lists(e: &Effect) -> Option<One<'_>> {
    let one = |lists, who| {
        Some(One {
            lists,
            who,
            neither: false,
        })
    };
    match e {
        Effect::ChooseOne(a) => one(&a[..], None),
        Effect::ChooseAmong(v) => one(v, None),
        Effect::ChooseAmongBy(who, v) => one(v, Some(*who)),
        Effect::May(steps) => match steps.as_slice() {
            // A "may" around a choice of another number of lists, a colour say, is its own yes or
            // no, which "if you do" reads; the choice follows a yes.
            [x @ Effect::ChooseOne(_)] => lists(x).map(|o| One { neither: true, ..o }),
            _ => None,
        },
        _ => None,
    }
}

/// Compiles the choice `e` (`ChooseSubset` or one of [`lists`]) into `t`.
pub(super) fn effect(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match (e, lists(e)) {
        (Effect::ChooseSubset(v), _) => subset(v, c, t),
        // One decision, so a reader never sees a yes or no (CR 608.2d).
        (_, Some(x)) if x.neither => line(&[x.lists, &[Vec::new()]].concat(), x.who, c, t),
        (_, Some(x)) => line(x.lists, x.who, c, t),
        _ => Err("engine:choose among".into()),
    }
}

const _: () = assert!(MAX_LISTS == gx_prog::op::OPTION_MAX as usize);

/// Compiles "choose one of `lists`" into `t`, chosen by `who`, else by the controller. Nothing
/// suspends inside an open batch (CR 101.4).
fn line(
    lists: &[Vec<Effect>],
    who: Option<PlayerRef>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 205.2a): the last of nine is not offered.
    let lists = match lists {
        [some @ .., _] if some.len() == 8 && crate::toggle::on("ninth-card-type-not-offered") => {
            some
        }
        all => all,
    };
    let n = u16::try_from(lists.len()).unwrap_or(u16::MAX);
    if !(2..=gx_prog::op::OPTION_MAX).contains(&n) {
        return Err("engine:choose among".into());
    }
    if crate::toggle::on("chosen-colour-is-white") {
        return lists[0].iter().try_for_each(|x| super::line(x, c, t));
    }
    if who.is_some() && t.batched {
        return Err("compile:choice of another player in a batch".into());
    }
    let mark = t.next;
    let seat = match who {
        // Wrong compile (scenario mutant): the controller is asked.
        Some(who) if !crate::toggle::on("may-by-controller-decides") => super::player(&who, t)?,
        _ => "ctx.controller".to_owned(),
    };
    let seat = match who {
        None => barred(lists, seat, c, t)?,
        // A villainous choice can take an impossible option (CR 701.55b), any other can't.
        Some(_)
            if lists
                .iter()
                .flat_map(|l| l.first())
                .any(|e| can_be_impossible(e, t)) =>
        {
            return Err("compile:impossible option of another player".into());
        }
        Some(_) => seat,
    };
    pick(
        lists,
        ((gx_prog::op::OPTION_BASE + n) | told(lists, who, t), 0),
        (&seat, mark),
        c,
        t,
    )
}

/// Where a choice among `lists` by `who` is a vote for a word, the registers that count the votes, as bits of its
/// immediate (`gx_prog::op::OPTION_VOTES`): option `i` adds one to the number in register `r + i`. 0 for any other
/// choice, and for numbers that aren't side by side.
fn told(lists: &[Vec<Effect>], who: Option<PlayerRef>, t: &Text<'_>) -> u16 {
    let counts = |l: &Vec<Effect>| match l.as_slice() {
        [Effect::BindValue(id, Value::Expr(x))]
            if **x == Expr::Add(Value::Bound(*id), Value::Fixed(1)) =>
        {
            t.bound_values
                .iter()
                .rev()
                .find(|b| b.0 == *id)
                .map(|b| b.1)
        }
        _ => None,
    };
    let Some(first) = who.and_then(|_| counts(lists.first()?)) else {
        return 0;
    };
    let apart = (first..).zip(lists).any(|(r, l)| counts(l) != Some(r));
    if apart {
        0
    } else {
        u16::from(first + 1) << gx_prog::op::OPTION_VOTES
    }
}

/// The chooser operand of a choice among `lists`: `seat`, with a bit for each list that begins with
/// an action that can't be done now (CR 608.2d; `gx_prog::op::OPTION_BARRED`).
fn barred(
    lists: &[Vec<Effect>],
    seat: String,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let first: Vec<bool> = (lists.iter())
        .map(|l| picks_one(l) || l.first().is_some_and(|e| can_be_impossible(e, t)))
        .collect();
    // With no option left the first list runs and does nothing: true of one step alone.
    if first.iter().all(|&x| x) && lists[0].len() > 1
        || lists.iter().flat_map(|l| l.first()).any(|e| {
            matches!(
                e,
                Effect::Sacrifice { .. }
                    | Effect::Discard(_)
                    | Effect::Transform(_)
                    | Effect::Flip(_)
            )
        })
    {
        return Err("compile:option that can be impossible".into());
    }
    if !first.contains(&true) || crate::toggle::on("impossible-option-offered") {
        return Ok(seat);
    }
    let word = t.reg()?;
    t.lines.push(format!("ADD r{word}, {seat}, #0"));
    for (i, list) in lists.iter().enumerate() {
        let Some(e) = list.first().filter(|_| first[i]) else {
            continue;
        };
        if i >= usize::from(gx_prog::op::OPTION_BARS) {
            return Err("compile:option that can be impossible".into());
        }
        let mark = t.next;
        let can = if picks_one(list) {
            test(&Cond::Can(Box::new(e.clone())), c, t)?
        } else {
            can(e, c, t)?
        };
        t.lines.push(format!("JUMP_IF {can}, #{}", t.pc() + 2));
        let bit = 1u32 << (gx_prog::op::OPTION_BARRED as usize + i);
        t.lines.push(format!("ADD r{word}, r{word}, #{bit}"));
        t.release(mark, c);
    }
    Ok(format!("r{word}"))
}

/// Whether all that `list` does is done to one object its controller chooses, which has to be there (CR 608.2d).
fn picks_one(list: &[Effect]) -> bool {
    match list {
        [Effect::ChooseCards(x)] => !x.upto && x.n == 1 && x.player == PlayerRef::You,
        [Effect::Pick(x), _] => {
            let one = !x.up_to && x.n == Some(Value::Fixed(1)) && x.also.is_empty();
            one && x.each.is_none() && x.by == PlayerRef::You
        }
        _ => false,
    }
}

/// Compiles "choose one or more of `n` options" into `t`: `lists` holds one
/// per non-empty set, `2^n - 1` of them (CR 608.2d, 105.1).
fn subset(lists: &[Vec<Effect>], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = (2..=gx_prog::op::OPTION_BARS)
        .find(|n| lists.len() + 1 == 1 << n)
        .ok_or("engine:choose subset")?;
    let n = u8::try_from(n).map_err(|_| "engine:choose subset")?;
    // Wrong on purpose (test-only): the empty set is a legal answer.
    let min = u8::from(!crate::toggle::on("chosen-colours-none-offered"));
    let imm = gx_prog::op::choose_option::pack(n, min, n);
    let mark = t.next;
    pick(lists, (imm, 1), ("ctx.controller", mark), c, t)
}

/// Compiles one mutually-exclusive arm `list`, giving it its own `ThisWay` state when no outer
/// move is live.
fn arm_lines(
    list: &[Effect],
    saved_other: &core::ops::Range<usize>,
    first_arm: usize,
    is_first: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !is_first && saved_other.end == 0 {
        t.other_arm = first_arm..t.pc();
    }
    let own = !t.this_way.has_moves();
    let outer = own.then(|| {
        let arm_body = gx_ir::effect::Body {
            effects: list.to_vec(),
            ..gx_ir::effect::Body::default()
        };
        let fresh = super::results::ThisWay::new(&arm_body, t.targets, t.this_way.is_apart());
        core::mem::replace(&mut t.this_way, fresh)
    });
    let res = if own {
        super::created::mode_lines(list, c, t)
    } else {
        super::created::lines(list, c, t)
    };
    if let Some(outer) = outer {
        t.this_way = outer;
    }
    t.other_arm = saved_other.clone();
    res
}

/// Whether any arm of `lists` contains a payment whose result register must stay live past `end`.
fn any_pay(lists: &[Vec<Effect>]) -> bool {
    lists.iter().any(|l| {
        crate::walk::all(l)
            .iter()
            .any(|x| matches!(x, Effect::Pay { .. } | Effect::PayBy { .. }))
    })
}

/// Emits the branch guard before arm `i` (when not the last arm) and returns its jump hole.
fn arm_skip(k: usize, d: u8, e: u8, less: bool, t: &mut Text<'_>) -> usize {
    match k {
        0 => {}
        _ if less => t.lines.push(format!("SUB r{d}, r{d}, #1")),
        k => t.lines.push(format!("EQ r{e}, r{d}, #{k}")),
    }
    hole(t)
}

/// One `CHOOSE_VALUE` of immediate `imm` asked of `seat`, then the list answered `i + first`.
/// The registers from `mark` on hold the seat, free once the question is answered.
///
/// A payment's result register is read by a later `Cond::Paid` whichever list ran, so each list
/// leaves the registers of the others 0, not the choice's answer or an earlier scratch value
/// (CR 118.3, 118.12).
fn pick(
    lists: &[Vec<Effect>],
    (imm, first): (u16, usize),
    (seat, mark): (&str, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let seat = seat.to_owned();
    if t.next > mark {
        // The answer may stand where the seat was read.
        t.release(mark, c);
    }
    let d = t.reg()?;
    // A vote for a word takes one from the answer before each later test, and no register for the test: the
    // numbers of the words need them.
    let less = first == 0 && imm >> gx_prog::op::OPTION_VOTES != 0;
    let e = if less { d } else { t.reg()? };
    let mark = t.next;
    let arm_mark = if any_pay(lists) { mark } else { d };
    t.lines.push(format!("CHOOSE_VALUE r{d}, #{imm}, {seat}"));
    let (saved_look, saved_found) = (t.look_used, t.found_live);
    let (mut any_look, mut any_found) = (false, false);
    let bound = t.bound_values.len();
    let first_arm = t.pc();
    let saved_other = t.other_arm.clone();
    let mut ends = Vec::new();
    let mut paid: Vec<Vec<u8>> = Vec::new();
    for (i, list) in lists.iter().enumerate() {
        (t.look_used, t.found_live) = (saved_look, saved_found);
        let last = i + 1 == lists.len();
        let skip = (!last).then(|| arm_skip(i + first, d, e, less, t));
        paid.iter().for_each(|r| super::pay::zero(r, t));
        let before = super::pay::results_mark(t);
        t.next = arm_mark;
        arm_lines(list, &saved_other, first_arm, i == 0, c, t)?;
        paid.push(super::pay::results_since(t, before));
        any_look |= t.look_used;
        any_found |= t.found_live;
        // The found card of one list is read by no step after the choice: another list may have run.
        t.bound_values.truncate(bound);
        t.release(arm_mark, c);
        if !last {
            t.next = t.next.max(mark);
        }
        if let Some(at) = skip {
            ends.push(hole(t));
            let next = t.pc();
            fill(
                t,
                at,
                if i + first > 0 && !less {
                    format!("JUMP_IF_NOT r{e}, #{next}")
                } else {
                    format!("JUMP_IF r{d}, #{next}")
                },
            );
        }
    }
    (t.look_used, t.found_live) = (saved_look || any_look, any_found);
    // The payments of the lists after the one that ran.
    let mut over = Vec::new();
    for (i, at) in ends.into_iter().enumerate() {
        let later: Vec<u8> = paid[i + 1..].concat();
        if later.is_empty() {
            over.push(at);
            continue;
        }
        over.push(hole(t));
        let here = t.pc();
        fill(t, at, format!("JUMP #{here}"));
        super::pay::zero(&later, t);
    }
    let end = t.pc();
    for at in over {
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
