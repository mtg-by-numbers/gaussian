//! `gx-blob::canon::key`: steps 1 and 2 of canonical order (12 "Algorithms"),
//! ordered-zone positions and each slot's initial key (`key0`).

use super::{Parts, W};
use crate::schema::mix;
use gx_state::event::emit::{older_lone_group, stack_word};
use gx_state::facts as fw;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, END};

/// Step 1: each object's position in an ordered zone (library, graveyard,
/// stack: CR 401.2, 404.2, 405.1), `END` elsewhere.
pub(super) fn positions(p: &Parts<'_>, w: &mut W<'_>) {
    w.pos.fill(END);
    for z in 0..=u8::MAX {
        if !zone::repositions(z, p.n) {
            continue;
        }
        let seg = zone::header_of(p.index, z)
            .and_then(|h| p.zones.get(h))
            .and_then(|h| {
                let s = usize::from(h.start);
                p.order.get(s..s + usize::from(h.len))
            })
            .unwrap_or(&[]);
        for (i, &s) in seg.iter().enumerate() {
            if let Some(x) = w.pos.get_mut(usize::from(s)) {
                *x = i as u16;
            }
        }
    }
}

/// The spilled counters of `s`, hashed in chain order (kinds past three and
/// keyword counters; the stamp only as present or not, since it is ranked).
fn spilled(p: &Parts<'_>, s: &Slot) -> u64 {
    let mut h = 0;
    let mut at = s.spill;
    for _ in 0..p.counters.0.len() {
        let Some(c) = p.counters.0.get(usize::from(at)) else {
            break;
        };
        h = mix(h, u64::from(c.cell) | u64::from(c.stamp != 0) << 32);
        at = c.next;
    }
    h
}

/// Step 2: key0, what an object is alone (12 "Algorithms" step 2), packed
/// into six words plus its facts word. References, pool indexes and the
/// timestamp are left out: refinement and ranks carry them.
pub(super) fn key0(p: &Parts<'_>, s: &Slot, facts: u64, pos: u16) -> u64 {
    let run = stack_word::run(s.targets_at).map_or(0, |(_, n)| n as u64);
    // A lone event object in the form an older program wrote counts as this one's (#6576).
    let choice_at = older_lone_group(s, p.choices).map_or(s.choice_at, |(at, _)| at);
    let w = [
        u64::from(s.incarnation)
            | u64::from(s.card) << 16
            | u64::from(s.face) << 32
            | u64::from(s.zone) << 40
            | u64::from(s.bits_owner) << 48
            | u64::from(s.known) << 56,
        u64::from(s.status)
            | u64::from(s.damage) << 16
            | u64::from(s.cast_x) << 32
            | u64::from(s.cast_flags) << 48,
        u64::from(s.counters_0) | u64::from(s.counters_1) << 32,
        u64::from(s.counters_2) | u64::from(s.stack_ability) << 32 | run << 48,
        u64::from(choice_at)
            | u64::from(s.pile) << 16
            | u64::from(s.cast_as) << 32
            | u64::from(s.down) << 40
            | u64::from(s.cmdr) << 48
            | u64::from(s.ctl_base) << 56,
        u64::from(s.base) | u64::from(s.origin) << 32 | u64::from(pos) << 48,
    ];
    let mut h = w.iter().fold(0x6b65_7930, |h, x| mix(h, *x));
    // The trigger-record sweep's hint is engine bookkeeping, not game state:
    // game-equal stores give one blob (08 "Lifetimes").
    let facts = facts & !fw::MARK_SRC.mask();
    if facts != 0 {
        h = mix(h, facts);
    }
    if s.zone == zone::NONE {
        // A free slot's timestamp is not ranked: it stays in its bytes.
        h = mix(h, u64::from(s.timestamp));
    }
    match s.spill {
        END => h,
        _ => mix(h, spilled(p, s)),
    }
}

/// Step 2 (seat facts): mixes each seat's `ring_bearer` link into the named
/// slot's initial key so a ring-bearer is distinguished from an otherwise
/// identical permanent in canonical order.
pub(super) fn mark_seat_facts(p: &Parts<'_>, w: &mut W<'_>) {
    for (s, sf) in p.seat_facts.iter().enumerate().take(p.n) {
        if let Some(slot) = sf.ring_bearer.checked_sub(1)
            && let Some(k) = w.key.get_mut(usize::from(slot))
        {
            *k = mix(*k, mix(0x7269_6e67, s as u64));
        }
    }
}
