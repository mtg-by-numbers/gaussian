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
//! Every row that hears the tap runs, in index order (CR 603.2); the potential
//! counts the same rows through [`hears`].
//!
//! Cost: nothing unless the program has such a row (`Program::has_mana_trigger`),
//! then one `trig_index` pull and one `Tap`-bucket scan per mana ability
//! activation.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{On, Trigger, seat, this};
use gx_state::event::mana as unit;
use gx_state::event::{EmitStore, EventKind as K, bucket};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::ZoneClass;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, ViewId, Work as Walk};
use gx_view::trig_index::{self, filter as pfilter};

use super::{Ctx, GameStore, StepError};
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

/// Runs the "tapped for mana" rows that `produced` matches (CR 106.12a,
/// 605.4a): `seat` activated the mana ability of `src`.
pub(super) fn tap_for_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    src: ObjRef,
    produced: u8,
) -> Result<(), StepError> {
    if produced == 0 {
        return Ok(());
    }
    if !cx.env.derive.prog.has_mana_trigger() {
        return Ok(());
    }
    cx.pull(ViewId::TrigIndex)?;
    cx.pull(ViewId::Chars)?;
    let mut heard = [(0u16, 0u8, 0u32); MAX_FOR_MANA];
    let n = hearing(cx, seat, src, produced, &mut heard)?;
    // CR 603.2, 605.4a: every row that hears the tap runs, in index order.
    for &(routine, ctl, source) in heard.get(..n).unwrap_or(&[]) {
        run_row(cx, seat, routine, ctl, source)?;
    }
    Ok(())
}

/// The row's routine, at once and with no stack (CR 605.4a): its controller
/// is the trigger's, and the tapper rides `ctx.event_a` (D-M5), as in
/// `control::resolve`.
fn run_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    routine: u16,
    ctl: u8,
    source: u32,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let Some(t) = prog.trigger_by_routine(routine) else {
        return Ok(());
    };
    let sp = t.effect;
    let active = super::super::step::active(cx.g);
    let mut ctx = Context::seats(ctl, active);
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::Source as usize) {
        *s = source;
    }
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::EventA as usize) {
        *s = u32::from(seat);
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
    match ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, 256) {
        Ok(_) => Ok(()),
        // A replacement on the added mana, a choice, or a long routine needs
        // a frame this at-once path has no state for: a counted stall, never
        // a dropped or half-added unit (CR 616.1 is a later shape).
        Err(ExecError::Suspended { .. }) | Err(_) => Err(StepError::Exec(ex.pc)),
    }
}

/// The rows that hear this activation, into `out` in index order (slot then
/// ability order, canonical): `(routine, controller, source)` each (CR 106.12a).
/// Returns how many; rows past [`MAX_FOR_MANA`] are not run.
fn hearing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    src: ObjRef,
    produced: u8,
    out: &mut [(u16, u8, u32); MAX_FOR_MANA],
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
        let Some(h) = hears(g, d, prog, &e, seat, src, produced) else {
            continue;
        };
        let Some(slot) = out.get_mut(n) else {
            break;
        };
        *slot = h;
        n += 1;
    }
    Ok(n)
}

/// The most "tapped for mana" rows one activation or one potential walk
/// handles (CR 106.12a); a seat with more is under-counted, never over-.
pub(crate) const MAX_FOR_MANA: usize = 8;

/// Whether the `Tap`-bucket entry `e` hears `seat` tapping `src` for the mana types
/// `produced` (CR 106.12a): `(routine, controller, source)`. The one test the
/// runtime hook and the mana potential share, so a listing counts exactly the
/// rows that will run.
pub(crate) fn hears<G: EmitStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    e: &TrigEntry,
    seat: u8,
    src: ObjRef,
    produced: u8,
) -> Option<(u16, u8, u32)> {
    let (ability, entry_source) = (e.ability, e.source);
    if e.subject_filter & pfilter::PROGRAM == 0 {
        return None;
    }
    let ty = u32::from(e.qualifier);
    if ty >= unit::TYPES as u32 || produced & (1 << ty) == 0 {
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
        return false;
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
        si,
    );
    chars::fill_family(&mut c, &t.filter, prog, &ch); // CR 702.51a
    let mut fcx = FilterCx {
        controller: ctl,
        source: entry_source,
        protector: crate::chosen::protector_cx(g, &t.filter, entry_source),
        ..FilterCx::default()
    };
    if t.filter.reads_chosen() {
        crate::chosen::fill_cx(g, &mut fcx);
    }
    pf::test(&t.filter, &c, &fcx)
}
