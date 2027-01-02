//! `gx-compile::routine::choose_act`: `Effect::ChooseAct`, a player chooses `n`
//! permanents they control and the whole choice is acted on at once
//! (CR 608.2d, 609.3).
//!
//! | `act` | Ops | CR |
//! |---|---|---|
//! | `Move(d)` | `CHOOSE_OBJ rS, #f, seat`; `MOVE_SET sS, #zone, #cause` (`dest::set_zone`) | 608.2d, 400.3 |
//! | `Destroy`, `DestroyNoRegen`, `Tap`, `Untap` | `CHOOSE_OBJ rS, #f, seat`; `BATCH_OPEN`; `FOR_EACH_IN rO, sS, #end`; the op on `rO`; `NEXT`; `BATCH_CLOSE` | 608.2d, 701.8a, 701.26 |
//!
//! An `Untap` offers only tapped permanents and a `Tap` only untapped ones
//! ([`pick_filter`], CR 701.26a, 701.26b, 608.2d): with no candidate nothing is
//! asked.
//!
//! The seat operand is the chooser's seat, with `n << 8` above it when `n` is
//! more than one: one pick list for all `n` (CR 609.3: fewer candidates, all of
//! them). Refusals: `engine:choose act in a mana ability`, `... in a batch`
//! (a suspension would split it, D4) and `engine:choose act set`.

mod each;
mod kinds;
mod rest;

use super::{Compiled, Text, dest, filter_ref, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::{ChooseAct, ChooseActKind, Effect};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Zone};

/// Whether `e` is one of the choose-then-act effects [`line`] compiles.
pub(super) fn takes(e: &Effect) -> bool {
    matches!(
        e,
        Effect::ChooseAct(_)
            | Effect::ChooseRest(_)
            | Effect::ChooseKinds(_)
            | Effect::ChooseEach(_)
    )
}

/// Compiles `Effect::ChooseAct(x)` into `t`.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::ChooseAct(x) => one_act(x, false, c, t),
        Effect::ChooseRest(x) => rest::line(x, c, t),
        Effect::ChooseKinds(x) => kinds::line(x, c, t),
        Effect::ChooseEach(x) => each::line(x, c, t),
        _ => Ok(()),
    }
}

/// Compiles `x`, or with `upto` "you may [act on] a permanent": the pick of one is the question, and none is the no
/// (CR 608.2d).
pub(super) fn one_act(
    x: &ChooseAct,
    upto: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:choose act in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose act in a batch".into());
    }
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = &x.set
    else {
        return Err("engine:choose act set".into());
    };
    let moved = moved_to(x.act, c)?;
    let set_reg = sacrifice::free_set(t, "choose act")?;
    let mark = t.next;
    let f = filter_ref(c, &pick_filter(x.act, filter), t)?;
    let seat = player(&x.player, t)?;
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"): the
    // ability's controller chooses, whoever the chooser is.
    let seat = if crate::toggle::on("chooser-is-controller") {
        "ctx.controller".to_string()
    } else {
        seat
    };
    let n = if crate::toggle::on("choose-act-moves-all") {
        u8::MAX >> 1
    } else {
        x.n
    };
    let word = if n > 1 || upto {
        let k = t.reg()?;
        let most = if n > 1 { u32::from(n) << 8 } else { 0 };
        let least = if upto { sacrifice::CHOOSE_OBJ_UPTO } else { 0 };
        t.lines.push(format!("ADD r{k}, {seat}, #{}", most | least));
        format!("r{k}")
    } else {
        seat
    };
    t.lines.push(format!("CHOOSE_OBJ r{set_reg}, {f}, {word}"));
    t.next = mark;
    if let Some((zone, cause)) = moved {
        t.lines
            .push(format!("MOVE_SET s{set_reg}, #{zone}, #{cause}"));
        return super::linked::moved(set_reg, zone, t);
    }
    act_on(x.act, x.player == PlayerRef::You, set_reg, t)?;
    t.next = mark;
    Ok(())
}

/// The pick filter of an act on the chosen permanents themselves: `filter` with
/// `Tapped` for `Untap` and `Not(Tapped)` for `Tap`, so a permanent the act
/// cannot change is never offered (CR 701.26a, 701.26b, 608.2d); `filter` as is
/// for the other acts. Test-only wrong compile (docs/hld/16-scenarios.md,
/// "Oracle faces"): the tapped state is not read.
pub(super) fn pick_filter(act: ChooseActKind, filter: &Filter) -> Filter {
    let state = match act {
        ChooseActKind::Untap => Filter::Tapped,
        ChooseActKind::Tap => Filter::Not(Box::new(Filter::Tapped)),
        _ => return filter.clone(),
    };
    if crate::toggle::on("choose-act-offers-any-state") {
        return filter.clone();
    }
    super::chosen::with_state(filter.clone(), state)
}

/// The zone and cause a `Move` act sends its permanents to, or `None` for the
/// acts `act_on` does.
pub(super) fn moved_to(act: ChooseActKind, c: &mut Compiled) -> Result<Option<(u16, u8)>, Refusal> {
    // CR 701.21a: a sacrifice is a move to the graveyard with the sacrifice cause.
    if act == ChooseActKind::Sacrifice {
        return Ok(Some((3, 2)));
    }
    let ChooseActKind::Move(d) = act else {
        return Ok(None);
    };
    let zc = dest::set_zone(d)?;
    if matches!(
        d,
        gx_ir::effect::Destination::LibraryTop | gx_ir::effect::Destination::LibraryBottom
    ) {
        c.library = true;
    }
    Ok(Some(zc))
}

/// Emits the act on the permanents of set register `set_reg`: one batch of
/// `DESTROY`, `DESTROY_NO_REGEN`, `TAP` or `UNTAP` over its members (CR 608.2d,
/// 701.8a, 701.26). A move is the caller's `MOVE_SET`. A player other than the controller who
/// chooses what to tap taps it (`by_you` false): "that player taps an untapped creature they control".
pub(super) fn act_on(
    act: ChooseActKind,
    by_you: bool,
    set_reg: u8,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let op = match act {
        ChooseActKind::Destroy => "DESTROY",
        ChooseActKind::DestroyNoRegen => "DESTROY_NO_REGEN",
        ChooseActKind::Tap => "TAP",
        _ => "UNTAP",
    };
    let o = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(if act == ChooseActKind::Tap && !by_you {
        format!("TAP r{o}, #{}", gx_prog::op::TAPPED_BY_ITS_CONTROLLER)
    } else {
        format!("{op} r{o}")
    });
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set_reg}, #{end}");
    }
    Ok(())
}
