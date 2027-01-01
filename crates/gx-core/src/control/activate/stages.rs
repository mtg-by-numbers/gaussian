//! `gx-core::control::activate` stages: the cost total, the proposal, a mana ability's effect and the commit (moved verbatim from `activate.rs`, which calls them from `run`, to keep it under its cap).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_prog::spell::Ability;
use gx_prog::spell_legs;
use gx_state::event::emit::close_mark_logged;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FramePriority;
use gx_view::derive::Program;

use super::potential::each::{Counted, counted};
use super::{
    CURSOR, MARK, MAX_MANA_OPS, PART, PLAN, X_AT, costs, flex, identity, mana_trigger, marked,
    stage, targets, xcost,
};
use crate::control::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::exec::{Context, Exec, ExecError, Routine, Work};

/// 602.2b, 601.2f: the cost into the plan, then the mana window (601.2g)
/// for a non-mana ability whose total has mana in it, `{0}` too, whatever is in the pool,
/// else straight to pay ([`windowed`]). The total is locked here (601.2f): an
/// activation that costs less per permanent counts them now, once
/// ([`costs::reduce`], 118.7).
pub(super) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Flow, StepError> {
    let target = targets::priced::chosen(cx, f, ab);
    let mut cost = costs::reduce::locked(cx, seat, slot, ab, target)?;
    if flex::any(ab) {
        flex::total(cx, f, ab, &mut cost);
    }
    if xcost::count(ab) > 0 {
        xcost::total(cx, f, ab, &mut cost);
    }
    if ab.floor_cut() != 0 {
        let x = xcost::announced(cx, f);
        costs::reduce::refloor(&xcost::kept_at(ab, x), &mut cost);
    }
    if cost != [0; 8] {
        cx.set(f.at as usize + PLAN, 8, u64::from_le_bytes(cost))?;
    } else {
        debug_assert_eq!(cx.read(f.at as usize + PLAN, 8), 0);
    }
    // CR 107.3a: for so many as the X that was said.
    if let Some(n) = xcost::at_costs(cx, f, ab, |_, ab| helps(ab)) {
        crate::control::cast::total::set_help(cx, f, n)?;
    }
    // CR 702.177b: a mana ability has begun, though it has no place on the stack. One announced without an undo
    // mark counts as it takes it ([`super::room::mark`]), so that all of it is taken back together.
    if ab.mana && (super::planned(cx, f) || marked(cx, f)) {
        let b = cx.batch()?;
        exhaust_tally(cx, (b, seat), ab)?;
    }
    // CR 605.3a: a mana ability begun with priority, or let in by a window,
    // that the pool does not pay has a window of its own ([`super::afford::fed`]).
    let pays = cost != [0; 8] || (!ab.mana && zero_mana(cx.env.derive.prog, ab));
    let next = if (!ab.mana && windowed(cx, (f, seat), pays)?)
        || (ab.mana && super::afford::fed::opens(cx, f, seat, ab)?)
        || (ab.mana
            && cost != [0; 8]
            // The plan of a search knows what pays: its step asks no search of its own.
            && !super::planned(cx, f)
            && crate::control::pay::finish::waits(cx, f, seat)?)
    {
        stage::MANA
    } else {
        stage::PAY
    };
    cx.set_pc(f.at, next).map(|()| Flow::Continue)
}

/// How many generic mana of the cost of `ab` permanents may be tapped for ([`spell_legs::HELPED`], CR
/// 701.67a, 701.67b).
pub(super) fn helps(ab: &Ability<'_>) -> Option<u8> {
    let n = ab.costs.iter().map(crate::control::cast::convoke::helped);
    n.max().filter(|&n| n != 0)
}

/// Whether the cost of `ab`, whose total came to no mana, still has a mana payment, of
/// `{0}` (CR 118.5, 601.2g, 602.2b): a mana cost a reduction or an X of 0 brought to
/// it, or an ability of a permanent that has no other cost, so `{0}` is the one it
/// shows before the colon (CR 602.1a). `{0}` beside other parts looks the same in the ability as
/// those parts alone: there the program says what the card prints. A cost that is the
/// mana cost of its source is one, whatever it comes to (CR 118.6).
fn zero_mana(prog: &dyn Program, ab: &Ability<'_>) -> bool {
    // The wrong engine (scoped point `ZeroCostSkipsActivationWindow`) reads the total only.
    if gx_state::mutant::on("zero-cost-skips-activation-window") {
        return false;
    }
    ab.cost != [0; 8]
        || ab.priced() & gx_prog::spell::priced::HAD_MANA != 0
        || xcost::count(ab) > 0
        || (!ab.tap && ab.zone == 0 && ab.costs.iter().all(|l| costs::no_payment(l.kind)))
        // Engine point (wrong): `{0}` beside other parts of the cost is no payment.
        || !gx_state::mutant::on("zero-mana-beside-parts-skips-window")
            && (prog.prints_zero_mana(ab.effect.routine)
                || ab.costs.iter().any(|l| l.kind == spell_legs::MANA_COST_OF_SOURCE))
}

/// Whether the non-mana ability in frame `f`, whose total has mana in it when
/// `mana`, goes to the mana window: exactly then (CR 602.2b, 601.2g), whatever is
/// in the pool. Automatic payment answers for the payer, so a pool that pays skips
/// the window then, as it does for a cost paid while something resolves.
fn windowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, seat): (FrameRef, u8),
    mana: bool,
) -> Result<bool, StepError> {
    if !mana {
        return Ok(false);
    }
    let resolving = cx.read(f.at as usize + super::FLAGS, 1) as u8 & super::flag::COST_ONLY != 0;
    // The wrong engine (scoped point `PoolSkipsActivationWindow`) asks the pool.
    let asks = resolving
        || crate::control::cast::autopay::autopay_on(cx.g)
        || gx_state::mutant::on("pool-skips-activation-window");
    if !asks {
        return Ok(true);
    }
    // The question is about a payment that stands at its window.
    cx.set_pc(f.at, stage::MANA)?;
    let f = cx.frame(f.at).unwrap_or(f);
    Ok(!crate::control::pay::pool_pays(cx, f, seat)?)
}

/// 602.2a: the ability becomes a stack object on the lowest free slot,
/// controlled by the activator, naming its source and its routine.
pub(super) fn propose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    src: ObjRef,
    ab: &Ability<'_>,
) -> Result<ObjRef, StepError> {
    let slot = {
        let r = cx.g.regions();
        gx_state::free_scan::first_set_from(r.free, 0, r.slots.len())
    };
    let slot = slot.ok_or(StepError::NoSlot)?;
    let b = cx.batch()?;
    let obj = ObjRef {
        slot: slot as u16,
        incarnation: 0,
    };
    let ev = Event::new(K::PushAbility, b)
        .with_seat(identity::stack_controller(cx.g, seat, src))
        .with_a(obj.to_u32())
        .with_b(src.to_u32())
        .with_c(u32::from(ab.effect.routine))
        // CR 602.2, 603.4: an activated ability, so Resolve skips the
        // trigger-only intervening-"if" recheck.
        .with_flags(gx_state::event::push_ability::ACTIVATED_FLAG);
    let obj = cx.emit_with(&ev, &[])?;
    save_defender(cx, b, src, obj)?;
    // CR 607.5, 607.5a: no choice was made for an ability a copy effect gave, and nothing its source
    // exiled before is linked to it.
    let may = cx.env.derive.prog.rare() & gx_prog::rare::LINKED != 0;
    let made = crate::chosen::made_unlinked(cx.g, src.to_u32(), may, || ab.is_linked());
    if let Some(effect) = made {
        cx.emit_with(&crate::chosen::unlinked_row(obj.to_u32(), effect, b), &[])?;
    }
    yard_tally(cx, b, seat, src)?;
    activated(cx, b, seat, src)?;
    loyalty_tally(cx, (b, seat), ab)?;
    exhaust_tally(cx, (b, seat), ab)?;
    // CR 702.49b: a hand ability that leaves its card in the hand shows it.
    super::hand::reveal_source(cx, src, ab)?;
    Ok(obj)
}

/// CR 508.5: an ability activated by an attacking creature keeps its defending
/// player on the stack object (`ATTACKED_SEAT`), for when the creature has left
/// combat by the time the ability asks.
fn save_defender<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    batch: u16,
    src: ObjRef,
    obj: ObjRef,
) -> Result<(), StepError> {
    let attacking =
        cx.g.regions()
            .slots
            .get(usize::from(src.slot))
            .is_some_and(|s| s.status & gx_state::zone::status::ATTACKING != 0);
    // Wrong engine (point `activation-saves-no-defender`): nothing is kept.
    if !attacking || gx_state::mutant::on("activation-saves-no-defender") {
        return Ok(());
    }
    let (o, q) = (src.to_u32(), obj.to_u32());
    let seat = crate::control::combat::defended::defending_player(cx.g, o, q);
    if seat == gx_prog::filter::NO_DEFENDING {
        return Ok(());
    }
    let mark = Event::new(K::Designate, batch)
        .with_a(obj.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(u32::from(gx_state::facts::id::ATTACKED_SEAT) | (u32::from(seat) + 1) << 8);
    cx.emit_with(&mark, &[])?;
    Ok(())
}

/// CR 602.2, 500.4: an ability of a card in a graveyard, put on the stack, is
/// counted for its activator this turn (`ACTIVATED_FROM_YARD`), for a program
/// that reads it. The source is still where it was: its costs are paid after.
fn yard_tally<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    batch: u16,
    seat: u8,
    src: ObjRef,
) -> Result<(), StepError> {
    use gx_prog::spell::tally::ACTIVATED_FROM_YARD;
    if cx.env.derive.prog.tally_reads() & (1 << ACTIVATED_FROM_YARD) == 0 {
        return Ok(());
    }
    let r = cx.g.regions();
    let in_yard = r
        .slots
        .get(usize::from(src.slot))
        .is_some_and(|s| gx_state::zone::kind(s.zone, r.n) == gx_state::zone::ZoneKind::Graveyard);
    // Wrong engine (point `yard-activation-untallied`): never counted.
    if !in_yard || gx_state::mutant::on("yard-activation-untallied") {
        return Ok(());
    }
    let ev = Event::new(K::Tally, batch)
        .with_seat(seat)
        .with_c(u32::from(ACTIVATED_FROM_YARD) | 1 << 8);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// CR 700.10, 602.2: an ability of a permanent put on the stack is counted for
/// its activator (`ACTIVATIONS`) and sets the permanent's activated-this-turn
/// bit, for a program that reads either. The bit is the permanent's own, so it
/// stays when it loses the ability or its activator leaves the game.
fn activated<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    batch: u16,
    seat: u8,
    src: ObjRef,
) -> Result<(), StepError> {
    use gx_prog::spell::tally::ACTIVATIONS;
    if cx.env.derive.prog.tally_reads() & (1 << ACTIVATIONS) == 0 {
        return Ok(());
    }
    let r = cx.g.regions();
    let on_battlefield = r.slots.get(usize::from(src.slot)).is_some_and(|s| {
        gx_state::zone::kind(s.zone, r.n) == gx_state::zone::ZoneKind::Battlefield
    });
    // Wrong engine (point `activation-bit-unset`): the permanent is not marked.
    if !on_battlefield || gx_state::mutant::on("activation-bit-unset") {
        return Ok(());
    }
    let tally = Event::new(K::Tally, batch)
        .with_seat(seat)
        .with_c(u32::from(ACTIVATIONS) | 1 << 8);
    cx.emit_with(&tally, &[])?;
    let mark = Event::new(K::Designate, batch)
        .with_a(src.to_u32())
        .with_seat(gx_state::event::SEAT_NONE)
        .with_c(u32::from(gx_state::facts::id::ACTIVATED_THIS_TURN) | 1 << 8);
    cx.emit_with(&mark, &[])?;
    Ok(())
}

/// CR 606.2, 602.2a: a loyalty ability put on the stack is counted for its activator, for a program that
/// watches them (`edge::LOYALTY_ACTIVATED`).
fn loyalty_tally<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (batch, seat): (u16, u8),
    ab: &Ability<'_>,
) -> Result<(), StepError> {
    use gx_prog::spell::tally::edge::LOYALTY_ACTIVATED;
    let Some(k) = watch_of(cx, LOYALTY_ACTIVATED) else {
        return Ok(());
    };
    let loyalty = |l: &gx_prog::spell::Leg| l.part().does == gx_prog::part::Does::Loyalty;
    // Engine point (CR 606.2): wrong, any activated ability is a loyalty ability.
    if !ab.costs.iter().any(loyalty) && !gx_state::mutant::on("any-ability-is-a-loyalty-ability") {
        return Ok(());
    }
    count_watch(cx, (batch, seat), k)
}

/// CR 702.177b: an exhaust ability `seat` has begun to activate is counted for them, for a program that watches
/// them (`edge::EXHAUST_BEGUN`).
#[inline]
pub(super) fn exhaust_tally<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (batch, seat): (u16, u8),
    ab: &Ability<'_>,
) -> Result<(), StepError> {
    use gx_prog::spell::{ability_sort::EXHAUST, tally::edge::EXHAUST_BEGUN};
    let Some(k) = watch_of(cx, EXHAUST_BEGUN) else {
        return Ok(());
    };
    // Engine points (CR 702.177b): wrong, none is counted, or a mana ability is no exhaust ability begun.
    if gx_state::mutant::on("exhaust-begun-uncounted")
        || cx.env.derive.prog.ability_sort(ab.effect.routine) != EXHAUST
        || ab.mana && gx_state::mutant::on("exhaust-mana-ability-uncounted")
    {
        return Ok(());
    }
    count_watch(cx, (batch, seat), k)
}

/// Whether what is there to pay for `ab` may be less once it is begun: an exhaust ability with a mana cost, in a
/// game with a rule that lets spent ones be activated (CR 702.177b, `loyalty::EXHAUST_UNUSED`).
#[inline]
pub(super) fn ends_a_freedom<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
) -> bool {
    use gx_prog::spell::{ability_sort::EXHAUST, tally::edge::EXHAUST_BEGUN};
    let prog = cx.env.derive.prog;
    prog.has_loyalty_grants()
        && ab.cost != [0; 8]
        && prog.ability_sort(ab.effect.routine) == EXHAUST
        && watch_of(cx, EXHAUST_BEGUN).is_some()
}

/// The place of the program's watch of `edge`, if it has one.
fn watch_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    edge: u8,
) -> Option<usize> {
    let watches = cx.env.derive.prog.history_watches();
    watches.iter().position(|w| w.edge == edge)
}

/// Counts one more of the watch at place `k` for `seat`.
fn count_watch<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (batch, seat): (u16, u8),
    k: usize,
) -> Result<(), StepError> {
    use gx_prog::spell::tally::WATCH_FROM;
    let ev = Event::new(K::Tally, batch)
        .with_seat(seat)
        .with_c((u32::from(WATCH_FROM) + k as u32) | (1 << 8));
    cx.emit_with(&ev, &[]).map(|_| ())
}

/// 605.3b: a mana ability's effect runs in the frame, from the op in
/// `cursor` past the `part` batches it emitted; then the frame pops and,
/// activated with priority, the pass counter resets (D17).
pub(super) fn effect<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    src: ObjRef,
    ab: &Ability<'_>,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    // The op's pc in `cursor` and its batch count in `part`, one byte each:
    // a mana routine is at most 255 ops (`MAX_MANA_OPS`), a suspension past
    // 255 batches is refused (W4B-13).
    let (pc, iter) = (cx.read(at + CURSOR, 1) as u16, cx.read(at + PART, 1) as u16);
    if ab.effect.ops.len() > MAX_MANA_OPS {
        return Err(StepError::Exec(0));
    }
    // CR 106.12a: the pool before the routine runs is what its mana is
    // measured against, for the "tapped for mana" triggers below; with none
    // in the program `tap_for_mana` does nothing, so neither is read.
    let asked = gx_prog::rare::MANA_TRIGGER | gx_prog::rare::ACTIVATED;
    let heard = ab.tap && cx.env.derive.prog.rare() & asked != 0;
    let pool = heard.then(|| crate::mana::pool(cx.g, seat));
    // `ctx.active` is the active seat (CR 102.1), not the priority holder.
    let active = crate::control::step::active(cx.g);
    if ab.effect.routine == crate::control::special::end_effect::COST_KEY_END_EFFECT {
        crate::control::special::end_effect::end(cx, (seat, src))?;
        return finish(cx, f, seat, src);
    }
    let ctx = context(cx, at, (seat, active, src));
    let rt = Routine {
        ops: ab.effect.ops,
        consts: ab.effect.consts,
    };
    let source_snow = cx.read(at + super::FLAGS, 1) as u8 & super::flag::SOURCE_SNOW != 0;
    let source_from = cx.read(at + super::ROW, 1) as u8;
    let (answer, earlier) = resumed(cx, at)?;
    let more = units_left(cx, at, ab, pc);
    let env = &mut *cx.env;
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut *env.staged,
            payload: &mut *env.staging,
            derive: gx_view::derive::PullCx {
                prog: env.derive.prog,
                work: gx_view::derive::Work::work(&mut env.derive.work),
            },
        },
    );
    ex.pc = pc;
    ex.iter = iter;
    // The answer to the option this run goes on from, if it stopped for one.
    for (reg, v) in answer.into_iter().chain(more) {
        ex.set(gx_prog::op::Arg::Reg(reg), v);
    }
    ex.source_snow = Some(source_snow);
    ex.source_from = Some(source_from);
    // CR 605.3b: a mana ability never uses the stack (`stack_obj == 0`), so
    // carry its routine id explicitly for `DELAY`, `REFLEX`, `ADD_EFFECT` and
    // `SHIELD` (CR 603.7, 611.2).
    ex.explicit_routine = Some(ab.effect.routine);
    let r = ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, 256);
    let (pc, iter) = (ex.pc, ex.iter);
    if let Some(n) = units_now(ab, pc, &ex.regs.r) {
        cx.set(at + X_AT, 2, u64::from(n))?;
    }
    match r {
        Ok(_) => {}
        // A replacement choice (07): the `Replace` frame finishes the batch,
        // then the op restarts here past it. A mana routine reads only its
        // context, so no register is kept.
        Err(ExecError::Suspended { .. }) => {
            if pc > 255 || iter > 255 {
                return Err(StepError::Exec(pc));
            }
            cx.set(at + CURSOR, 1, u64::from(pc))?;
            cx.set(at + PART, 1, u64::from(iter))?;
            // Engine point (CR 106.12a): the mana made before the choice is forgotten.
            if let Some(pool) = pool
                && !gx_state::mutant::on("mana-before-a-replacement-choice-forgotten")
            {
                let made = earlier | mana_trigger::produced(cx.g, seat, &pool);
                cx.set(at + super::HEARD, 1, u64::from(made))?;
            }
            return Ok(Flow::Continue);
        }
        Err(e) => return stopped(cx, f, e, (pc, earlier), pool.map(|p| (seat, p))),
    }
    // CR 106.12a, 605.1b, 605.4a: a mana ability with `{T}` in its cost was
    // activated, so the controller's triggered mana abilities that hear the
    // mana it produced run now, before the payment this activation serves
    // continues.
    if let Some(pool) = pool {
        let produced = earlier | mana_trigger::produced(cx.g, seat, &pool);
        crate::trigger::tapped::heard(cx, src, seat, produced != 0)?;
        if produced != 0 && cx.env.derive.prog.has_mana_trigger() {
            // The rows run in a stage of their own, so one that chooses a type
            // can stop for the option and go on from it.
            cx.set(at + super::HEARD, 1, u64::from(produced))?;
            cx.set(at + super::ROW, 1, 0)?;
            cx.set(at + CURSOR, 1, 0)?;
            cx.set(at + super::ASKED, 1, 0)?;
            cx.set_pc(f.at, super::stage::FOR_MANA)?;
            return Ok(Flow::Continue);
        }
    }
    finish(cx, f, seat, src)
}

/// The context of the effect of the mana ability of `src` in the frame at `at`.
fn context<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    (seat, active, src): (u8, u8, ObjRef),
) -> Context {
    let mut ctx = Context::seats(seat, active);
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::Source as usize) {
        *s = src.to_u32();
    }
    // CR 107.3a, 400.7j: `ctx.x` is the X the activation recorded, which for
    // a mana ability is the frame's cost plan `x` rather than a stack
    // object's `cast_x` (605.3b: a mana ability never becomes one).
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::X as usize) {
        *s = cx.read(at + X_AT, 2) as u32;
    }
    ctx
}

/// The loop of `ab` that adds a unit at a time (CR 106.1), if it has begun before op `pc`.
fn begun(ab: &Ability<'_>, pc: u16) -> Option<Counted> {
    let units = (pc != 0).then(|| counted(ab, false)).flatten();
    units.filter(|c| usize::from(pc) > c.head)
}

/// The register of such a loop and the units it has still to add, which the frame at `at` keeps in place of the X.
fn units_left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    ab: &Ability<'_>,
    pc: u16,
) -> Option<(u8, u32)> {
    let c = begun(ab, pc).filter(|_| !gx_state::mutant::on("mana-pick-loop-ends-early"))?;
    Some((c.left, cx.read(at + X_AT, 2) as u32))
}

/// What the registers `regs` have of them where `ab` stopped before op `pc`.
fn units_now(ab: &Ability<'_>, pc: u16, regs: &[u32]) -> Option<u32> {
    regs.get(usize::from(begun(ab, pc)?.left)).copied()
}

/// The "tapped for mana" rows that heard the tap of the mana ability in `f`
/// (CR 106.12a, 605.4a), in order, from the first not yet run; then the
/// activation ends. A row's choice of a mana type (CR 106.1b) stops the frame
/// for the option, which runs the row on from there.
pub(super) fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    src: ObjRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let produced = cx.read(at + super::HEARD, 1) as u8;
    let done = cx.read(at + super::ROW, 1) as usize;
    let (answer, _) = resumed(cx, at)?;
    let resume = answer.map(|a| (cx.read(at + CURSOR, 1) as u16, a));
    if let Some(flow) = mana_trigger::tap_for_mana(cx, f, (seat, src), produced, (done, resume))? {
        return Ok(flow);
    }
    finish(cx, f, seat, src)
}

/// The end of a mana ability's activation, once its effect and its rows ran.
fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
    src: ObjRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    // CR 605.1b, 605.4a: the sacrifice rows the ability's own sacrifices pended
    // run now, after the mana it made was read for "tapped for mana" above.
    mana_trigger::sacrificed_for_mana(cx, seat)?;
    // CR 602.2, 605.3b: a trigger may name a sort of ability that a mana ability can be of.
    if cx.env.derive.prog.rare() & gx_prog::rare::ACTIVATED != 0
        && let Some(ab) = super::frame_ability(cx, f)
    {
        crate::trigger::activated::mana_heard(cx, src, seat, ab.effect.routine)?;
    }
    // Every part is paid and the mana is added: the activation stands (CR
    // 605.3b), so a marked mana ability's mark closes.
    if marked(cx, f) {
        let h = MarkHandle(cx.read(at + MARK, 4) as u32);
        close_mark_logged::<J, L, G>(cx.g, cx.log, h)
            .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
    }
    cx.pop()?;
    // D17, CR 117.4: an action resets the pass count; CR 117.5: the state
    // checks and trigger placement run before the holder gets priority
    // again, as after any action (`LOOP_DONE` clears).
    if let Some(p) = cx.frame(f.below).filter(|p| p.kind == FrameKind::Priority) {
        let pa = p.at as usize;
        cx.set(pa + offset_of!(FramePriority, passes), 1, 0)?;
        // Engine point (CR 117.5): after a mana ability activated with
        // priority, the state checks wait for the next pass.
        if !gx_state::mutant::on("mana-ability-check-deferred") {
            cx.set(pa + offset_of!(FramePriority, flags), 1, 0)?;
        }
        // Engine point (CR 117.1d): the mana a mana ability activated with
        // priority adds leaves the pool at once, so it pays nothing.
        if gx_state::mutant::on("mana-ability-at-priority-produces-nothing") {
            let b = cx.batch()?;
            cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(seat), &[])?;
        }
    }
    // Engine point (CR 605.3, 602.2): priority goes to the active player, not
    // back to the one who activated the mana ability.
    if gx_state::mutant::on("mana-ability-priority-to-active") {
        let to = crate::control::step::active(cx.g);
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(to), &[])?;
    }
    pass_over_stack(cx, seat)?;
    Ok(Flow::Continue)
}

/// Engine point `mana-ability-passes-over-stack` (CR 405.6c): wrong, with
/// something on the stack the activator does not get priority back; it goes
/// to the next seat in turn order.
#[cold]
fn pass_over_stack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    if gx_state::mutant::on("mana-ability-passes-over-stack")
        && crate::control::priority::stack_top(cx.g).is_some()
    {
        crate::control::priority::pass_after_reversal(cx, seat)?;
    }
    Ok(())
}

/// What a mana ability stopped for an option left in its frame at `at`: the
/// register and the answer for it, and the mana types added before the stop.
/// The register is cleared, so the answer is delivered once.
fn resumed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Result<(Option<(u8, u32)>, u8), StepError> {
    let asked = cx.read(at + super::ASKED, 1) as u8;
    let answer = cx.read(at + super::ANSWER, 1) as u32;
    let earlier = cx.read(at + super::HEARD, 1) as u8;
    if asked != 0 {
        cx.set(at + super::ASKED, 1, 0)?;
    }
    let reg = asked
        .checked_sub(1)
        .filter(|_| !gx_state::mutant::on("mana-ability-answer-dropped"));
    let earlier = if gx_state::mutant::on("mana-trigger-last-stage-only") {
        0
    } else {
        earlier
    };
    Ok((reg.map(|r| (r, answer)), earlier))
}

/// A mana ability's routine stopped for a choice at `pc`: the choice is posed,
/// and the mana types added so far are kept for the "tapped for mana" triggers
/// at the end (CR 106.12a).
fn stopped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    (pc, earlier): (u16, u8),
    before: Option<(u8, [u32; gx_state::event::mana::CELLS])>,
) -> Result<Flow, StepError> {
    let seen = before.map(|(seat, p)| mana_trigger::produced(cx.g, seat, &p));
    let flow = crate::exec::choice::activate(cx, f, e, pc)?;
    if let Some(m) = seen {
        cx.set(f.at as usize + super::HEARD, 1, u64::from(earlier | m))?;
    }
    Ok(flow)
}

/// 602.2b, 601.2i: commit activation, close mark, pop frame, give priority.
pub(super) fn commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Flow, StepError> {
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    close_mark_logged::<J, L, G>(cx.g, cx.log, h)
        .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
    targets::on_commit(cx, f, seat)?;
    cx.pop()?;
    if let Some(p) = cx.frame(f.below).filter(|p| p.kind == FrameKind::Priority) {
        let pa = p.at as usize;
        cx.set(pa + offset_of!(FramePriority, passes), 1, 0)?;
        cx.set(pa + offset_of!(FramePriority, flags), 1, 0)?;
    }
    let to = crate::control::priority::after_cast(cx, seat);
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(to), &[])?;
    Ok(Flow::Continue)
}
