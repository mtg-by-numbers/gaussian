//! Combat keyword triggers: Exalted (CR 702.83, 702.83a, 702.83b),
//! Flanking (CR 702.25, 702.25a, 702.25b) and Decayed (CR 702.147a). The pending row and the ability
//! codes are the parent's ([`super::pend`], [`super::EXALTED_PUMP`],
//! [`super::FLANKING_DEBUFF`]), shared with Ward.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_state::event::{EmitStore, Event, EventKind as K, next_batch};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, Source};

use super::super::again::times;
use super::instances::instances;
use super::{
    DECAYED_ATTACK, ENLIST_PUMP, EXALTED_PUMP, FLANKING_DEBUFF, TrigError, WardRead, pend,
};

/// CR 702.83a, 702.83b, 506.5: when the one creature that `ev` declares as an
/// attacker, controlled by `seat`, attacks alone, pends one [`EXALTED_PUMP`] trigger per non-phased-out
/// permanent `seat` controls with `kw::EXALTED`, once per instance: printed
/// plus each layer-6 grant and exalted counter that reaches it (CR 113.2c), and each instance as
/// often as it triggers (CR 603.2d).
/// Each trigger's source is its exalted permanent (CR 113.7, 603.3a); the
/// attacker it pumps rides as the trigger's subject. All share one batch.
/// Assumes `d` holds fresh `chars`.
pub fn exalted_attacks_alone<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
    ev: &Event,
    prog: &dyn gx_view::derive::Program,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let mut batch = None;
    // A pend moves no object, so the battlefield's order holds between reads.
    for pos in 0.. {
        let Some((obj, n)) = exalted_at(g, &*d, seat, pos, prog) else {
            return Ok(());
        };
        if n == 0 {
            continue;
        }
        let b = match batch {
            Some(b) => b,
            None => *batch.insert(next_batch(g)?),
        };
        for _ in 0..usize::from(n) * times(g, &*d, prog, obj, ev) {
            pend::<J, L, G>(g, d, log, seat, (obj, ev.a), EXALTED_PUMP, b)?;
        }
    }
    Ok(())
}

/// The battlefield object at position `pos` and its number of exalted
/// instances, 0 unless `seat` controls it and it is not phased out; `None`
/// past the end.
fn exalted_at<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &G::Derived,
    seat: u8,
    pos: usize,
    prog: &dyn gx_view::derive::Program,
) -> Option<(u32, u16)>
where
    G::Derived: Buffer,
{
    let r = g.regions();
    let v = d.view();
    let si =
        usize::from(*zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)).get(pos)?);
    let Some(s) = r.slots.get(si) else {
        return Some((0, 0));
    };
    let obj = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    };
    let Some(e) = chars::get(&v, si) else {
        return Some((obj.to_u32(), 0));
    };
    if s.status & status::PHASED_OUT != 0
        || (e.controller() != seat && !exalted_point())
        || !chars::has(&e, kw::EXALTED)
    {
        return Some((obj.to_u32(), 0));
    }
    let rd = WardRead {
        slots: r.slots,
        spill: r.counter_spill,
        choices: crate::chosen::choices(&r),
        ce_recs: r.ce,
        locked: r.locked,
        v: &v,
        prog,
        seats: r.seats,
    };
    Some((
        obj.to_u32(),
        u16::from(instances(&rd, si, &e, kw::EXALTED).max(1)),
    ))
}

/// CR 702.25a, 702.25b: pends one [`FLANKING_DEBUFF`] trigger controlled by
/// `attacker_ctl`, whose source is `attacker`, the creature with flanking
/// (CR 113.7), giving `blocker` -1/-1 until end of turn.
pub fn pend_flanking<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    attacker_ctl: u8,
    attacker: u32,
    blocker: u32,
) -> Result<(), TrigError> {
    let batch = next_batch(g)?;
    pend::<J, L, G>(
        g,
        d,
        log,
        attacker_ctl,
        (attacker, blocker),
        FLANKING_DEBUFF,
        batch,
    )
}

/// CR 702.154a: pends one [`ENLIST_PUMP`] trigger controlled by `ctl`, whose
/// source is `attacker`, the creature with enlist (CR 113.7), and whose one
/// event-group member is `enlisted`, the creature tapped for it; once more for
/// each additional time it triggers (CR 603.2d).
pub fn pend_enlist<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn gx_view::derive::Program,
    ctl: u8,
    (attacker, enlisted): (u32, u32),
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let batch = next_batch(g)?;
    let ev = Event::new(K::Tap, batch).with_a(enlisted);
    for _ in 0..times(g, &*d, prog, attacker, &ev) {
        pend::<J, L, G>(g, d, log, ctl, (attacker, enlisted), ENLIST_PUMP, batch)?;
    }
    Ok(())
}

/// CR 702.147a: "When this creature attacks, sacrifice it at end of combat."
/// Pends one [`DECAYED_ATTACK`] trigger controlled by `seat` for the attacker
/// `ev` declares (its resolution makes the delayed sacrifice), and one more for
/// each additional time it triggers (CR 603.2d). One per attacker,
/// whatever its number of instances: a second sacrifice finds nothing left
/// (CR 113.2c). Assumes `d` holds fresh `chars`.
pub fn decayed_attacks<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
    ev: &Event,
    prog: &dyn gx_view::derive::Program,
) -> Result<(), TrigError>
where
    G::Derived: Buffer,
{
    let decayed =
        gx_state::store::resolve(g.regions().slots, gx_state::store::ObjRef::from_u32(ev.a))
            .is_some_and(|si| {
                chars::get(&d.view(), usize::from(si)).is_some_and(|e| chars::has(&e, kw::DECAYED))
            });
    // A mutant forgets the trigger: the attacker is never sacrificed.
    if !decayed && !gx_state::mutant::on("decayed-any-attacker")
        || gx_state::mutant::on("decayed-no-attack-trigger")
    {
        return Ok(());
    }
    let batch = next_batch(g)?;
    for _ in 0..times(g, &*d, prog, ev.a, ev) {
        pend::<J, L, G>(g, d, log, seat, (ev.a, 0), DECAYED_ATTACK, batch)?;
    }
    Ok(())
}

/// Engine point (CR 702.83a): exalted hears every player's lone attacker, not
/// only its controller's. Debug builds only.
#[cold]
fn exalted_point() -> bool {
    gx_state::mutant::on("exalted-any-controller")
}
