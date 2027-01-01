//! Resolving a triggered ability that has no compiled routine (08; CR 603.4, 608.2).

use super::*;

/// What [`resolve`] did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Resolved {
    /// The effect ran.
    Done,
    /// The intervening "if" was false: removed, nothing done (CR 603.4).
    Removed,
    /// The effect waits in a `Replace` frame (CR 616.1): the ability stays
    /// on the stack; the Resolve frame takes it off once the frame finishes
    /// (audit W4B-1).
    Suspended,
    /// The effect ran, and the `PopStack` waits in a `Replace` frame.
    Leaving,
}

/// The card whose definition stack ability `obj` names (CR 113.7a): its
/// live source's card; a departed source's from the LKI record the object
/// holds (D17, CR 608.2h); else a stale ObjRef to
/// a card, whose slot is never reused (01), names that card. A slot that
/// now holds a token, an ability or nothing may be a new object: none.
fn source_card(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    lki: &[gx_state::store::d01_store_identity_zones::Lki],
    obj: &gx_state::store::d01_store_identity_zones::Slot,
) -> u16 {
    use gx_state::event::push_ability::LKI_MASK;
    let source = obj.stack_source;
    let r = ObjRef::from_u32(source);
    let Some(s) = slots.get(r.slot as usize) else {
        return 0;
    };
    if s.incarnation == r.incarnation {
        return s.card;
    }
    let held = (obj.cast_flags & LKI_MASK)
        .checked_sub(1)
        .and_then(|row| lki.get(row as usize))
        .filter(|l| l.old == source);
    if let Some(l) = held {
        return gx_view::ce::part::copy_val::card(gx_view::chars::from_bytes(&l.chars_copy).copy);
    }
    let card = s.stack_source == 0 && s.status & zone::status::TOKEN == 0 && s.zone != zone::NONE;
    if card { s.card } else { 0 }
}

/// Whether the source of stack ability `obj` is no longer the object it was.
#[cold]
#[inline(never)]
fn source_gone(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    obj: &gx_state::store::d01_store_identity_zones::Slot,
) -> bool {
    let r = ObjRef::from_u32(obj.stack_source);
    slots
        .get(r.slot as usize)
        .is_none_or(|s| s.incarnation != r.incarnation)
}

/// The intervening "if" of the triggered ability on the stack at slot `si`,
/// checked again at resolution (CR 603.4): its source's card definition
/// ([`source_card`]) and its controller.
pub fn still_holds<G: Source + ?Sized, D: Buffer + ?Sized>(g: &G, d: &D, si: usize) -> bool {
    let f = g.facts();
    let Some(obj) = f.slots.get(si) else {
        return false;
    };
    if obj.stack_ability == inherent::SPEED_UP {
        return f
            .seats
            .get(usize::from(obj.controller()))
            .is_some_and(|s| s.speed < 4);
    }
    // Engine point (CR 715.2a, 603.3): a triggered ability needs its source
    // to be the same object when it resolves. Debug builds only.
    if gx_state::mutant::on("triggered-needs-its-source") && source_gone(f.slots, obj) {
        return false;
    }
    if obj.stack_ability & ABILITY_RECORD != 0 || inherent::is_inherent(obj.stack_ability) {
        return true;
    }
    let card = source_card(f.slots, f.lki, obj);
    let c = trig_index::stub::def(card, obj.stack_ability).map_or(condition::NONE, |x| x.condition);
    condition_holds(g, d, c, obj.controller())
}

/// The Resolve frame's hook for triggered ability `obj` on the stack:
/// checks the intervening "if" again (CR 603.4); when it holds, the stub
/// effect's events go through `act`; then the ability leaves the stack
/// (`PopStack` through `act`, CR 608.2n, D4). An effect that waits on a
/// replacement choice returns [`Resolved::Suspended`] with the ability
/// still on the stack: the caller keeps its frame and takes it off after
/// the `Replace` frame finishes (W4B-1, F3).
pub fn resolve<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    obj: ObjRef,
) -> Result<Resolved, crate::act::ActError>
where
    G::Derived: Buffer,
{
    let si = obj.slot as usize;
    // The intervening "if" reads `chars` as they are now (CR 603.4; F28).
    pcx.pull(&*g, d, ViewId::Chars)
        .map_err(|e| crate::act::ActError::Trigger(TrigError::Derive(e)))?;
    let holds = still_holds(&*g, &*d, si);
    if holds {
        // CR 701.54c (level 3), 702.147a: schedule the once-only end-of-combat
        // sacrifice delayed trigger for the creature (`stack_source`).
        let special = g
            .regions()
            .slots
            .get(si)
            .map(|s| (s.stack_ability, s.stack_source, s.controller()));
        if let Some((
            cause @ (inherent::RING_BLOCKED_SAC | keyword::DECAYED_ATTACK),
            blocker,
            ctl,
        )) = special
        {
            let rec = Delayed {
                source: blocker,
                named: 0,
                routine: if cause == keyword::DECAYED_ATTACK {
                    inherent::DECAYED_SAC
                } else {
                    inherent::RING_EOC_SAC
                },
                subject_filter: 0,
                named_lki: NO_LKI,
                expires: u16::MAX,
                kind: K::StepBegin as u8,
                qualifier: crate::control::step::id::END_COMBAT + 1,
                controller: ctl,
                flags: 1,
                player: 0,
                reserve: 0,
                number: 0,
            };
            let batch =
                next_batch(g).map_err(|e| crate::act::ActError::Trigger(TrigError::Emit(e)))?;
            delay::<J, L, G>(g, d, log, &rec, batch).map_err(crate::act::ActError::Trigger)?;
        } else if let Some((keyword::EXALTED_PUMP, _, _)) = special {
            keyword::resolve_pt_mod::<J, L, G>(g, d, log, si, 1, 1)
                .map_err(crate::act::ActError::Trigger)?;
        } else if let Some((keyword::ENLIST_PUMP, _, _)) = special {
            keyword::resolve_enlist::<J, L, G>(g, d, log, si)
                .map_err(crate::act::ActError::Trigger)?;
        } else if let Some((keyword::FLANKING_DEBUFF, _, _)) = special {
            keyword::resolve_pt_mod::<J, L, G>(g, d, log, si, -1, -1)
                .map_err(crate::act::ActError::Trigger)?;
        } else {
            let mut ev = [Event::ZERO; 8];
            let n = allowed(g, &*d, pcx.prog, si, &mut ev);
            // CR 121.2a, 616.1g: a draw is one instruction, whose place an effect may take.
            if let Some(e) = ev.iter_mut().take(n).find(|e| e.kind == K::Draw as u8)
                && let Some(whole) = crate::replace::whole_draw(g, d, pcx, (e.seat(), 1))?
            {
                *e = whole;
            }
            let rows = ev.get(..n).unwrap_or(&[]);
            if !rows.is_empty()
                && let crate::act::Acted::Suspended { .. } =
                    crate::act::act::<J, L, G>(g, d, log, pcx, rows, &[], &[])?
            {
                return Ok(Resolved::Suspended);
            }
        }
    }
    let pop = Event::new(K::PopStack, 0)
        .with_a(obj.to_u32())
        .with_cause(Cause::Resolve as u8);
    if let crate::act::Acted::Suspended { .. } =
        crate::act::act::<J, L, G>(g, d, log, pcx, &[pop], &[], &[])?
    {
        return Ok(Resolved::Leaving);
    }
    Ok(if holds {
        Resolved::Done
    } else {
        Resolved::Removed
    })
}

/// [`effect`], or nothing when it makes a player the monarch who can't become it (CR 101.2, 726.2): whoever is the
/// monarch stays it.
fn allowed<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn Program,
    si: usize,
    out: &mut [Event],
) -> usize
where
    G::Derived: Buffer,
{
    let n = effect(g, si, out);
    let crown = u32::from(gx_state::event::designation::MONARCH);
    let to = (n.checked_sub(1).and_then(|k| out.get(k)))
        .filter(|e| e.kind == K::Designate as u8 && e.c() == crown)
        .map(Event::seat);
    let barred = |s| {
        let kind = gx_prog::player_rule::kind::CANT_BECOME_MONARCH;
        crate::control::player_rules::binds(prog, g, &d.view(), (s, kind))
    };
    let kept = prog.has_player_rules() && crate::exec::crown_can_be_barred();
    if kept && to.is_some_and(barred) { 0 } else { n }
}

/// The stub effect of the ability at slot `si` as proposed events.
fn effect<G: EmitStore + ?Sized>(g: &mut G, si: usize, out: &mut [Event]) -> usize {
    use trig_index::stub::effect as fx;
    let r = g.regions();
    let n = r
        .header
        .seat_fields
        .first()
        .map_or(r.n, |&k| usize::from(k).clamp(1, r.n));
    let Some(obj) = r.slots.get(si).copied() else {
        return 0;
    };
    let card = source_card(r.slots, r.lki, &obj);
    let ctl = obj.controller();
    // A seat that left the game is no opponent (CR 800.4a, F15).
    let left = r
        .header
        .seat_fields
        .get(core::mem::offset_of!(
            gx_state::store::d13_multiplayer::SeatHeader,
            left
        ))
        .copied()
        .unwrap_or(0);
    let code = trig_index::stub::def(card, obj.stack_ability).map_or(0, |x| x.effect);
    let mut k = 0;
    let mut put = |e: Event| {
        if let Some(x) = out.get_mut(k) {
            *x = e;
            k += 1;
        }
    };
    // An inherent triggered ability (CR 726.2, 727.2, 701.54c): monarch draw
    // or steal, initiative steal, or Ring level 3/4 effects.
    if obj.stack_source == gx_state::event::emit::SOURCELESS
        || inherent::is_inherent(obj.stack_ability)
    {
        return inherent::resolve_effect(r.slots, r.seats, n, left, r.turn_plan.turn_no, &obj, out);
    }
    match code {
        fx::DRAIN_1 => {
            for s in (0..n as u8).filter(|&s| s != ctl && left & (1 << (s & 7)) == 0) {
                put(Event::new(K::LoseLife, 0).with_seat(s).with_b(1));
            }
        }
        fx::GAIN_1 => put(Event::new(K::GainLife, 0).with_seat(ctl).with_b(1)),
        fx::DRAW_1 => put(Event::new(K::Draw, 0).with_seat(ctl)),
        _ => {}
    }
    k
}
