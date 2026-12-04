//! `gx-core::control::activate::mana_trigger`: a triggered mana ability that
//! fires from a permanent being tapped for mana (CR 106.12a, 605.1b) and
//! resolves at once, with no stack, before control returns to the cost being
//! paid (CR 605.4a).
//!
//! The `Activate` frame's [`super::effect`] has just run a mana ability's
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
    let Some((routine, ctl, source)) = first_match(cx, seat, src, produced)? else {
        return Ok(());
    };
    // The row's routine, at once and with no stack (CR 605.4a): its
    // controller is the trigger's, and the tapper rides `ctx.event_a`
    // (D-M5), as in `control::resolve`.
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
    match ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, 256) {
        Ok(_) => Ok(()),
        // A replacement on the added mana, a choice, or a long routine needs
        // a frame this at-once path has no state for: a counted stall, never
        // a dropped or half-added unit (CR 616.1 is a later shape).
        Err(ExecError::Suspended { .. }) | Err(_) => Err(StepError::Exec(ex.pc)),
    }
}

/// The first row that hears this activation: `(routine, controller, source)`
/// (CR 106.12a). Rows are visited in index order, which is slot then
/// ability order (canonical order).
fn first_match<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    src: ObjRef,
    produced: u8,
) -> Result<Option<(u16, u8, u32)>, StepError> {
    let prog = cx.env.derive.prog;
    let g = &mut *cx.g;
    let d = &*cx.d;
    let idx = trig_index::read(d).map_err(crate::control::derive_error)?;
    if idx.kinds() & K::Tap.mask() == 0 {
        return Ok(None);
    }
    let set = idx.bucket(bucket::id(K::Tap, ZoneClass::Enter));
    for i in bits(&set) {
        let e = idx.entry(i);
        if e.subject_filter & pfilter::PROGRAM == 0 {
            continue;
        }
        let ty = u32::from(e.qualifier);
        if ty >= unit::TYPES as u32 || produced & (1 << ty) == 0 {
            continue;
        }
        let Some(t) = prog.trigger_by_routine(e.ability) else {
            continue;
        };
        if t.on != On::Tapped || t.this & this::FOR_MANA == 0 {
            continue;
        }
        let Some(ctl) = controller_of(g, d, e.source) else {
            continue;
        };
        if !seat_ok(t.seat, seat, ctl) {
            continue;
        }
        if !subject_ok(g, d, prog, &t, e.source, src, ctl) {
            continue;
        }
        return Ok(Some((e.ability, ctl, e.source)));
    }
    Ok(None)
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
    let slot = g.regions().slots.get(si);
    let c = chars::candidate(prog, &ch, src.to_u32(), &t.filter, slot);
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
