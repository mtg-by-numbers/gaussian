//! `gx-blob::codec::lone`: the event object a triggered ability names in its `choice_at`
//! (`stack_word::lone`, 08 "Event group"; #6576), checked before a store takes a blob.

use super::check::{read, region};
use super::{CodecError, Invalid, Section};
use gx_state::event::emit::{NO_LKI, ability_tag_run, decode_group, lone_choice_at, stack_word};
use gx_state::event::push_ability::ACTIVATED;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d08_triggers::Pending;
use gx_state::zone;

/// The entries of the largest targets pool.
const ENTRIES: usize = gx_state::store::n8::S / 2;
/// The words of the largest choices pool.
const WORDS: usize = gx_state::store::n8::S / 4;

/// Word `i` of a section of `u32`s.
fn word(b: &[u8], i: usize) -> Option<u32> {
    let b = b.get(4 * i..4 * i + 4)?;
    Some(u32::from_le_bytes(b.try_into().ok()?))
}

/// Whether bit `i` of a free mask is clear; out of range reads as free.
fn used(mask: &[u8], i: usize) -> bool {
    word(mask, i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0)
}

/// Counts one holder of each entry of the run `at` names.
fn hold(held: &mut [u8; ENTRIES], at: u16) {
    let Some((first, n)) = stack_word::run(at) else {
        return;
    };
    for h in held.iter_mut().skip(first).take(n) {
        *h = h.saturating_add(1);
    }
}

/// Counts holders of every targets-pool entry across all slots and live pending rows.
fn count_holders(
    bytes: &[u8],
    sections: &[Section],
    slots: &[[u8; Slot::SIZE]],
    seats: usize,
) -> Result<[u8; ENTRIES], CodecError> {
    let part = |name| region(bytes, sections, name);
    let mut choices = [0u32; WORDS];
    for (dst, b) in choices.iter_mut().zip(part("choices").as_chunks::<4>().0) {
        *dst = u32::from_le_bytes(*b);
    }
    let mut held = [0u8; ENTRIES];
    for b in slots {
        let s = [read(Slot::ZERO, b)?];
        let [slot] = &s;
        hold(&mut held, slot.targets_at);
        let triggered = slot.stack_source != 0 && slot.cast_flags & ACTIVATED == 0;
        if let Some((w, n)) = ability_tag_run(&s, &choices, 0).filter(|_| triggered) {
            let group = w.into_iter().take(n).find_map(decode_group);
            hold(&mut held, group.map_or(0, |(at, _)| at));
        }
    }
    let (_, mask_bytes) = crate::schema::pending_dims(seats as u8);
    let rows = part("pending")
        .get(mask_bytes..)
        .unwrap_or(&[])
        .as_chunks::<{ Pending::SIZE }>()
        .0;
    for b in rows {
        hold(&mut held, read(Pending::ZERO, b)?.group_at);
    }
    Ok(held)
}

/// Every lone word is of a triggered ability on the stack and names an entry of the targets pool
/// in use, that nothing else holds: no other ability's group, no object's targets, no trigger that
/// waits. The entry is a last-known-information row in use exactly when the word says so. A
/// triggered ability about one object alone must use this form, never a one-word `choices` run.
///
/// Cost: one read of `choice_at` per slot; the holders are counted only when one is lone.
pub(super) fn check(bytes: &[u8], sections: &[Section], seats: usize) -> Result<(), CodecError> {
    let part = |name| region(bytes, sections, name);
    let slots = part("slots").as_chunks::<{ Slot::SIZE }>().0;
    let at = core::mem::offset_of!(Slot, choice_at);
    let choice = |b: &[u8; Slot::SIZE]| Some(u16::from_le_bytes([*b.get(at)?, *b.get(at + 1)?]));
    let lone = |b: &[u8; Slot::SIZE]| stack_word::lone_of(choice(b)?);
    let choices_bytes = part("choices");
    let mut any_lone = false;
    for (k, b) in slots.iter().enumerate() {
        let Some(w) = choice(b) else {
            continue;
        };
        if stack_word::lone_of(w).is_some() {
            any_lone = true;
        } else if let Some((first, 1)) = stack_word::run(w)
            && word(choices_bytes, first).is_some_and(|cw| lone_choice_at(cw).is_some())
        {
            let s = read(Slot::ZERO, b)?;
            if s.stack_source != 0 && s.cast_flags & ACTIVATED == 0 {
                return Err(CodecError::Invalid(Invalid::LoneGroup { slot: k }));
            }
        }
    }
    if !any_lone {
        return Ok(());
    }
    let held = count_holders(bytes, sections, slots, seats)?;
    for (k, b) in slots.iter().enumerate() {
        let Some((entry, lki, _)) = lone(b) else {
            continue;
        };
        let s = read(Slot::ZERO, b)?;
        let ok = s.zone == zone::stack(seats)
            && s.stack_source != 0
            && s.cast_flags & ACTIVATED == 0
            && used(part("targets_free"), entry)
            && held.get(entry) == Some(&1)
            && word(part("targets"), entry).is_some_and(|w| {
                let o = ObjRef::from_u32(w);
                match lki {
                    true => {
                        o.incarnation == 0
                            && o.slot != NO_LKI
                            && used(part("lki_free"), usize::from(o.slot))
                    }
                    false => o.incarnation != 0,
                }
            });
        if !ok {
            return Err(CodecError::Invalid(Invalid::LoneGroup { slot: k }));
        }
    }
    Ok(())
}
