//! `gx-core::control::activate::mana_trigger`: a triggered mana ability that
//! fires from a permanent being tapped for mana (CR 106.12a, 605.1b) and
//! resolves at once, with no stack, before control returns to the cost being
//! paid (CR 605.4a).
//!
//! The `Activate` frame's [`super::stages::effect`] has just run a mana ability's
//! routine, so the mana it added is in the pool; the tap is the `{T}` in its
//! cost. When the activation produced a mana type, every "tapped for mana"
//! row of the activation's controller that hears that type runs its routine
//! here: the `Tap` event a plain trigger hears carries no for-mana fact
//! (`docs/hld/spec/events.toml`, 08 "Observe"), and 605.4a puts this ability
//! before the next op instead of on the stack.
//!
//! A row is a `Tap` bucket entry whose program row carries
//! [`this::FOR_MANA`], with the mana type it needs produced in its qualifier
//! (`gx-view::trig_index::MANA_C`). Its subject filter, "this"/"another"
//! relation and tapper relation are the program row's own; the intervening
//! "if" a triggered mana ability may not have is refused at compile time.
//!
//! A "sacrifice" row marked [`this::FOR_MANA`] is the same kind of ability for
//! a sacrifice made while a mana ability's frame is on top, as a cost or as
//! its effect resolves (CR 605.1b). The ordinary pend takes it, flagged
//! `ONE_SHOT` (`trigger::group::MANA_NOW`), and [`sacrificed_for_mana`] runs
//! each such row right after the ability, in pending order (CR 605.4a); a
//! sacrifice outside a mana ability puts it on the stack (CR 603.3).
//!
//! The ability resolves after its source has left where that was its cost. A row then hears the source as
//! it last was (CR 113.7a, 608.2h): `trigger::tapped` pends the rows that do as it leaves, flagged the
//! same, [`hears`] reads them here, and they go with the activation. A row whose own source has left hears
//! nothing (CR 603.10).
//!
//! Every row that hears the tap runs, in index order (CR 603.2); the potential
//! counts the same rows through [`hears`].
//!
//! Cost: nothing unless the program has such a row (`Program::has_mana_trigger`),
//! then one `trig_index` pull and one `Tap`-bucket scan per mana ability
//! activation.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::op::Ctx as Slot;
use gx_prog::spell::{On, Trigger, seat, this};
use gx_state::event::emit::{pflag, trig_put};
use gx_state::event::mana as unit;
use gx_state::event::{EmitStore, Event, EventKind as K, bucket, emit_control};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::{Pending, TrigEntry};
use gx_state::zone::ZoneClass;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, ViewId, Work as Walk};
use gx_view::trig_index::{self, filter as pfilter};

use super::{Ctx, GameStore, StepError};
use crate::control::{Flow, FrameRef};
use crate::exec::{Context, Exec, ExecError, Routine, Work};

/// The mana types the pool gained, as a [`unit::TYPES`] bitmask (CR 106.4):
/// the event this trigger hears, read from the pool before and after the
/// activation's routine ran.
pub(super) fn produced<G: EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    before: &[u32; unit::CELLS],
) -> u8 {
    let after = crate::mana::pool(g, seat);
    let mut was = [0u16; unit::TYPES];
    let mut now = [0u16; unit::TYPES];
    for c in before {
        add(&mut was, *c);
    }
    for c in &after {
        add(&mut now, *c);
    }
    let mut mask = 0u8;
    for (i, (a, b)) in now.iter().zip(was.iter()).enumerate() {
        if a > b {
            mask |= 1 << i;
        }
    }
    mask
}

/// One cell's count into its type's total (a cell of no type counts nowhere).
fn add(total: &mut [u16; unit::TYPES], cell: u32) {
    let ty = usize::from(unit::ty(unit::key_of(cell)));
    if let Some(t) = total.get_mut(ty) {
        *t = t.saturating_add(unit::count(cell));
    }
}

/// Whether a "tapped for mana" row that hears the tap of frame `f`'s source has a random or hidden
/// result, which no trial may run ([`crate::control::real`]).
pub(in crate::control) fn unseen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    let at = usize::from(f.at);
    let seat = cx.read(at + super::SEAT, 1) as u8;
    let src = ObjRef::from_u32(cx.read(at + super::OBJ, 4) as u32);
    let produced = cx.read(at + super::HEARD, 1) as u8;
    if produced == 0 || !cx.env.derive.prog.has_mana_trigger() {
        return Ok(false);
    }
    cx.pull(ViewId::TrigIndex)?;
    cx.pull(ViewId::Chars)?;
    let mut heard = [(0u16, 0u8, 0u32); MAX_RUN];
    let n = hearing(cx, seat, src, produced, &mut heard)?;
    let prog = cx.env.derive.prog;
    Ok(heard.iter().take(n).any(|&(routine, ..)| {
        prog.trigger_by_routine(routine)
            .is_none_or(|t| crate::control::real::unseen(t.effect.ops))
    }))
}

/// The pc a row stopped at and the register and answer of its option.
pub(super) type Resume = (u16, (u8, u32));

/// Runs the "tapped for mana" rows that `produced` matches (CR 106.12a,
/// 605.4a): `seat` activated the mana ability of `src` in frame `f`. The first
/// `done` rows ran already; `resume` is the pc and the answer of the option the
/// row after them stopped for. `Some` is the flow of a row that stopped again
/// for the option of its choice of a mana type (CR 106.1b).
pub(super) fn tap_for_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, src): (u8, ObjRef),
    produced: u8,
    (done, resume): (usize, Option<Resume>),
) -> Result<Option<Flow>, StepError> {
    if produced == 0 {
        return Ok(None);
    }
    if !cx.env.derive.prog.has_mana_trigger() {
        return Ok(None);
    }
    cx.pull(ViewId::TrigIndex)?;
    cx.pull(ViewId::Chars)?;
    let mut heard = [(0u16, 0u8, 0u32); MAX_RUN];
    let total = hearing(cx, seat, src, produced, &mut heard)?;
    // A row the table cannot hold is a stall by name, never a row left out.
    if total > MAX_RUN {
        return Err(too_many(total));
    }
    // CR 603.2, 605.4a: every row that hears the tap runs, in index order.
    for (i, &row) in heard.iter().enumerate().take(total).skip(done) {
        let go = (i == done).then_some(resume).flatten();
        if let Some(flow) = run_row(cx, Some((f, produced)), seat, row, go)? {
            cx.set(usize::from(f.at) + super::ROW, 1, i as u64)?;
            return Ok(Some(flow));
        }
    }
    Ok(None)
}

/// The stall for a tap that more "tapped for mana" rows hear than [`MAX_RUN`]
/// hold: counted in `env.stalls`, never a trigger lost.
#[cold]
fn too_many(need: usize) -> StepError {
    StepError::Stall(gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::ManaRun,
        need: need as u32,
        free: MAX_RUN as u32,
    })
}

/// Whether the top frame is a mana ability's `Activate` frame (CR 605.3b): a
/// sacrifice emitted now is a cost or an effect of it, so a sacrifice row marked
/// [`this::FOR_MANA`] is flagged to run from [`sacrificed_for_mana`]
/// (`trigger::observe::mana_now`).
pub(crate) fn paying_mana_ability<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    top_activate_flags(g) & super::flag::NO_STACK != 0
}

/// The flags of the top frame when it is an `Activate` frame, else 0: a mana
/// ability's carry [`super::flag::NO_STACK`], a pay frame's
/// [`super::flag::COST_ONLY`] too.
pub(crate) fn top_activate_flags<G: EmitStore + ?Sized>(g: &mut G) -> u8 {
    top_activate(g).map_or(0, |f| f.get(super::FLAGS).copied().unwrap_or(0))
}

/// The bytes of the top frame when it is an `Activate` frame.
fn top_activate<G: EmitStore + ?Sized>(g: &mut G) -> Option<&[u8]> {
    let r = g.regions();
    if r.control.depth == 0 {
        return None;
    }
    let f = crate::control::frame_at(r.frames, r.control.used, r.control.top)?;
    if f.kind != crate::control::FrameKind::Activate {
        return None;
    }
    r.frames.get(usize::from(f.at)..)
}

/// A mana ability that is being activated or resolves (CR 605.1a, 605.3b).
#[derive(Clone, Copy)]
pub(crate) struct ManaSource {
    /// Who activated it.
    pub seat: u8,
    /// Its source.
    pub src: ObjRef,
    /// Whether `{T}` is in its cost.
    pub taps: bool,
    /// Its routine.
    pub routine: u16,
}

/// The mana ability on top, which uses no stack.
pub(crate) fn mana_source<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
) -> Option<ManaSource> {
    // Only the frame on top is asked; [`mana_sources`] walks down the stack, past every frame that is none.
    let r = g.regions();
    let top = crate::control::frame_at(r.frames, r.control.used, r.control.top)
        .filter(|f| r.control.depth != 0 && f.kind == crate::control::FrameKind::Activate)?;
    mana_ability(prog, r.frames.get(usize::from(top.at)..)?)
}

/// Every mana ability on the control stack, from the top down, with the place of its frame: one is activated
/// while the cost of another is paid (CR 602.2b, 605.3a).
pub(crate) fn mana_sources<'g, G: EmitStore + ?Sized>(
    g: &'g mut G,
    prog: &'g dyn Program,
) -> impl Iterator<Item = (u16, ManaSource)> + use<'g, G> {
    let r = g.regions();
    let (frames, used) = (&*r.frames, r.control.used);
    let frame = move |at| crate::control::frame_at(frames, used, at);
    let top = frame(r.control.top).filter(|_| r.control.depth != 0);
    core::iter::successors(top, move |f| frame(f.below))
        .filter(|f| f.kind == crate::control::FrameKind::Activate)
        .filter_map(move |f| Some((f.at, mana_ability(prog, frames.get(usize::from(f.at)..)?)?)))
}

/// The mana ability of the `Activate` frame with the bytes `f`.
fn mana_ability(prog: &dyn Program, f: &[u8]) -> Option<ManaSource> {
    use super::flag::{COST_ONLY, NO_STACK};
    let &[a, b] = f.get(super::ABILITY..super::ABILITY + 2)? else {
        return None;
    };
    let src = f.get(super::OBJ..super::OBJ + 4)?.try_into().ok()?;
    let (seat, flags) = (*f.get(super::SEAT)?, *f.get(super::FLAGS)?);
    let r = u16::from_le_bytes([a, b]);
    let ab =
        gx_view::act_sets::basic_ability_by_routine(r).or_else(|| prog.ability_by_routine(r))?;
    (flags & (NO_STACK | COST_ONLY) == NO_STACK).then(|| ManaSource {
        seat,
        src: ObjRef::from_u32(u32::from_le_bytes(src)),
        taps: ab.tap,
        routine: r,
    })
}

/// The source of the mana ability on top, and who activated it, when `{T}` is in its cost (CR 106.12).
pub(crate) fn tapped_source<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
) -> Option<(u8, ObjRef)> {
    mana_source(g, prog)
        .filter(|m| m.taps)
        .map(|m| (m.seat, m.src))
}

/// Runs the waiting "sacrifice" rows marked [`this::FOR_MANA`] that the
/// mana ability just finished pended (CR 605.1b, 605.4a): each resolves at
/// once, right after the ability that triggered it, in pending order, and its
/// row leaves unplaced. The ordinary pend took them, so the look-back, the
/// filter on the sacrificed object and every row are as for any sacrifice; a
/// row that cannot run stalls by name, it is never dropped. A sacrifice that
/// paid no mana ability pended an ordinary row, which keeps its stack place.
pub(super) fn sacrificed_for_mana<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    if !cx.env.derive.prog.has_mana_trigger() {
        return Ok(());
    }
    // A row run may pend another (its own sacrifice), and that row may take
    // the place the one run just freed, below the rows scanned so far: each
    // scan starts at the first row. A row that ran is free, so the scan ends
    // once none is left; a chain that never ends stalls by name.
    let (mut ran, mut from) = (0, 0);
    while let Some((i, p, on)) = waiting(cx, from) {
        ran += usize::from(on == On::Sacrifice);
        // Engine point (CR 605.4a): the scan goes on from the row after the last.
        if gx_state::mutant::on("sacrifice-mana-scan-from-last") {
            from = i + 1;
        }
        if ran > MAX_RUN {
            return Err(too_many(ran));
        }
        let drop = cx.batch()?;
        let ev = Event::new(K::TriggerPut, drop)
            .with_c(i as u32)
            .with_cause(trig_put::DROP);
        emit_control::<J, L, G>(cx.g, cx.d, cx.log, &ev, &[])?;
        // One that heard the tap has run, or the ability made no mana that it hears.
        if on == On::Sacrifice {
            run_row(cx, None, seat, (p.ability, p.controller, p.source), None)?;
        }
    }
    Ok(())
}

/// The first pending row at or after `from` that waits for a mana ability to end, with its index and what
/// it hears: a "sacrifice" mana ability, or a "tapped for mana" one whose source is gone.
fn waiting<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
) -> Option<(usize, Pending, On)> {
    let prog = cx.env.derive.prog;
    let n = cx.g.regions().pending.len();
    (from..n).find_map(|i| {
        let p = at_once(cx.g, i)?;
        let t = prog.trigger_by_routine(p.ability)?;
        let mana = matches!(t.on, On::Sacrifice | On::Tapped) && t.this & this::FOR_MANA != 0;
        mana.then_some((i, p, t.on))
    })
}

/// Pending row `i`, when it is one that is run at once and not from the stack.
fn at_once<G: EmitStore + ?Sized>(g: &mut G, i: usize) -> Option<Pending> {
    let r = g.regions();
    let free = |w: &u32| w & (1 << (i % 32)) != 0;
    let there = !r.pending_free.get(i / 32).is_none_or(free);
    let p = r.pending.get(i).copied()?;
    (there && p.flags & pflag::ONE_SHOT != 0).then_some(p)
}

/// The row's routine, at once and with no stack (CR 605.4a): its controller
/// is the trigger's, and the tapper rides `ctx.event_a` (D-M5), as in
/// `control::resolve`. A choice of a mana type (CR 106.1b) stops it for the
/// option of the `Activate` frame `f` (`Some` flow), which comes with the types that the tap made; `resume` is the pc and the
/// register and answer of the option it stopped for. A row run for a sacrifice
/// has no frame and no choice.
fn run_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: Option<(FrameRef, u8)>,
    seat: u8,
    (routine, ctl, source): (u16, u8, u32),
    resume: Option<Resume>,
) -> Result<Option<Flow>, StepError> {
    let prog = cx.env.derive.prog;
    let Some(t) = prog.trigger_by_routine(routine) else {
        return Ok(None);
    };
    let sp = t.effect;
    let active = super::super::step::active(cx.g);
    // CR 106.12a, 605.4a: "its controller adds": a row marked for the tapper
    // adds for the seat that tapped, not for the trigger's controller.
    // Engine point (CR 106.12a, 605.4a): the mana goes to the trigger's controller.
    let you = if t.this & this::FOR_MANA_TAPPER != 0
        && !gx_state::mutant::on("for-mana-bonus-to-controller")
    {
        seat
    } else {
        ctl
    };
    let mut ctx = Context::seats(you, active);
    if let Some(s) = ctx.slots.get_mut(Slot::Source as usize) {
        *s = source;
    }
    if let Some(s) = ctx.slots.get_mut(Slot::EventA as usize) {
        *s = u32::from(seat);
    }
    // CR 106.12a: "any type that land produced": the types that the tap made.
    if let (Some(s), Some((_, made))) = (ctx.slots.get_mut(Slot::EventB as usize), f) {
        // Engine point (CR 106.12a): wrong, the mana can be of any type.
        *s = if gx_state::mutant::on("tapped-type-any") {
            (1 << unit::TYPES) - 1
        } else {
            made.into()
        };
    }
    let rt = Routine {
        ops: sp.ops,
        consts: sp.consts,
    };
    let env = &mut *cx.env;
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut *env.staged,
            payload: &mut *env.staging,
            derive: PullCx {
                prog: env.derive.prog,
                work: Walk::work(&mut env.derive.work),
            },
        },
    );
    // CR 605.4a: a triggered mana ability resolves without the stack, so
    // carry its routine id explicitly as in `stages::effect`.
    ex.explicit_routine = Some(routine);
    if let Some((pc, (reg, v))) = resume {
        ex.pc = pc;
        // Engine point (CR 106.1b, 605.4a): the row takes the first type, not the chosen one.
        let v = if gx_state::mutant::on("for-mana-choice-first") {
            0
        } else {
            v
        };
        ex.set(gx_prog::op::Arg::Reg(reg), v);
    }
    let r = ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, 256);
    let pc = ex.pc;
    match (r, f) {
        (Ok(_), _) => Ok(None),
        // CR 106.1b, 605.4a: the type of a mana is chosen as the row runs; the
        // frame asks, and the row goes on from the answer.
        (Err(e @ ExecError::Choose { .. }), Some((f, _))) => {
            crate::exec::choice::activate(cx, f, e, pc).map(Some)
        }
        // A replacement on the added mana, another choice, or a long routine
        // needs a frame this at-once path has no state for: a counted stall,
        // never a dropped or half-added unit (CR 616.1 is a later shape).
        (Err(_), _) => Err(StepError::Exec(pc)),
    }
}

/// The rows that hear this activation, into `out` in index order (slot then
/// ability order, canonical): `(routine, controller, source)` each (CR 106.12a).
/// Returns how many hear it; rows past [`MAX_RUN`] are counted, not stored.
fn hearing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    src: ObjRef,
    produced: u8,
    out: &mut [(u16, u8, u32); MAX_RUN],
) -> Result<usize, StepError> {
    let prog = cx.env.derive.prog;
    let g = &mut *cx.g;
    let d = &*cx.d;
    let idx = trig_index::read(d).map_err(crate::control::derive_error)?;
    if idx.kinds() & K::Tap.mask() == 0 {
        return Ok(0);
    }
    let set = idx.bucket(bucket::id(K::Tap, ZoneClass::Enter));
    let mut n = 0;
    for i in bits(&set) {
        let e = idx.entry(i);
        let Some(h) = hears(g, d, prog, &e, (seat, src, false), produced) else {
            continue;
        };
        if let Some(slot) = out.get_mut(n) {
            *slot = h;
        }
        n += 1;
    }
    Ok(n)
}

/// The most "tapped for mana" rows one potential walk handles (CR 106.12a); a
/// seat with more is under-counted, never over-.
pub(crate) const MAX_FOR_MANA: usize = 8;

/// The most rows one activation runs; a tap heard by more stalls by name.
const MAX_RUN: usize = 64;

/// Whether the `Tap`-bucket entry `e` hears `seat` tapping `src` for the mana types
/// `produced` (CR 106.12a): `(routine, controller, source)`. The one test the
/// runtime hook and the mana potential share, so a listing counts exactly the
/// rows that will run. `leaves`: `src` is still there and will be gone when the ability resolves, so its
/// own rows do not hear it (CR 603.10).
pub(crate) fn hears<G: EmitStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    (seat, src, leaves): (u8, ObjRef, bool),
    produced: u8,
) -> Option<(u16, u8, u32)> {
    let (ability, entry_source) = (e.ability, e.source);
    if e.subject_filter & pfilter::PROGRAM == 0 || leaves && src.to_u32() == entry_source {
        return None;
    }
    let ty = u32::from(e.qualifier);
    // CR 106.12a: a row that hears any mana type hears any tap that made some.
    let any = e.qualifier == gx_prog::spell::this::MANA_ANY;
    if !any && (ty >= unit::TYPES as u32 || produced & (1 << ty) == 0) {
        return None;
    }
    let t = prog.trigger_by_routine(ability)?;
    if t.on != On::Tapped || t.this & this::FOR_MANA == 0 {
        return None;
    }
    let ctl = controller_of(g, d, entry_source)?;
    if !seat_ok(t.seat, seat, ctl) || !subject_ok(g, d, prog, &t, entry_source, src, ctl) {
        return None;
    }
    Some((ability, ctl, entry_source))
}

/// Whether the "sacrifice" entry `e` hears `seat` sacrificing `src` (CR 605.1b,
/// 603.10a): `(routine, controller, source)`, the same test of seat, "this"
/// relation and filter on the object as it is the runtime's pend makes, read
/// before the sacrifice. The mana potential counts exactly these rows.
pub(crate) fn hears_sacrifice<G: EmitStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    (seat, src): (u8, ObjRef),
) -> Option<(u16, u8, u32)> {
    if e.subject_filter & pfilter::PROGRAM == 0 {
        return None;
    }
    let t = prog.trigger_by_routine(e.ability)?;
    if t.on != On::Sacrifice || t.this & this::FOR_MANA == 0 {
        return None;
    }
    let ctl = controller_of(g, d, e.source)?;
    if !seat_ok(t.seat, seat, ctl) || !subject_ok(g, d, prog, &t, e.source, src, ctl) {
        return None;
    }
    Some((e.ability, ctl, e.source))
}

/// An E-bit set's indices, ascending, one step per set bit.
fn bits(b: &[u64]) -> impl Iterator<Item = usize> + '_ {
    b.iter().enumerate().flat_map(|(w, &x)| {
        let mut m = x;
        core::iter::from_fn(move || {
            if m == 0 {
                return None;
            }
            let i = m.trailing_zeros() as usize;
            m &= m - 1;
            Some(64 * w + i)
        })
    })
}

/// Whether `s` stands in relation `rel` to the trigger's controller `ctl`.
fn seat_ok(rel: u8, s: u8, ctl: u8) -> bool {
    // Engine point (CR 605.4, 603.2): the ability hears every player's tap.
    if gx_state::mutant::on("for-mana-trigger-any-seat") {
        return true;
    }
    match rel {
        seat::YOU => s == ctl,
        seat::OPPONENT => s != ctl,
        _ => true,
    }
}

/// The controller of an entry's source (CR 603.3a): the layer-2 controller
/// from `chars` on the battlefield, else the slot's.
pub(super) fn controller_of<G: EmitStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    source: u32,
) -> Option<u8> {
    let si = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(source))?;
    let s = g.regions().slots.get(usize::from(si))?;
    let ctl = chars::get(&d.view(), usize::from(si)).map_or(s.controller(), |c| c.controller());
    Some(ctl)
}

/// Whether the tapped permanent `src` passes the row's own subject test
/// (CR 106.12a): its "this"/"another" relation, then the compiled filter on
/// the object's `chars`.
fn subject_ok<G: EmitStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &Trigger<'_>,
    entry_source: u32,
    src: ObjRef,
    ctl: u8,
) -> bool {
    let same = src.to_u32() == entry_source;
    let rel = t.this & this::RELATION_MASK;
    if (rel == this::SOURCE && !same) || (rel == this::OTHER && same) {
        return false;
    }
    if t.filter.is_any() {
        return true;
    }
    let Some(si) = gx_state::store::resolve(g.regions().slots, src) else {
        // CR 113.7a, 608.2h: the row was asked as the source left (`trigger::tapped`).
        let of = (t.effect.routine, entry_source, src.to_u32());
        return (0..g.regions().pending.len())
            .filter_map(|i| at_once(g, i))
            .any(|p| (p.ability, p.source, p.subject) == of);
    };
    let si = usize::from(si);
    let v = d.view();
    let Some(ch) = chars::get(&v, si) else {
        return false;
    };
    let r = g.regions();
    let mut c = chars::candidate(prog, &ch, src.to_u32(), &t.filter, r.slots.get(si));
    crate::facts::fill_turn_history(&mut c, &t.filter, &r, si);
    // CR 122.1, 700.9: the source's counters and attachment state.
    chars::fill_counters(&mut c, &t.filter, r.counter_spill, r.slots.get(si));
    chars::fill_worn(
        &mut c,
        &t.filter,
        (&v, prog),
        (&*r.slots, &*r.counter_spill),
        (si, ctl),
    );
    chars::fill_family(&mut c, &t.filter, v.chars_spill, prog, &ch); // CR 702.51a
    let mut fcx = FilterCx {
        controller: ctl,
        source: entry_source,
        // CR 303.4, 301.5: "enchanted land": the object the source is attached to.
        attached: if t.filter.reads_attached() {
            crate::trigger::attached_of(g.regions().slots, entry_source)
        } else {
            0
        },
        protector: crate::chosen::protector_cx(g, &t.filter, entry_source),
        ..FilterCx::default()
    };
    if t.filter.reads_chosen() {
        crate::chosen::fill_cx(g, &mut fcx);
    }
    pf::test(&t.filter, &c, &fcx)
}
