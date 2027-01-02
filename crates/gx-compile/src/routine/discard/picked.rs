//! `gx-compile::routine::discard::picked`: discarding cards picked as the instruction runs,
//! every card that matches, or all but the picked ones (CR 701.9a, 701.9b, 608.2d) as routine
//! ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Picked { player, filter, n, upto }` | `ADD rK, seat, #(min, max)`; `CHOOSE_HAND sN, #f, rK`; `MOVE_SET sN, #3, #4`: one pick list of the player's own hand, ended by done when `upto`, one batch | 608.2d, 609.3, 701.9b |
//! | `Objects(Zone { hand of One(p), filter })` ("discards all nonland cards") | `SET_OP sN, sN, #0`; `FOR_EACH_OBJ ...; SET_ADD sN, r, #0; NEXT`; `MOVE_SET sN, #3, #4`: no choice, one batch | 701.9a, 608.2c |
//! | `AllBut { player, keep }` | the hand collected into `sN`; `CHOOSE_HAND sK` of exactly `keep` cards; `SET_OP sN, sK, #3`; `MOVE_SET sN, #3, #4` | 608.2d, 609.3, 701.9a |
//!
//! The set the move leaves holds the cards discarded, wherever a replacement
//! sent them (CR 701.9c), for a later read (`discard_this_way`). Refused by
//! name: any of them in a mana ability or a batch, where the choice cannot
//! wait.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{
    Compiled, Text, amount, each_obj, emit_choose_hand_word, filter_ref, player, sacrifice,
    set_filter_owner,
};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::choose_hand;

/// `SET_OP`'s codes of the union and of the difference of two sets (`gx-core::exec::sets`).
const UNION: u8 = 2;
const DIFFERENCE: u8 = 3;
/// `MOVE_SET`'s operands of a discard: the owner's graveyard, `Cause::Discard`.
const DISCARDED: &str = "#3, #4";
/// The most cards a count read at run time picks (a hand never holds more).
const COUNT_MAX: u8 = 127;

/// Refuses a routine where no choice can wait.
pub(super) fn waits(c: &Compiled, t: &Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:discard in a mana ability".into());
    }
    if t.batched {
        return Err("engine:discard pick in a batch".into());
    }
    Ok(())
}

/// The cards of `who`'s hand that match `filter`.
pub(super) fn hand(who: PlayerRef, filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(who)),
        filter,
    }
}

/// The move that discards set register `reg`, noted for a later read.
pub(super) fn discard(reg: u8, who: PlayerRef, t: &mut Text<'_>) {
    t.lines.push(format!("MOVE_SET s{reg}, {DISCARDED}"));
    super::super::results::record_discard(t, who == PlayerRef::You);
}

/// Compiles `Discard::Picked` into `t` (module docs).
pub(in crate::routine) fn picked(
    who: PlayerRef,
    filter: &Filter,
    (n, upto): (u8, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    waits(c, t)?;
    if n == 0 || (n == u8::MAX && !upto) {
        return Err("engine:discard pick count".into());
    }
    // Test-only wrong compiles (CR 608.2d): the pick reads no filter, or must
    // be made in full.
    let any = Filter::Any;
    let filter = if crate::toggle::on("discard-pick-drops-filter") {
        &any
    } else {
        filter
    };
    let min = if upto && !crate::toggle::on("discard-pick-forced") {
        0
    } else {
        n
    };
    let reg = sacrifice::free_set(t, "discard")?;
    let mark = t.next;
    let zs = set_filter_owner(&hand(who, filter.clone()))?;
    if !zs.excluded.is_empty() || !zs.guards.is_empty() {
        return Err("engine:discard pick set".into());
    }
    let f = filter_ref(c, &zs.filter, t)?;
    let seat = player(&who, t)?;
    let k = t.reg()?;
    emit_choose_hand_word(k, &seat, min, n, choose_hand::HAND, c, t);
    t.lines.push(format!("CHOOSE_HAND r{reg}, {f}, r{k}"));
    c.regs = c.regs.max(t.next);
    t.next = mark;
    discard(reg, who, t);
    Ok(())
}

/// Compiles a discard of every card of the hand set `s` into `t`.
pub(in crate::routine) fn matching(
    s: &ObjSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let Some(r) = super::super::results::read(s) {
        waits(c, t)?;
        let reg = sacrifice::free_set(t, "discard")?;
        let mark = t.next;
        t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
        super::super::mill_this_way::each_moved_ops(
            r.k,
            r.filter_or_any(),
            false,
            c,
            t,
            |o, lines| lines.push(format!("SET_ADD s{reg}, {o}, #0")),
        )?;
        c.regs = c.regs.max(t.next);
        t.next = mark;
        t.lines.push(format!("MOVE_SET s{reg}, #3, #4"));
        super::super::results::record_discard(t, false);
        return Ok(());
    }
    let ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(who)),
        filter,
    } = s
    else {
        return Err("compile:discard objects set".into());
    };
    waits(c, t)?;
    let reg = sacrifice::free_set(t, "discard")?;
    let mark = t.next;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    // Test-only wrong compile (CR 701.9a): the whole hand goes.
    let every = hand(*who, Filter::Any);
    let from = if *filter != Filter::Any && crate::toggle::on("discard-matching-takes-all") {
        &every
    } else {
        s
    };
    each_obj(from, true, false, t, c, |o| {
        format!("SET_ADD s{reg}, {o}, #0")
    })?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    discard(reg, *who, t);
    Ok(())
}

/// The seat word of a pick by `who` in register `k`, returned: `n` cards (none when it is
/// below zero), or with `upto` that many at most, from what `mode` names.
pub(in crate::routine) fn counted(
    (n, upto): (&Value, bool),
    who: &PlayerRef,
    mode: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let n = amount(n, c, t)?;
    let seat = player(who, t)?;
    counted_word((&n, upto), &seat, mode, c, t)
}

/// [`counted`] for the number already in operand `n` and the seat in operand `seat`.
pub(in crate::routine) fn counted_word(
    (n, upto): (&str, bool),
    seat: &str,
    mode: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let k = t.reg()?;
    // The count times one in the word's least and one in its most.
    c.words.push(choose_hand::pack(u8::from(!upto), 1, 0));
    let each = c.words.len() - 1;
    t.lines.push(format!("MAX r{k}, {n}, #0"));
    t.lines.push(format!("MIN r{k}, r{k}, #{COUNT_MAX}"));
    t.lines.push(format!("MUL r{k}, r{k}, k@F{each}"));
    c.words.push(choose_hand::pack(0, 0, mode));
    let from = c.words.len() - 1;
    t.lines.push(format!("ADD r{k}, r{k}, k@F{from}"));
    t.lines.push(format!("ADD r{k}, r{k}, {seat}"));
    Ok(k)
}

/// Compiles `Discard::AllBut` into `t` (module docs).
pub(in crate::routine) fn all_but(
    who: PlayerRef,
    keep: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    waits(c, t)?;
    let all = sacrifice::free_set(t, "discard")?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let kept = sacrifice::free_set(t, "discard")?;
    hold_all_but((who, keep), (all, kept), c, t)?;
    discard(all, who, t);
    Ok(())
}

/// Adds the hand of `who` to `s{all}` but for the `keep` cards they choose, by way of `s{kept}`.
pub(in crate::routine) fn hold_all_but(
    (who, keep): (PlayerRef, &Value),
    (all, kept): (u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    each_obj(&hand(who, Filter::Any), true, false, t, c, |o| {
        format!("SET_ADD s{all}, {o}, #0")
    })?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    let f = filter_ref(c, &Filter::Any, t)?;
    let k = counted((keep, false), &who, choose_hand::HAND, c, t)?;
    t.lines.push(format!("CHOOSE_HAND r{kept}, {f}, r{k}"));
    c.regs = c.regs.max(t.next);
    t.next = mark;
    // Test-only wrong compile (CR 608.2d): the kept cards go too.
    let but = if crate::toggle::on("discard-all-but-keeps-none") {
        UNION
    } else {
        DIFFERENCE
    };
    t.lines.push(format!("SET_OP s{all}, s{kept}, #{but}"));
    Ok(())
}
