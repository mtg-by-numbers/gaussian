//! `gx-compile::routine::chosen`: an instruction over up to `n` permanents
//! its player chooses as it runs (`ObjSet::ChosenUpTo`, CR 608.2d, 609.3).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Untap(ChosenUpTo { player: You, set: battlefield Zone, n })` | `ADD rK, ctx.controller, #(n << 8)`; `CHOOSE_OBJS rM, #f, rK`; `BATCH_OPEN`; `FOR_EACH_IN rO, s0, #end`; `UNTAP rO`; `NEXT #head`; `BATCH_CLOSE` | 608.2d, 609.3, 701.26b |
//! | `Tap(ChosenUpTo { .. })` | the same with `TAP rO` | 608.2d, 701.26a |
//! | `Destroy(ChosenUpTo { .. })` / `DestroyNoRegen` | the same with `DESTROY rO`; when a later line reads `Moved`, `MOVE_SET s0, #3, #1` | 608.2d, 701.8a, 608.2c |
//! | `Move(ChosenUpTo { .. }, d)` | `CHOOSE_OBJS`; `MOVE_SET s0, #zone, #cause` (one batch, each object to its owner's zone, CR 400.3); `s0` is recorded for a later `Moved` read | 608.2d, 400.3, 608.2c |
//!
//! `n = 255` is "any number" (`min` 0, `DONE` offered at once; choosing none
//! is legal). One pick list, never a yes-or-no first.
//!
//! `CHOOSE_OBJS` with a count word above the seat byte (gx-core
//! `exec::choice::objs`) asks the chooser for up to `n` battlefield permanents
//! that pass the set's filter, whoever controls them ("untap up to four
//! lands" may untap another player's land), and puts the picks in `s0`. The
//! chosen permanents untap together, one batch.
//!
//! Refusals: `engine:chosen up to in a mana ability`, `engine:chosen up to in
//! a batch` (a suspension would split the batch, D4), `engine:chosen up to
//! beside a set register` (the op always fills `s0`, so an earlier line that
//! names it refuses), `engine:chosen up to set` (not a plain battlefield set),
//! `compile:chosen up to player` (a chooser other than the controller),
//! `engine:chosen up to count` (`0`, or the reserved `254`), `engine:chosen up to
//! library order` (several cards to a library, no order choice).

use super::{Compiled, Text, dest, emit_choose_objs_word, filter_ref, guards, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::Destination;
use gx_ir::filter::{ChosenUpTo, Filter, ObjSet, PlayerRef, Relation, Zone};
use gx_prog::op::choose_objs;

/// Conjoins `state` (`Tapped`, or `Not(Tapped)`) onto `filter` unless already
/// present (CR 701.26, 608.2d: only tapped permanents can be untapped, only
/// untapped ones tapped). Shared with `choose_act::pick_filter`.
pub(super) fn with_state(filter: Filter, state: Filter) -> Filter {
    match filter {
        f if f == state => f,
        Filter::AllOf(v) if v.contains(&state) => Filter::AllOf(v),
        Filter::AllOf(mut v) => {
            v.push(state);
            Filter::AllOf(v)
        }
        other => Filter::AllOf(vec![other, state]),
    }
}

/// Emits the pick list of `x` (`CHOOSE_OBJS`, the picks in `s0`, CR 608.2d,
/// 609.3); `untap` offers only tapped permanents (CR 701.26b).
/// Shared by [`untap`], [`tap`], [`destroy`], [`move_to`] and `until::exile`.
pub(super) fn choose(
    x: &ChosenUpTo,
    untap: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:chosen up to in a mana ability".into());
    }
    if t.batched {
        return Err("engine:chosen up to in a batch".into());
    }
    if x.player != PlayerRef::You {
        return Err("compile:chosen up to player".into());
    }
    if x.n == 0 {
        return Err("engine:chosen up to count".into());
    }
    if !matches!(
        x.set,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        }
    ) {
        return Err("engine:chosen up to set".into());
    }
    // An untap keeps its set split (`guards`), as it always compiled; the other
    // verbs hand the set's own filter to the op.
    let set_filter = if untap {
        let zs = guards::set_filter_owner(&x.set)?;
        if !zs.excluded.is_empty() || !zs.guards.is_empty() || zs.owner.is_some() {
            return Err("engine:chosen up to set".into());
        }
        zs.filter
    } else {
        let ObjSet::Zone { filter, .. } = &x.set else {
            return Err("engine:chosen up to set".into());
        };
        filter.clone()
    };
    if sacrifice::free_set(t, "chosen up to")? != 0 {
        return Err("engine:chosen up to beside a set register".into());
    }
    // CR 701.26b, 608.2d: only tapped permanents can be untapped, so zero
    // tapped candidates resolve without posing a choice. Test-only wrong
    // compiles (docs/hld/16-scenarios.md, "Oracle faces"): offer untapped
    // permanents, only the chooser's own permanents, or one pick for any count.
    let base = if !untap || crate::toggle::on("chosen-up-to-offers-untapped") {
        set_filter
    } else {
        with_state(set_filter, Filter::Tapped)
    };
    let filter = if crate::toggle::on("chosen-up-to-yours-only") {
        Filter::AllOf(vec![base, Filter::Controller(Relation::You)])
    } else {
        base
    };
    let n = if crate::toggle::on("chosen-up-to-one") {
        1
    } else {
        x.n
    };
    let f = filter_ref(c, &filter, t)?;
    let seat = player(&x.player, t)?;
    let k = t.reg()?;
    let mask = t.reg()?;
    emit_choose_objs_word(k, &seat, 0, n, choose_objs::PLAIN, c, t);
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
    Ok(())
}

/// Runs `op` on each object of `s0` inside one batch.
fn batch_each(t: &mut Text<'_>, op: impl FnOnce(&str) -> String) -> Result<(), Refusal> {
    let o = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(op(&format!("r{o}")));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s0, #{end}");
    }
    Ok(())
}

/// Compiles `Untap(ChosenUpTo(x))` into `t` (CR 608.2d, 609.3, 701.26b).
pub(super) fn untap(x: &ChosenUpTo, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    choose(x, true, c, t)?;
    batch_each(t, |o| format!("UNTAP {o}"))
}

/// Compiles `Tap(ChosenUpTo(x))` into `t` (CR 608.2d, 701.26a).
pub(super) fn tap(x: &ChosenUpTo, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    choose(x, false, c, t)?;
    batch_each(t, |o| format!("TAP {o}"))
}

/// Compiles `Destroy(ChosenUpTo(x))` (`no_regen`: `DestroyNoRegen`) into `t`
/// (CR 608.2d, 701.8a, 608.2c).
pub(super) fn destroy(
    x: &ChosenUpTo,
    no_regen: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    choose(x, false, c, t)?;
    if !no_regen && t.this_way.read() {
        t.lines.push("MOVE_SET s0, #3, #1".into());
        sacrifice::record_this_way_reg(t, 0);
        return Ok(());
    }
    if no_regen {
        batch_each(t, sacrifice::destroy_no_regen)
    } else {
        batch_each(t, |o| format!("DESTROY {o}"))
    }
}

/// Compiles `Move(ChosenUpTo(x), d)` into `t`: one `MOVE_SET` of the picks,
/// each to its owner's zone (CR 608.2d, 400.3); `s0` then holds what moved,
/// for a later `Moved` read (CR 608.2c).
pub(super) fn move_to(
    x: &ChosenUpTo,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if matches!(d, Destination::LibraryTop | Destination::LibraryBottom) {
        if x.n != 1 {
            return Err("engine:chosen up to library order".into());
        }
        c.library = true;
    }
    let (zone, cause) = dest::set_zone(d)?;
    choose(x, false, c, t)?;
    let cause = u16::from(cause) | t.this_way.lki_flag();
    t.lines.push(format!("MOVE_SET s0, #{zone}, #{cause}"));
    // Test-only wrong compile: the moved set is emptied, so a count reads none.
    if crate::toggle::on("chosen-move-count-dropped") {
        t.lines.push("SET_OP s0, s0, #0".into());
    }
    sacrifice::record_this_way_reg(t, 0);
    super::linked::moved(0, zone, t)
}
