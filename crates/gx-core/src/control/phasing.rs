//! Phasing at the untap step (CR 502.1, 610.4a, 702.26): the first turn-based
//! action of the untap step, before the permanents untap (CR 502.3).
//!
//! [`untap`] proposes one event batch: every phased-in permanent with
//! phasing the active seat controls phases out, and every phased-out
//! permanent that phased out under the active seat's control phases in, all
//! simultaneously (702.26a). An Aura, Equipment or Fortification attached to
//! a permanent that phases out phases out with it, indirectly (702.26g), and
//! one that phased out indirectly phases in only with its host, never by
//! itself (702.26g). A permanent phased out "until" an event waits for that
//! event, not the untap step or its host phasing in (610.4a). The phasing
//! event changes no zone and no control (702.26d), so nothing here is a zone
//! change.
//!
//! Cost: one walk over the battlefield, one `chars` pull and a staged event
//! per object that phases; a game with no phasing permanent stages nothing.

use super::step::{propose, stage};
use super::{Ctx, GameStore, StepError, choose};
use gx_state::event::emit::attached_to;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

/// What the walk reads of one battlefield slot.
struct Seen {
    slot: u16,
    status: u16,
    base: u8,
    /// The slot a phased-out object is attached to, if it is attached to a
    /// phased-out permanent (it then phased out indirectly, 702.26g).
    under_phased_host: bool,
}

/// Whether an object with attachment ref `attached` is attached to a
/// battlefield permanent that is phased out (CR 702.26g).
fn host_phased_out(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    bf: u8,
    attached: u32,
) -> bool {
    gx_state::store::resolve(slots, ObjRef::from_u32(attached))
        .and_then(|h| slots.get(usize::from(h)))
        .is_some_and(|h| h.zone == bf && h.status & status::PHASED_OUT != 0)
}

/// Whether slot `si` is attached to a battlefield permanent that is phased out
/// (CR 702.26g: an attachment under a phased-out host phased out indirectly and
/// cannot phase in by itself).
pub(crate) fn under_phased_host<G: EmitStore + ?Sized>(g: &mut G, si: usize) -> bool {
    let r = g.regions();
    let Some(s) = r.slots.get(si) else {
        return false;
    };
    host_phased_out(r.slots, zone::battlefield(r.n), s.attached)
}

/// The slot at entry `i` of the battlefield `bf`.
fn seen<G: EmitStore>(g: &mut G, bf: u8, i: usize) -> Option<Seen> {
    let r = g.regions();
    let slot = *zone::segment(r.order, r.zones, r.index, bf).get(i)?;
    let s = r.slots.get(slot as usize)?;
    let under_phased_host = host_phased_out(r.slots, bf, s.attached);
    Some(Seen {
        slot,
        status: s.status,
        base: s.controller(),
        under_phased_host,
    })
}

/// Stages `kind` for the object in `slot` unless the batch already has it.
fn put<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: &mut usize,
    kind: K,
    slot: u16,
) -> Result<(), StepError> {
    let (obj, dup) = {
        let r = cx.g.regions();
        let o = ObjRef {
            slot,
            incarnation: r.slots.get(usize::from(slot)).map_or(0, |s| s.incarnation),
        };
        let dup = cx
            .env
            .staged
            .get(..*n)
            .is_some_and(|rows| rows.iter().any(|e| e.a == o.to_u32()));
        (o, dup)
    };
    if !dup {
        stage(cx, *n, Event::new(kind, 0).with_a(obj.to_u32()))?;
        *n += 1;
    }
    Ok(())
}

/// The attachments of `host` whose status has `PHASED_OUT` equal to `out`,
/// as slots (at most eight; a host with more keeps the rest as they are).
fn attachments<G: EmitStore>(g: &mut G, host: u16, out: bool, into: &mut [u16; 8]) -> usize {
    let r = g.regions();
    let mut k = 0;
    for x in attached_to(r.slots, usize::from(host)) {
        let phased = r
            .slots
            .get(x)
            .is_some_and(|s| s.status & status::PHASED_OUT != 0);
        if phased == out
            && let Some(c) = into.get_mut(k)
        {
            *c = x as u16;
            k += 1;
        }
    }
    k
}

/// CR 502.1: the active seat's permanents phase out and in, as one batch.
pub(super) fn untap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let a = super::step::active(cx.g);
    if !choose::has(cx.live_mask(), a) {
        return Ok(());
    }
    let bf = zone::battlefield(cx.layout_seats());
    cx.pull(ViewId::Chars)?;
    let mut n = 0;
    let mut i = 0;
    while let Some(s) = seen(cx.g, bf, i) {
        i += 1;
        if s.status & status::PHASED_OUT != 0 {
            // 702.26a: it phased out under this seat's control (the base
            // controller is unchanged while it is out, 702.26d); 702.26g: an
            // indirectly phased-out permanent waits for its host; 610.4a: one
            // phased out "until" an event waits for that event, not untap.
            if usize::from(s.base) != usize::from(a)
                || s.under_phased_host
                || phased_until(cx.g, s.slot)
            {
                continue;
            }
            put(cx, &mut n, K::PhaseIn, s.slot)?;
            let mut at = [0u16; 8];
            let k = attachments(cx.g, s.slot, true, &mut at);
            for x in at.iter().take(k) {
                if !phased_until(cx.g, *x) {
                    put(cx, &mut n, K::PhaseIn, *x)?;
                }
            }
        } else {
            let phasing = chars::get(&cx.d.view(), usize::from(s.slot))
                .is_some_and(|e| e.controller() == a && chars::has(&e, chars::kw::PHASING));
            if !phasing {
                continue;
            }
            put(cx, &mut n, K::PhaseOut, s.slot)?;
            let mut at = [0u16; 8];
            let k = attachments(cx.g, s.slot, false, &mut at);
            for x in at.iter().take(k) {
                put(cx, &mut n, K::PhaseOut, *x)?;
            }
        }
    }
    propose(cx, 0, n)?;
    Ok(())
}

/// Whether `slot` is named by a live "until" phase-out delayed record
/// (CR 610.4a: waits for its own event, not untap or a host phasing in).
pub(crate) fn phased_until<G: EmitStore + ?Sized>(g: &mut G, slot: u16) -> bool {
    let r = g.regions();
    if super::step::none_used(r.delayed_free, r.delayed.len()) {
        return false;
    }
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return false;
    };
    let obj = ObjRef {
        slot,
        incarnation: s.incarnation,
    }
    .to_u32();
    r.delayed.iter().enumerate().any(|(i, d)| {
        r.delayed_free
            .get(i / 32)
            .is_some_and(|w| w & (1 << (i % 32)) == 0)
            && d.flags & crate::trigger::link::PHASE_UNTIL != 0
            && d.named == obj
    })
}

/// Live "until" phase-out delayed row indices naming `obj` (CR 610.4a),
/// written into `out` (at most eight). Fast-paths to `0` when no delayed
/// records are in use.
pub(crate) fn phase_until_rows<G: EmitStore + ?Sized>(
    g: &mut G,
    obj: u32,
    out: &mut [u16; 8],
) -> usize {
    let r = g.regions();
    if super::step::none_used(r.delayed_free, r.delayed.len()) {
        return 0;
    }
    let mut k = 0;
    for (i, d) in r.delayed.iter().enumerate() {
        if r.delayed_free
            .get(i / 32)
            .is_some_and(|w| w & (1 << (i % 32)) == 0)
            && d.flags & crate::trigger::link::PHASE_UNTIL != 0
            && d.named == obj
            && let Some(slot) = out.get_mut(k)
        {
            *slot = i as u16;
            k += 1;
        }
    }
    k
}
