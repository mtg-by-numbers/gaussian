//! Store-editing helpers for `mutant::cr2_status` (phasing, suspect, Ring-bearer,
//! and delayed Ascend fixtures).

use super::super::super::{Game, Layout};
use super::super::Before;
use crate::run::Refusal;
use gx_core::control::combat::require::{is_ring_bearer, is_suspect};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;

/// Copies a live suspect or Ring-bearer record onto any newly created
/// battlefield token with the same card id (CR 701.60b, 701.54b broken).
pub(super) fn copy_ce<G: Layout>(
    g: &mut Game<G>,
    b: &Before,
    pred: fn(&gx_view::ce::part::Part) -> bool,
) -> Result<(), Refusal> {
    let mut add: Vec<(u32, CeRecord)> = Vec::new();
    {
        let r = g.g.regions();
        let bf = zone::battlefield(r.n);
        let mut marked: Vec<(u16, CeRecord)> = Vec::new();
        for (k, rec) in r.ce.iter().enumerate() {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if free
                || !g
                    .prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| pred(&p))
            {
                continue;
            }
            if let Some(si) = gx_state::store::resolve(r.slots, ObjRef::from_u32(rec.scope))
                && let Some(s) = r.slots.get(usize::from(si))
                && s.zone == bf
            {
                marked.push((s.card, *rec));
            }
        }
        for (i, s) in r.slots.iter().enumerate() {
            let was_bf = b
                .slots
                .get(i)
                .is_some_and(|o| o.zone == bf && o.incarnation == s.incarnation);
            if s.zone != bf || was_bf || s.status & status::TOKEN == 0 {
                continue;
            }
            if let Some((_, rec)) = marked.iter().find(|(card, _)| *card == s.card) {
                let obj = ObjRef {
                    slot: i as u16,
                    incarnation: s.incarnation,
                }
                .to_u32();
                add.push((obj, *rec));
            }
        }
    }
    for (obj, mut rec) in add {
        rec.scope = obj;
        rec.until = obj;
        emit_ce_add(g, &rec)?;
    }
    Ok(())
}

/// Every live Ring-bearer `CeRecord` currently in the store.
pub(super) fn live_ring_bearers<G: Layout>(g: &mut Game<G>) -> Vec<CeRecord> {
    let r = g.g.regions();
    r.ce.iter()
        .enumerate()
        .filter_map(|(k, rec)| {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            (!free
                && g.prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| is_ring_bearer(&p)))
            .then_some(*rec)
        })
        .collect()
}

/// Re-adds any previously live Ring-bearer record that was dropped while its
/// bearer is still on the battlefield (CR 701.54a broken).
pub(super) fn restore_old_ring_bearers<G: Layout>(
    g: &mut Game<G>,
    was: &[CeRecord],
) -> Result<(), Refusal> {
    let now = live_ring_bearers(g);
    let mut restore = Vec::new();
    {
        let r = g.g.regions();
        let bf = zone::battlefield(r.n);
        for rec in was {
            let still_has = now.iter().any(|x| x.scope == rec.scope);
            let on_bf = gx_state::store::resolve(r.slots, ObjRef::from_u32(rec.scope))
                .and_then(|si| r.slots.get(usize::from(si)))
                .is_some_and(|s| s.zone == bf);
            if !still_has && on_bf {
                restore.push(*rec);
            }
        }
    }
    for rec in restore {
        emit_ce_add(g, &rec)?;
    }
    Ok(())
}

/// Clamps every seat's `ring_level` fact to 1 (CR 701.54c broken).
pub(super) fn clamp_ring_level<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let over: Vec<u8> = g
        .g
        .regions()
        .seat_facts
        .iter()
        .enumerate()
        .filter(|(_, f)| f.ring_level > 1)
        .map(|(i, _)| i as u8)
        .collect();
    for seat in over {
        g.emit(
            Event::new(EventKind::Designate, 0)
                .with_seat(seat)
                .with_c(u32::from(gx_state::facts::id::RING_LEVEL) | 1u32 << 8),
        )?;
    }
    Ok(())
}

/// If the top of the stack is a suspect spell targeting an already-suspected
/// permanent, returns `(spell_obj, ce_index, record)`.
pub(super) fn pending_repeat_suspect<G: Layout>(g: &mut Game<G>) -> Option<(u32, usize, CeRecord)> {
    let r = g.g.regions();
    let stack = zone::stack(r.n);
    let &top_si = zone::segment(r.order, r.zones, r.index, stack).last()?;
    let s = r.slots.get(usize::from(top_si))?;
    if !g.prog.part(s.stack_ability, 0).is_some_and(|p| is_suspect(&p)) {
        return None;
    }
    let at = usize::from(s.targets_at & 0x7FF).checked_sub(1)?;
    let target = r.targets.get(at)?.to_u32();
    let spell = ObjRef {
        slot: top_si,
        incarnation: s.incarnation,
    }
    .to_u32();
    for (k, rec) in r.ce.iter().enumerate() {
        let free = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        if !free
            && rec.scope == target
            && g.prog
                .part(rec.routine, rec.part)
                .is_some_and(|p| is_suspect(&p))
        {
            return Some((spell, k, *rec));
        }
    }
    None
}

/// When a repeat-suspect spell resolved, replaces the target's suspect record
/// with a freshly timestamped one (CR 701.60d broken).
pub(super) fn reapply_suspect<G: Layout>(
    g: &mut Game<G>,
    spell: u32,
    k: usize,
    rec: CeRecord,
) -> Result<(), Refusal> {
    let resolved = {
        let r = g.g.regions();
        let on_stack = gx_state::store::resolve(r.slots, ObjRef::from_u32(spell))
            .and_then(|si| r.slots.get(usize::from(si)))
            .is_some_and(|s| s.zone == zone::stack(r.n));
        let still_live = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) == 0);
        !on_stack && still_live
    };
    if !resolved {
        return Ok(());
    }
    g.emit(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
    emit_ce_add(g, &rec)
}

/// Emits `CeAdd` for `rec` into the first free CE record slot.
fn emit_ce_add<G: Layout>(g: &mut Game<G>, rec: &CeRecord) -> Result<(), Refusal> {
    let k = {
        let r = g.g.regions();
        (0..r.ce.len()).find(|&k| {
            r.ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0)
        })
    };
    let Some(k) = k else {
        return Ok(());
    };
    let mut words = [0u16; RECORD_WORDS];
    record_to_words(rec, &mut words);
    g.emit_with(Event::new(EventKind::CeAdd, 0).with_c(k as u32), &words)
        .map(|_| ())
}
