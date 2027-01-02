//! `gx-compile::routine::until`: "exile [an object] until this leaves the
//! battlefield" (CR 610.3, 610.3a, 610.3b, 610.3c).
//!
//! The IR states it as `Move(One(o), Exile)` at effect `k`, then
//! `ReturnAfter { objects: Moved(k), until }`, `until` the event "this leaves". The move compiles here,
//! all of it, because its guard comes first:
//!
//! ```text
//! BASE_PT rA, ctx.self, #2      ; whether the source is the object it was: dead once it left
//! ADD rA, rA, #1
//! JUMP_IF rA, #+2
//! JUMP #end                     ; CR 610.3a, 610.3b: it left, nothing moves
//! LOAD rT, o                    ; the moving copy (CR 608.2h)
//! COLLECT_NEXT sK               ; every card it becomes (CR 713.8c)
//! EXILE rT
//! TEST rA, #in-exile, rT        ; moved to exile (no target, or a
//! JUMP_IF_NOT rA, #end          ; replacement sent it elsewhere: no return)
//! DELAY #UNTIL_RETURN, #SELF, #once|ZoneMove|held(sK)
//! end:
//! ```
//!
//! `DELAY` holds what the exile moved (`gx-core::exec::delay`: one card is the record's named
//! object, the two of a melded permanent are a held set), so the record returns it when the source
//! moves (CR 610.3, 713.8c); the engine's routine [`ROUTINE`] puts it onto the battlefield
//! under its owner's control, together with the event's other returns
//! (`gx-core::control::trigger::until`, CR 610.3d). The `ReturnAfter` itself
//! then emits nothing ([`returned`]). A later instruction that reads what one exile moved ("you may
//! cast that card") reads the same set. `Move(EventGroup, Exile)` ("exile that creature
//! until this leaves" off a trigger's event) does the same for each object of the
//! event's group ([`exile_group`]), and `Move(Zone, Exile)` ("exile all ...") for each
//! object it moved ([`exile_all`]). Any other moved set, a batch, or a return that no exile
//! before it serves refuses `compile:return after`.
//!
//! Any other event (CR 610.3: "until an opponent becomes the monarch") is a trigger row of the card's
//! own, compiled as a delayed trigger's is (`layout::granted::returning`): the guard asks whether it
//! has happened since the ability triggered (`GET_TALLY` over `ctx.x`, CR 610.3b), and the record names that row and is `ONE_SHOT`
//! (`gx_prog::delayed`), so the engine returns the cards with no ability on the stack.
//!
//! The source test reads `BASE_PT`, which has no last-known fallback, so a
//! departed source (one that is phased out has not left, CR 702.26d) leaves its register dead (`ADD` keeps it dead and `JUMP_IF`
//! reads it as 0), as the scenario `until` words do.

use super::{Compiled, Text, m1p};
use crate::filter::Refusal;
use gx_ir::ability::{PlayerDeed, TriggerEvent};
use gx_ir::arith::WatchEdge;
use gx_ir::effect::{Body, Destination, Effect, Target, TargetBase, TargetKind};
use gx_ir::filter::{ChosenUpTo, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_prog::delayed;
use gx_prog::op::BASE_PT_HAS_NOT_LEFT;

/// The engine's "until" return routine (`gx-core::marks::routine::UNTIL_RETURN`).
pub const ROUTINE: u16 = 0x7F3C;
/// The engine's "until" return-to-hand routine (`gx-core::marks::routine::UNTIL_RETURN_HAND`).
pub const ROUTINE_HAND: u16 = 0x7F3F;
/// The engine's "until" phase-in, tapped (`gx-core::marks::routine::UNTIL_PHASE_IN_TAPPED`).
pub const ROUTINE_TAPPED: u16 = 0x7F51;
/// The delayed record's subject filter: the ability's own source
/// (`gx-view::trig_index::filter::SELF`).
pub const SELF: u16 = 8;
/// The delayed record's key: a `ZoneMove` (kind 0, `gx-state::event::
/// EventKind::ZoneMove`) of the subject, once (bit 7, CR 603.7b).
pub const KEY: u16 = 1 << 7;

/// The refusal of a return this compile cannot serve.
const REFUSED: &str = "compile:return after";

/// Bit `k` set: effect `k` is an exile a later `ReturnAfter { Moved(k), .. }`
/// returns; the return may sit in the same `May` as the
/// exile ("you may exile it until this leaves", `k` the `May`'s index).
pub(super) fn mask(b: &Body) -> u8 {
    let returns = |e: &Effect, at: Option<usize>| match e {
        Effect::ReturnAfter { objects, .. } => super::results::plain(objects)
            .filter(|r| at.is_none_or(|i| usize::from(r.k) == i))
            .map_or(0, |r| r.bit()),
        _ => 0,
    };
    b.effects.iter().enumerate().fold(0, |m, (i, e)| match e {
        Effect::May(steps) => steps.iter().fold(m, |m, s| m | returns(s, Some(i))),
        _ => m | returns(e, None),
    })
}

/// The event that returns what effect `k` of `b` exiles and has a row among the card's own; `None` for the
/// leaving of the source, which the engine hears by itself.
pub(crate) fn heard(b: &Body, k: usize) -> Option<TriggerEvent> {
    let until = (crate::walk::all(&b.effects).into_iter()).find_map(|e| match e {
        Effect::ReturnAfter { objects, until } => super::results::plain(objects)
            .filter(|r| usize::from(r.k) == k)
            .map(|_| &**until),
        _ => None,
    })?;
    // Test-only wrong compile (CR 610.3): every such exile ends as its source leaves.
    let own =
        *until != TriggerEvent::source_leaves() && !crate::toggle::on("until-monarch-as-source");
    own.then(|| until.clone())
}

/// The effects of `b` that a return names ([`mask`]) and another instruction reads too, by index.
pub(super) fn others(b: &Body) -> u8 {
    let returned = mask(b);
    if returned == 0 {
        return 0;
    }
    let mut rest = b.clone();
    let blank = |e: &mut Effect| {
        if matches!(e, Effect::ReturnAfter { .. }) {
            *e = Effect::May(Vec::new());
        }
    };
    for e in &mut rest.effects {
        match e {
            Effect::May(steps) => steps.iter_mut().for_each(blank),
            e => blank(e),
        }
    }
    super::asof::Plan::of(&rest).this_way().0 & returned
}

/// Refuses, on a face that reads "each card exiled with it" (CR 607.2a), an exile that writes no link:
/// until the source leaves, all are linked but the event's group.
fn linkable(s: &ObjSet, d: Destination, end: bool, t: &Text<'_>) -> Result<(), Refusal> {
    if !end && !is_group(s, d, end, t) {
        return Ok(());
    }
    super::linked::refuse_unlinked("an until")
}

/// Compiles the exile at effect `t.this_way.at` that a later return reads.
pub(super) fn exile(
    s: &ObjSet,
    d: Destination,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // M1P-17: the same exile and link, returned at the next end step.
    let end = t.this_way.ends();
    linkable(s, d, end, t)?;
    let refused = || {
        if end {
            m1p::delayed::refused()
        } else {
            REFUSED.into()
        }
    };
    if let Some(r) = exile_many(s, d, end, c, t) {
        return r;
    }
    let objs = exile_objs(s, d, &refused)?;
    if t.batched || (!end && not_returned(&objs, t)) {
        return Err(refused());
    }
    let resolved: Vec<String> = objs
        .iter()
        .map(|o| super::resolve_obj(*o, t))
        .collect::<Result<Vec<_>, _>>()?;
    // CR 603.7c, 608.2f: exiling several objects and returning them at the
    // next end step exiles them in one batch and makes one delayed trigger
    // holding the whole exiled set, not one per object.
    if end && resolved.len() > 1 && !crate::toggle::on("delayed-return-per-object") {
        return exile_held(&resolved, t);
    }
    let in_exile = super::filter_ref(c, &Filter::Zone(Zone::Exile), t)?;
    let a = t.reg()?;
    let m = if resolved.len() == 1 {
        Some(t.reg()?)
    } else {
        None
    };
    // Each record takes the set as it is made, so one register serves every object.
    let set = super::sacrifice::free_set_past_library(t, "exile")?;
    let kept = kept(!end && m.is_some(), set, t);
    let left = if end { None } else { guard(a, c, t)? };
    for o in resolved {
        let reg = match m {
            Some(r) => {
                t.lines.push(format!("LOAD r{r}, {o}"));
                format!("r{r}")
            }
            None => o,
        };
        t.lines.push(format!("COLLECT_NEXT s{set}"));
        t.lines.push(format!("EXILE {reg}"));
        if end && end_return(m, set, t)? {
            continue;
        }
        t.lines.push(format!("TEST r{a}, {in_exile}, {reg}"));
        let missing = t.pc();
        t.lines.push(String::new());
        record_after_test(end, m, set, t)?;
        if !end {
            super::linked::moved(set, super::linked::EXILE, t)?;
        }
        let next = t.pc();
        t.lines[missing] = format!("JUMP_IF_NOT r{a}, #{next}");
    }
    let after = t.pc();
    if let Some(at) = left {
        t.lines[at] = format!("JUMP #{after}");
    }
    if kept {
        super::sacrifice::record_this_way_reg(t, set);
    }
    t.this_way.returned |= 1u8.checked_shl(t.this_way.at as u32).unwrap_or(0);
    Ok(())
}

/// Whether the return is not for each of `objs`: the source, and a target of another zone than
/// the battlefield, which a card exiled from there goes back to (CR 610.3). One part of the card's
/// table names the row of an event that is not the source's leaving, so one object alone waits for it.
fn not_returned(objs: &[ObjRef], t: &Text<'_>) -> bool {
    let many = objs.len() > 1 && t.this_way.until().is_some();
    many || objs.iter().any(|o| match o {
        ObjRef::Source => true,
        ObjRef::Target(i) => !(t.targets.get(usize::from(*i))).is_some_and(from_battlefield),
        _ => false,
    })
}

/// Whether the target `x` is a permanent (CR 109.2, 610.3).
fn from_battlefield(x: &Target) -> bool {
    use TargetKind as K;
    match x.kind {
        K::Object(z) => z == Zone::Battlefield,
        K::GiftOnly(b)
        | K::KickedOnly(b)
        | K::UnkickedOnly(b)
        | K::UnpaidAltOnly(b)
        | K::PaidAltOnly(b)
        | K::UpTo(b, _) => b == TargetBase::Object(Zone::Battlefield),
        _ => false,
    }
}

/// Whether an instruction beside the return reads what the exile of the `one` object leaves in
/// `s{set}` (CR 608.2c), every card that a melded permanent became (CR 713.8c). The set is empty when
/// the source has left and nothing is exiled.
fn kept(one: bool, set: u8, t: &mut Text<'_>) -> bool {
    let read = one && t.this_way.read_beside_return();
    if read {
        t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    }
    read
}

/// The exile of a chosen, an event's or a filter's set, whichever `s` is.
fn exile_many(
    s: &ObjSet,
    d: Destination,
    end: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    Some(match s {
        ObjSet::ChosenUpTo(x) if d == Destination::Exile && !end => exile_chosen(x, c, t),
        // CR 610.3, 610.3b: the card a pick chose is exiled until the source leaves; a card
        // from a hand returns to its owner's hand, a permanent to the battlefield.
        ObjSet::Moved(k) | ObjSet::MovedWhere(k, _) if d == Destination::Exile && !end => {
            let f = match s {
                ObjSet::MovedWhere(_, f) => f.as_ref(),
                _ => &Filter::Any,
            };
            exile_picked(*k, f, c, t)
        }
        _ if is_group(s, d, end, t) => exile_group(c, t),
        _ if is_zone(s, d, t) && end => exile_zone(s, c, t),
        _ if is_zone(s, d, t) => exile_all(s, c, t),
        _ => return None,
    })
}

/// The guard of an exile until an event that has happened already (CR 610.3a, 610.3b), `a` a free
/// register: the line of the jump over the exile, for the caller to fill.
fn guard(a: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<Option<usize>, Refusal> {
    // Test-only wrong compile: the exile ignores that the event has happened.
    if crate::toggle::on("until-exile-unguarded") {
        return Ok(None);
    }
    let goes = match t.this_way.until() {
        None => {
            t.lines
                .push(format!("BASE_PT r{a}, ctx.self, #{BASE_PT_HAS_NOT_LEFT}"));
            t.lines.push(format!("ADD r{a}, r{a}, #1"));
            "JUMP_IF"
        }
        // `ctx.x` is the count as the ability triggered: a spell or an activated ability keeps none.
        Some(TriggerEvent::Does(
            PlayerDeed::BecomesMonarch,
            PlayerSet::Opponents(PlayerRef::You),
        )) if t.trigger => {
            let id = m1p::history::watch(WatchEdge::OpponentCrowned, &Filter::Any, c, t)?;
            c.tally.unbounded(id);
            // Test-only wrong compile (CR 610.3b): an event before the ability triggered counts too.
            let any_time = crate::toggle::on("until-monarch-any-time");
            let before = if any_time { "#0" } else { "ctx.x" };
            t.lines
                .push(format!("GET_TALLY r{a}, ctx.controller, #{id}"));
            t.lines.push(format!("LT r{a}, {before}, r{a}"));
            "JUMP_IF_NOT"
        }
        Some(_) => return Err(REFUSED.into()),
    };
    let at = t.pc();
    t.lines.push(format!("{goes} r{a}, #{}", at + 2));
    t.lines.push(String::new());
    Ok(Some(at + 1))
}

/// Has the next batch, the exile of one object, leave every card the object becomes in the set
/// register returned: a melded permanent becomes two (CR 713.8c), of which the object's own register
/// follows one. Never `s0` or `s1`, which a search, a choice or a look in between writes.
pub(super) fn collect(t: &mut Text<'_>) -> Result<u8, Refusal> {
    let set = super::sacrifice::free_set_past_library(t, "exile")?;
    t.lines.push(format!("COLLECT_NEXT s{set}"));
    Ok(set)
}

/// The return record of `routine` that holds every object in `s{reg}` (CR 610.3, 610.3d): one for
/// the whole set, whatever its size. An event that is not the leaving of the source has a row among
/// the card's own, whose op puts onto the battlefield and nowhere else.
fn hold(reg: u8, routine: u16, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.this_way.until().is_some() {
        if routine != ROUTINE {
            return Err(REFUSED.into());
        }
        let part = crate::effects::next_part(t)?;
        let filter = delayed::PROGRAM | delayed::ONE_SHOT;
        let key = delayed::key(false, false, true) | delayed::held(reg);
        t.lines.push(format!("DELAY #{part}, #{filter}, #{key}"));
        return Ok(());
    }
    let key = m1p::delayed::held(KEY, reg);
    t.lines.push(format!("DELAY #{routine}, #{SELF}, #{key}"));
    Ok(())
}

/// The delayed return of an exile at the next end step, made whether or not the
/// object reached exile (CR 603.7a: it may be gone already; the return's routine
/// checks the zone when it triggers, CR 603.7c, 400.7). `false` when a test-only
/// wrong compile asks for the return only after the exile took.
fn end_return(m: Option<u8>, set: u8, t: &mut Text<'_>) -> Result<bool, Refusal> {
    if crate::toggle::on("delayed-return-needs-exile") {
        return Ok(false);
    }
    m1p::delayed::record(m.ok_or_else(m1p::delayed::refused)?, set, t);
    Ok(true)
}

/// The return record after the test that the object reached exile: the next-end-step
/// delayed return (M1P-17) or the "until this leaves" one.
fn record_after_test(end: bool, m: Option<u8>, set: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    if end {
        m1p::delayed::record(m.ok_or_else(m1p::delayed::refused)?, set, t);
    } else if !crate::toggle::on("until-return-dropped") {
        // Test-only wrong compile: the exile is never undone.
        hold(set, ROUTINE, t)?;
    }
    Ok(())
}

/// Whether the exile is `Move(EventGroup, Exile)` off an event that is not a batch,
/// returned when the source leaves.
fn is_group(s: &ObjSet, d: Destination, end: bool, t: &Text<'_>) -> bool {
    matches!(s, ObjSet::EventGroup) && d == Destination::Exile && !end && !t.batched
}

/// Compiles `Move(EventGroup, Exile)` that a later `ReturnAfter` reads ("exile
/// that creature until this leaves", CR 610.3a): the guard of [`exile`], then
/// for each object of the trigger event's group the `EXILE`, the test that it
/// reached exile and the return record (one object at a time, so a
/// replacement that sends one elsewhere drops only that one, CR 614.1a).
fn exile_group(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let a = t.reg()?;
    let in_exile = super::filter_ref(c, &Filter::Zone(Zone::Exile), t)?;
    let left = guard(a, c, t)?;
    let o = t.reg()?;
    let group = super::event_group_filter_ref(c);
    let head = t.pc();
    t.lines.push(String::new());
    let set = collect(t)?;
    t.lines.push(format!("EXILE r{o}"));
    t.lines.push(format!("TEST r{a}, {in_exile}, r{o}"));
    let missing = t.pc();
    t.lines.push(String::new());
    // Test-only wrong compile: the exile is never undone.
    if !crate::toggle::on("until-return-dropped") {
        hold(set, ROUTINE, t)?;
    }
    let next = t.pc();
    t.lines[missing] = format!("JUMP_IF_NOT r{a}, #{next}");
    t.lines.push(format!("NEXT #{head}"));
    let done = t.pc();
    t.lines[head] = format!("FOR_EACH_OBJ r{o}, {group}, #{done}");
    if let Some(at) = left {
        t.lines[at] = format!("JUMP #{done}");
    }
    t.this_way.returned |= 1u8.checked_shl(t.this_way.at as u32).unwrap_or(0);
    Ok(())
}

/// Compiles `Move(ChosenUpTo(x), Exile)` that a later `ReturnAfter` reads
/// (CR 610.3a, 608.2d): when the source has left nothing is chosen or exiled;
/// else one pick list, one `MOVE_SET` to exile (`s0` keeps what moved, CR
/// 608.2c), and one return record that holds them.
fn exile_chosen(x: &ChosenUpTo, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() || t.batched {
        return Err(REFUSED.into());
    }
    let a = t.reg()?;
    let left = guard(a, c, t)?;
    super::chosen::choose(x, false, c, t)?;
    t.lines.push("MOVE_SET s0, #5, #3".into());
    super::sacrifice::record_this_way_reg(t, 0);
    // Test-only wrong compile: the exile is never undone.
    if !crate::toggle::on("until-return-dropped") {
        hold(0, ROUTINE, t)?;
    }
    super::linked::moved(0, 5, t)?;
    let after = t.pc();
    if let Some(at) = left {
        t.lines[at] = format!("JUMP #{after}");
    }
    t.this_way.returned |= 1u8.checked_shl(t.this_way.at as u32).unwrap_or(0);
    Ok(())
}

/// Compiles `Move(Moved(k), Exile)` after a pick (`Selected(r)`), a later `ReturnAfter`
/// reading it (CR 610.3, 610.3b): when the source has left nothing is exiled; else the picked
/// cards that are still in a hand go to exile with a return to hand, and the others with a
/// return to the battlefield.
fn exile_picked(k: u8, f: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() || t.batched {
        return Err(REFUSED.into());
    }
    let a = t.reg()?;
    let left = guard(a, c, t)?;
    let hand = super::sacrifice::free_set(t, "until")?;
    t.lines.push(format!("SET_OP s{hand}, s{hand}, #0"));
    let only = |extra: Filter| match f {
        Filter::Any => extra,
        f => Filter::AllOf(vec![f.clone(), extra]),
    };
    super::mill_this_way::each_moved(k, &only(Filter::Zone(Zone::Hand)), false, c, t, |o| {
        format!("SET_ADD s{hand}, {o}, #0")
    })?;
    let rest = super::sacrifice::free_set(t, "until")?;
    t.lines.push(format!("SET_OP s{rest}, s{rest}, #0"));
    super::mill_this_way::each_moved(
        k,
        &only(Filter::Not(Box::new(Filter::Zone(Zone::Hand)))),
        false,
        c,
        t,
        |o| format!("SET_ADD s{rest}, {o}, #0"),
    )?;
    t.lines.push(format!("MOVE_SET s{hand}, #5, #3"));
    super::linked::moved(hand, super::linked::EXILE, t)?;
    if !crate::toggle::on("until-return-dropped") {
        let to = if crate::toggle::on("until-picked-returns-battlefield") {
            ROUTINE
        } else {
            ROUTINE_HAND
        };
        hold(hand, to, t)?;
    }
    t.lines.push(format!("MOVE_SET s{rest}, #5, #3"));
    super::linked::moved(rest, super::linked::EXILE, t)?;
    if !crate::toggle::on("until-return-dropped") {
        hold(rest, ROUTINE, t)?;
    }
    let after = t.pc();
    if let Some(at) = left {
        t.lines[at] = format!("JUMP #{after}");
    }
    t.this_way.returned |= 1u8.checked_shl(t.this_way.at as u32).unwrap_or(0);
    Ok(())
}

/// Compiles `Move(Zone, Exile)` that a later `ReturnAfter` reads ("exile all artifacts your
/// opponents control until this leaves", CR 610.3, 610.3a): nothing when the source has left,
/// else one `MOVE_SET` of all the filter matches (CR 608.2f), then the return record that holds
/// the ones that reached exile. A set from another zone refuses.
fn exile_all(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // CR 610.3: each goes back to the zone it left, and the return of a set is to the battlefield.
    if !matches!(
        s,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            ..
        }
    ) {
        return Err(REFUSED.into());
    }
    let a = t.reg()?;
    let left = guard(a, c, t)?;
    let reg = super::sacrifice::free_set(t, "until")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    super::mill_this_way::collect_into(s, reg, c, t)?;
    t.lines.push(format!("MOVE_SET s{reg}, #5, #3"));
    super::sacrifice::record_this_way_reg(t, reg);
    // Test-only wrong compile: the exile is never undone.
    if !crate::toggle::on("until-return-dropped") {
        hold(reg, ROUTINE, t)?;
    }
    super::linked::moved(reg, 5, t)?;
    let after = t.pc();
    if let Some(at) = left {
        t.lines[at] = format!("JUMP #{after}");
    }
    t.this_way.returned |= 1u8.checked_shl(t.this_way.at as u32).unwrap_or(0);
    Ok(())
}

/// Compiles `PhaseOutUntilLeaves` (CR 610.4): nothing when the source has left already (CR 610.4b,
/// 610.4c), else one batch of `PHASE_OUT` over the set, then the one record that holds it. The record's
/// return phases in what is phased out (`gx-core::control::trigger::until`), all at once (CR 610.4d).
pub(super) fn phase_out(
    s: &ObjSet,
    tapped: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched || !t.bound.is_empty() {
        return Err("compile:phase out until in a batch or loop".into());
    }
    let a = t.reg()?;
    let left = guard(a, c, t)?;
    let reg = if let ObjSet::Affected(k) = s {
        super::affected::reg(*k, c, t)?
    } else {
        let reg = super::sacrifice::free_set_past_library(t, "until")?;
        t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
        super::mill_this_way::collect_into(s, reg, c, t)?;
        reg
    };
    super::mill_this_way::each_in(reg, None, true, c, t, |o, lines| {
        lines.push(format!("PHASE_OUT {o}"));
    })?;
    // Test-only wrong compile: they phase in at their controller's untap step instead.
    if !crate::toggle::on("until-return-dropped") {
        hold(reg, if tapped { ROUTINE_TAPPED } else { ROUTINE }, t)?;
    }
    let after = t.pc();
    if let Some(at) = left {
        t.lines[at] = format!("JUMP #{after}");
    }
    Ok(())
}

/// Compiles `ChooseCards` from a hand to exile that a later `ReturnAfter`
/// returns to its owner's hand when the source leaves (CR 610.3, 610.3a,
/// 610.3b): skipped if the source has already left, else chooses and exiles
/// via `put_from_hand::cards` (leaving the exiled cards in `s0`) and makes
/// one `ROUTINE_HAND` return record that holds them.
pub(super) fn exile_hand_cards(
    x: &gx_ir::effect::ChooseCards,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability()
        || t.batched
        || x.to != Some(Destination::Exile)
        || !matches!(
            x.set,
            ObjSet::Zone {
                zone: Zone::Hand,
                ..
            }
        )
    {
        return Err(REFUSED.into());
    }
    let a = t.reg()?;
    let left = guard(a, c, t)?;
    super::put_from_hand::cards(x, c, t)?;
    if !crate::toggle::on("until-return-dropped") {
        hold(0, ROUTINE_HAND, t)?;
    }
    let after = t.pc();
    if let Some(at) = left {
        t.lines[at] = format!("JUMP #{after}");
    }
    t.this_way.returned |= 1u8.checked_shl(t.this_way.at as u32).unwrap_or(0);
    Ok(())
}

/// If `t.this_way.returns()` and `e` is a sentinel union batch
/// (`If { cond: OnEvent(All([])), then, otherwise: [] }`) whose arms are all
/// `Move(One(o), Exile)`, compiles it as a guarded multi-object until-exile
/// (CR 610.3a) and returns `Some(Ok(()))`.
pub(super) fn try_exile_batch(
    e: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    if !t.this_way.returns() {
        return None;
    }
    let Effect::If {
        cond: gx_ir::flow::Cond::OnEvent(inner),
        then,
        otherwise,
    } = e
    else {
        return None;
    };
    if !otherwise.is_empty() || !matches!(inner.as_ref(), gx_ir::flow::Cond::All(v) if v.is_empty())
    {
        return None;
    }
    let mut union = Vec::with_capacity(then.len());
    for arm in then {
        let Effect::Move(ObjSet::One(o), Destination::Exile) = arm else {
            return Some(Err(REFUSED.into()));
        };
        union.push(ObjSet::One(*o));
    }
    Some(exile(&ObjSet::Union(union), Destination::Exile, c, t))
}

/// `ReturnAfter` of `objects`: nothing more when [`exile`] compiled
/// the move it names; a refusal otherwise.
pub(super) fn returned(objects: &ObjSet, t: &Text<'_>) -> Result<(), Refusal> {
    if let Some(r) = super::results::plain(objects)
        && t.this_way.returned & r.bit() != 0
    {
        return Ok(());
    }
    Err(REFUSED.into())
}

/// The exile of several objects in one batch and the one delayed return that
/// holds them all (CR 603.7c, 608.2f): `resolved` are the object operands.
fn exile_held(resolved: &[String], t: &mut Text<'_>) -> Result<(), Refusal> {
    let reg = super::sacrifice::free_set(t, "delay")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    for o in resolved {
        t.lines.push(format!("SET_ADD s{reg}, {o}, #0"));
    }
    m1p::delayed::exile_held(reg, t)
}

/// Whether the exile is `Move(Zone, Exile)`: every object the filter matches.
fn is_zone(s: &ObjSet, d: Destination, t: &Text<'_>) -> bool {
    !t.batched && d == Destination::Exile && matches!(s, ObjSet::Zone { .. })
}

/// CR 603.7c, 608.2f: exiling a zone set and returning it at the next end step
/// collects the matching permanents, exiles them in one batch, and makes one
/// held delayed return over the exiled set.
fn exile_zone(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let reg = super::sacrifice::free_set(t, "delay")?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    let mark = t.next;
    super::mill_this_way::collect_into(s, reg, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    if crate::toggle::on("zone-return-next-end-dropped") {
        t.lines.push(format!("MOVE_SET s{reg}, #5, #3"));
        t.this_way.returned |= 1u8.checked_shl(t.this_way.at as u32).unwrap_or(0);
        return Ok(());
    }
    m1p::delayed::exile_held(reg, t)
}

/// The objects an exile of `s` names: one, or a union of single objects.
fn exile_objs(
    s: &ObjSet,
    d: Destination,
    refused: &dyn Fn() -> Refusal,
) -> Result<Vec<ObjRef>, Refusal> {
    match (s, d) {
        (ObjSet::One(o), Destination::Exile) => Ok(vec![*o]),
        (ObjSet::Union(xs), Destination::Exile) if !xs.is_empty() => xs
            .iter()
            .map(|x| match x {
                ObjSet::One(o) => Ok(*o),
                _ => Err(refused()),
            })
            .collect(),
        // CR 601.2c: a run word's picks are exiled only as a gathered set (`word`).
        (ObjSet::RunWord, Destination::Exile) => Err("compile:one object as a set".into()),
        _ => Err(refused()),
    }
}
