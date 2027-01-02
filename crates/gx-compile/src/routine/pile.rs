//! `gx-compile::routine::pile`: `Effect::ChoosePile`, one of the two piles a pick made is chosen
//! (CR 700.3), as routine ops.
//!
//! | Step | Ops | CR |
//! |---|---|---|
//! | the piles | [`pick`](super::pick)'s: `sA` holds the separator's picks, `sB` the rest; either may be empty | 700.3a, 700.3d |
//! | the choice | [`ask`]: a yes or no by the controller, or a choice of two options by another player; 1 is `sA` | 700.3, 800.4g |
//! | the other pile chosen | `sA` and `sB` change places through a third set | 700.3 |
//! | `each` | `FOR_EACH_SEAT rS`: the choice for the seat in `rS`; when it is the other pile, the seat's own objects (`bound_count::set`) change places through two sets of the loop; `NEXT` | 101.4, 700.3 |
//! | one pile face down | `sC`, the third set, holds the chosen pile when it is that one; a move to a hand asks it for each card (`IN_SET`) and is a `MOVE` that everybody sees or one that nobody does | 400.2, 701.20a |
//! | a later read of either pile | the ops of a pick's set | 700.3b |
//!
//! No object moves while piles are made and chosen (CR 700.3c); a pile is a set register, never an
//! object, and each of its objects takes its fate on its own (CR 700.3b). Refused by name: a mana
//! ability, a batch, the body of a loop over players.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::results::Place;
use super::{
    Compiled, Text, bound_count, dest, mill_this_way, pick, player, players, results, seats,
};
use crate::filter::Refusal;
use crate::toggle::on;
use gx_ir::effect::{ChoosePile, Destination};
use gx_ir::filter::{Filter, ObjSet};
use gx_ir::players::Seats;
use gx_prog::op::{OPTION_BASE, SHOWN_MOVE};

/// `SET_OP`'s codes: a copy, the union and the difference of two sets.
const COPY: u8 = 1;
const UNION: u8 = 2;
const DIFFERENCE: u8 = 3;

/// Compiles `Effect::ChoosePile(x)`.
pub(super) fn line(x: &ChoosePile, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() || t.batched || !t.bound.is_empty() {
        return Err("engine:pile choice".into());
    }
    let at = |id: u8, t: &Text<'_>| results::set_at(usize::from(id), false, t);
    let (a, b) = (at(x.chosen, t)?, at(x.other, t)?);
    match &x.each {
        Some((loops, k, from)) => by_each(x, (*loops, *k, from), (a, b), c, t)?,
        None => {
            let third = pick::empty(t)?;
            let mark = t.next;
            let hidden = pick::one_pile_shown(x.chosen, t.effects);
            let other = [
                (third, a, COPY),
                (a, b, COPY),
                (b, third, COPY),
                (third, a, COPY),
            ];
            asked(x, t, &other[..3 + usize::from(hidden)])?;
            if hidden {
                results::leave(t, unseen(x.chosen), Place::Set(third));
            }
            t.release(mark, c);
        }
    }
    if on("pile-is-one-object") {
        one_object(a, b, c, t)?;
    }
    results::capture_at(usize::from(x.chosen), a, true, t)?;
    results::renewed(usize::from(x.chosen), t);
    results::renewed(usize::from(x.other), t);
    Ok(())
}

/// The key of the cards of the chosen pile `k` that not every player saw: all of it, or none.
fn unseen(k: u8) -> usize {
    usize::from(u8::MAX) + 1 + usize::from(k)
}

/// The move of each object that passes `f` of a pile `k` to `d`. Into a hand everybody knows the cards of a
/// pile that lay face up, and nobody else those of the other (CR 400.2, 700.3, 701.20a).
pub(super) fn moved(
    k: u8,
    f: &Filter,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let op = dest::move_op(d, c)?;
    match d {
        Destination::Hand if !t.batched => {}
        Destination::Graveyard | Destination::Exile => {
            return mill_this_way::each_moved(k, f, !t.batched, c, t, |o| op.replace("{o}", o));
        }
        _ => return Err("engine:move of a pile that lay face down".into()),
    }
    let hidden = results::set_at(unseen(k), false, t)?;
    let shown = op.strip_suffix("#0").ok_or("engine:pile move")?;
    let shown = format!("{shown}#{SHOWN_MOVE}");
    // Wrong compile (scenario mutant `FaceDownPileIsTold`): whichever pile is taken, everybody knows it.
    let told = on("face-down-pile-is-told");
    let mark = t.next;
    let r = t.reg()?;
    mill_this_way::each_moved_ops(k, f, true, c, t, |o, lines| {
        let at = lines.len();
        lines.push(if told {
            format!("LOAD r{r}, #0")
        } else {
            format!("IN_SET r{r}, s{hidden}, {o}")
        });
        lines.push(format!("JUMP_IF r{r}, #{}", at + 4));
        lines.push(shown.replace("{o}", o));
        lines.push(format!("JUMP #{}", at + 5));
        lines.push(op.replace("{o}", o));
    })?;
    t.release(mark, c);
    Ok(())
}

/// The choice, then the `SET_OP`s `other`, passed over when the first pile is chosen.
fn asked(x: &ChoosePile, t: &mut Text<'_>, other: &[(u8, u8, u8)]) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant `PilesYouChoose`): the controller chooses the pile.
    let by = if on("piles-you-choose") {
        "ctx.controller".to_owned()
    } else {
        player(&x.by, t)?
    };
    let r = t.reg()?;
    t.lines.push(ask(r, &by));
    let end = t.pc() + 1 + other.len();
    t.lines.push(format!("JUMP_IF r{r}, #{end}"));
    for (to, with, code) in other {
        t.lines.push(format!("SET_OP s{to}, s{with}, #{code}"));
    }
    Ok(())
}

/// One pile is chosen for each seat (CR 101.4): the seat's objects change places when it is the other.
fn by_each(
    x: &ChoosePile,
    (loops, k, from): (Seats, u8, &ObjSet),
    (a, b): (u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (own, second) = (pick::empty(t)?, pick::empty(t)?);
    let mark = t.next;
    let s = t.reg()?;
    let head = players::open(t);
    t.lines.push(format!("SET_OP s{own}, s{own}, #0"));
    t.bound.push((k, s));
    let done = mill_this_way::collect_into(&bound_count::set(from, k, s), own, c, t);
    t.bound.pop();
    done?;
    c.regs = c.regs.max(t.next);
    // The seat's second pile goes to `second`, its first stays in `own`.
    let other = [
        (second, own, COPY),
        (second, a, DIFFERENCE),
        (own, second, DIFFERENCE),
        (a, own, DIFFERENCE),
        (a, second, UNION),
        (b, second, DIFFERENCE),
        (b, own, UNION),
    ];
    // Wrong compile (scenario mutant `EachPileSwapsAll`): the choice about one seat's piles is made for all.
    let whole = [(second, a, COPY), (a, b, COPY), (b, second, COPY)];
    let all = on("each-pile-swaps-all");
    asked(x, t, if all { &whole } else { &other })?;
    let code = seats::code(loops);
    players::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    t.release(mark, c);
    Ok(())
}

/// Wrong compile (scenario mutant `PileIsOneObject`, CR 700.3b): the first object of the chosen pile
/// stands for it, and every other one goes with the other pile.
fn one_object(a: u8, b: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let first = pick::empty(t)?;
    let mark = t.next;
    let r = t.reg()?;
    let head = t.pc();
    let out = head + 4;
    t.lines.push(format!("FOR_EACH_IN r{r}, s{a}, #{out}"));
    t.lines.push(format!("SET_ADD s{first}, r{r}, #0"));
    t.lines.push(format!("JUMP #{out}"));
    t.lines.push(format!("NEXT #{head}"));
    for (to, with, code) in [(b, a, UNION), (b, first, DIFFERENCE), (a, first, COPY)] {
        t.lines.push(format!("SET_OP s{to}, s{with}, #{code}"));
    }
    t.release(mark, c);
    Ok(())
}

/// The choice of a pile by `chooser` into `r{to}`, 1 or 0. The controller's is a yes or no: the
/// spell leaves the game with them. Another player's is one of two options, which another
/// player makes when the chooser has left (CR 800.4g); a yes or no would be declined, as a
/// choice whether to pay is (CR 800.4f).
fn ask(to: u8, chooser: &str) -> String {
    // The wrong compile (CR 800.4g) poses every chooser a yes or no.
    if chooser == "ctx.controller" || on("pile-choice-lost-with-its-chooser") {
        return format!("CHOOSE_MAY r{to}, {chooser}");
    }
    format!("CHOOSE_VALUE r{to}, #{}, {chooser}", OPTION_BASE + 2)
}
