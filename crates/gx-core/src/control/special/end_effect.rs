//! `gx-core::control::special::end_effect`: the special action that ends an effect which lasts until its
//! controller pays for its end (CR 116.2c, 611.2a; `ce::dur::UNTIL_PAID`).
//!
//! The one who may pay is the player whose effect it is, who controlled the ability as it resolved, whoever
//! controls the object the effect is on now. They pay any time they have priority; no stack object is made
//! (CR 116.3), so nobody can respond. The listing offers `code(SPECIAL, operand(slot, END_EFFECT))`, merged
//! into `special::suspend::list`; [`act`] pushes the cost-only `Activate` frame plot uses, whose commit
//! calls [`end`]. Of two such effects on one object the older one is offered first.
//!
//! For as long as such an effect lasts, its object has lost the ability that made it ([`lost`], CR 613.1f).
//!
//! Cost: one count in the store's header while no record that a check may end is live.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::op::Opcode;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing};
use gx_state::event::emit::dur;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, resolve};

use super::super::{Ctx, FrameRef, GameStore, StepError};
use super::{affordable_legs, land};
use crate::legal::{class, code};

/// Synthetic cost-ability key of the special action, from the engine mark registry.
pub use crate::marks::routine::COST_KEY_END_EFFECT;

/// The payment is the whole ability: its commit ends the effect.
static ROUTINE: [Op; 1] = [Op::new(Opcode::Ret, 0, 0, 0, 0)];

/// Whether some live record may be one that a payment ends: one count, and one flag of the program.
#[inline]
pub(in crate::control) fn any<G: EmitStore + ?Sized>(
    prog: &dyn gx_view::derive::Program,
    g: &G,
) -> bool {
    g.regions_ref().header.ce_watch != 0 && prog.has_end_costs()
}

/// The live records of [`dur::UNTIL_PAID`], with their places.
fn paid<G: EmitStore + ?Sized>(g: &G) -> impl Iterator<Item = (usize, &CeRecord)> {
    let r = g.regions_ref();
    crate::marks::used_rows(r.ce_free, r.ce.len())
        .filter_map(move |k| Some((k, r.ce.get(k)?)))
        .filter(|(_, x)| x.dur_kind == dur::UNTIL_PAID)
}

/// The oldest effect of `seat`'s on the object `o` that a payment ends, and that cost.
fn mine<G: EmitStore + ?Sized>(
    prog: &dyn gx_view::derive::Program,
    g: &G,
    (seat, o): (u8, ObjRef),
) -> Option<(usize, Pips)> {
    // Engine point (CR 116.2c): wrong, who controls the object now pays, not whose effect it is.
    let holder = gx_state::mutant::on("holder-ends-the-paid-effect");
    let now = (g.regions_ref().slots.get(usize::from(o.slot))).map(|s| s.controller());
    let (k, x) = paid(g)
        .filter(|(_, x)| x.scope == o.to_u32())
        .filter(|(_, x)| {
            if holder {
                now == Some(seat)
            } else {
                x.controller() == seat
            }
        })
        .min_by_key(|(_, x)| x.ts)?;
    Some((k, prog.end_cost(x.routine, x.part)?))
}

/// Whether the object in slot `slot` has lost the ability whose routine is `routine`, by the effect that
/// ability made (CR 613.1f). The caller has asked [`any`].
#[cold]
#[inline(never)]
pub(in crate::control) fn lost<G: EmitStore + ?Sized>(g: &G, slot: u16, routine: u16) -> bool {
    // Engine point (CR 613.1f): wrong, it keeps the ability, and such effects pile up.
    if gx_state::mutant::on("paid-effect-keeps-its-ability") {
        return false;
    }
    let slots = g.regions_ref().slots;
    paid(g).any(|(_, x)| {
        x.routine == routine && resolve(slots, ObjRef::from_u32(x.scope)) == Some(slot)
    })
}

/// The object in `slot`.
fn object<G: EmitStore + ?Sized>(g: &G, slot: u16) -> Option<ObjRef> {
    let s = g.regions_ref().slots.get(usize::from(slot))?;
    Some(ObjRef {
        slot,
        incarnation: s.incarnation,
    })
}

/// The synthetic cost ability of the `Activate` frame `f` of this action.
pub(in crate::control) fn cost_ability<
    'p,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
) -> Option<Ability<'p>> {
    let at = f.at as usize;
    let seat = cx.read(at + core::mem::offset_of!(super::CastFrame, seat), 1) as u8;
    let src = super::frame_source(cx, f);
    let (_, cost) = mine(cx.env.derive.prog, cx.g, (seat, src))?;
    Some(Ability {
        any_player: false,
        // Engine point (CR 116.2c): wrong, the effect ends for nothing.
        cost: if gx_state::mutant::on("paid-effect-ends-unpaid") {
            [0; 8]
        } else {
            cost
        },
        tap: false,
        mana: false,
        effect: Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &[],
            ops: &ROUTINE,
            consts: &[],
            regs: 1,
            timing: Timing::Instant,
            routine: COST_KEY_END_EFFECT,
            modes: 0,
            x: 0,
            divide: 0,
            gift: false,
        },
        costs: &[],
        identity: 0,
        zone: 0,
    })
}

/// Appends to `out[*n..]` the codes `seat` may take now.
#[cold]
#[inline(never)]
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (out, n): (&mut [u32], &mut usize),
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let (start, mut pot, mut from) = (*n, None, 0);
    loop {
        // One object at a time: what can be paid is asked of the whole context.
        let next = {
            let slots = cx.g.regions_ref().slots;
            paid(cx.g)
                .filter(|&(k, _)| k >= from)
                .find_map(|(k, x)| Some((k, resolve(slots, ObjRef::from_u32(x.scope))?)))
        };
        let Some((k, slot)) = next else {
            return Ok(());
        };
        from = k + 1;
        let operand = land::operand(slot, land::action::END_EFFECT as u8);
        let at = code(class::SPECIAL, operand);
        if out.get(start..*n).is_some_and(|had| had.contains(&at)) {
            continue;
        }
        let cost = object(cx.g, slot).and_then(|o| mine(prog, cx.g, (seat, o)));
        if let Some((_, cost)) = cost
            && affordable_legs(cx, (seat, COST_KEY_END_EFFECT), (slot, cost, &[]), &mut pot)?
        {
            *out.get_mut(*n).ok_or_else(super::suspend::full)? = at;
            *n += 1;
        }
    }
}

/// Pays for the end of `seat`'s effect on the object in `slot`, through a cost-only `Activate` frame.
pub(in crate::control) fn act<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<(), StepError> {
    let src = object(cx.g, slot).ok_or(StepError::OutOfRange)?;
    let (_, cost) = mine(cx.env.derive.prog, cx.g, (seat, src)).ok_or(StepError::OutOfRange)?;
    if !affordable_legs(
        cx,
        (seat, COST_KEY_END_EFFECT),
        (slot, cost, &[]),
        &mut None,
    )? {
        return Err(StepError::OutOfRange);
    }
    super::push_cost_frame(cx, seat, src, (COST_KEY_END_EFFECT, &[]))
}

/// The cost is paid: the effect ends.
#[cold]
#[inline(never)]
pub(in crate::control) fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, src): (u8, ObjRef),
) -> Result<(), StepError> {
    let Some((k, _)) = mine(cx.env.derive.prog, cx.g, (seat, src)) else {
        return Ok(());
    };
    // Engine point (CR 611.2a): wrong, the payment ends nothing.
    if gx_state::mutant::on("paid-effect-never-ends") {
        return Ok(());
    }
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::CeEnd, b).with_c(k as u32), &[])?;
    Ok(())
}
