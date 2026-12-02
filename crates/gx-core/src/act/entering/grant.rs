//! Entering-counter grants from permanents already on the battlefield
//! (CR 614.1c, 614.12, 122.6).
//!
//! When a permanent or token enters the battlefield under a seat's control,
//! each phased-in, face-up permanent that seat controls on the battlefield
//! whose face carries [`Grant`] records may add counters to the entering
//! object as it enters. Fixed grants add `n` counters; scaling grants
//! ([`Grant::per`]) add `n * count` for each phased-in permanent that seat
//! already controls matching `per_types` and `per_subtype`, read before the
//! entering batch is written so neither the entering object nor anything
//! entering with it is counted (CR 614.12).

use gx_prog::enter::Grant;
use gx_state::event::{EmitStore, Event};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Cause, status};
use gx_view::ce::part::{Program, copy_val};
use gx_view::chars::{self, ch_flag, has_subtype};
use gx_view::derive::{Buffer, PullCx, Source, View, ViewId};

use crate::replace::ReplError;

/// Accumulates `amount` of counter kind `kind` into `out` (at most two
/// distinct kinds, saturating `u8`; a third kind is dropped and
/// debug-asserted).
fn add_counter(out: &mut [(u8, u8); 2], kind: u8, amount: u8) {
    if amount == 0 {
        return;
    }
    for pair in out.iter_mut() {
        if pair.1 == 0 {
            *pair = (kind, amount);
            return;
        }
        if pair.0 == kind {
            pair.1 = pair.1.saturating_add(amount);
            return;
        }
    }
    debug_assert!(false, "entry grants produced more than two counter kinds");
}

/// Whether printed face `(types, subtypes)` meets grant `gr`.
fn matches_entering(types: u16, subtypes: &[u16], gr: &Grant) -> bool {
    (gr.types_any == 0 || types & gr.types_any != 0)
        && (gr.subtype == 0 || subtypes.contains(&gr.subtype))
}

/// The `(card, face, controller)` of the object slot `si` enters as for
/// `ZoneMove` `ev`, or `None` when it enters face down (CR 708.2, 614.12: no
/// subtypes).
fn entering_info<G: EmitStore + ?Sized>(g: &mut G, si: usize, ev: &Event) -> Option<(u16, u8, u8)> {
    let r = g.regions();
    if ev.cause == Cause::Create as u8 {
        return Some((ev.b as u16, (ev.b >> 16) as u8, (ev.b >> 24) as u8));
    }
    let slot = r.slots.get(si)?;
    if slot.status & status::FACE_DOWN != 0 && slot.zone == zone::stack(r.n) {
        return None;
    }
    Some((slot.card, super::enter_face_of(ev, slot), slot.controller()))
}

/// Counts phased-in battlefield permanents controlled by `ctl` (excluding
/// `entering_si`) whose layer types meet `gr.per_types` (0: any) and that have
/// `gr.per_subtype` (0: any).
fn count_per(
    bf: &[u16],
    slots: &[Slot],
    ch: &View<'_>,
    prog: &dyn Program,
    ctl_and_skip: (u8, usize),
    gr: &Grant,
) -> u8 {
    let (ctl, entering_si) = ctl_and_skip;
    let mut n = 0u8;
    for &raw in bf {
        let idx = usize::from(raw);
        if idx == entering_si {
            continue;
        }
        let Some(s) = slots.get(idx) else {
            continue;
        };
        if s.status & status::PHASED_OUT != 0 {
            continue;
        }
        let Some(e) = chars::get(ch, idx) else {
            continue;
        };
        if e.controller() != ctl {
            continue;
        }
        if gr.per_types != 0 && chars::types(&e) & gr.per_types == 0 {
            continue;
        }
        if gr.per_subtype != 0 && !has_subtype(prog, &e, gr.per_subtype) {
            continue;
        }
        n = n.saturating_add(1);
    }
    n
}

/// Entering counters granted to slot `si` (moved onto the battlefield by
/// `ZoneMove` `ev`, `Cause::Create` included) by phased-in, face-up permanents
/// its controller already controls on the battlefield (CR 614.1c, 614.12,
/// 122.6). Returns at most two `(counter_id, amount)` pairs (`amount == 0`
/// for unused slots).
pub(super) fn counters<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    si: usize,
    ev: &Event,
) -> Result<[(u8, u8); 2], ReplError>
where
    G::Derived: Buffer,
{
    let Some((card, face, ctl)) = entering_info(g, si, ev) else {
        return Ok([(0, 0); 2]);
    };
    let prog = pcx.prog;
    let entering_types = prog.face(card, face).types;
    let entering_subtypes = prog.subtypes(card, face);

    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let r = g.regions();
    let ch = d.view();
    let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    let mut out = [(0u8, 0u8); 2];

    for &raw in bf {
        let src_si = usize::from(raw);
        if src_si == si {
            continue;
        }
        let Some(src) = r.slots.get(src_si) else {
            continue;
        };
        if src.status & (status::PHASED_OUT | status::FACE_DOWN) != 0 {
            continue;
        }
        let Some(e) = chars::get(&ch, src_si) else {
            continue;
        };
        if e.controller() != ctl || e.flags & ch_flag::LOST_ALL != 0 {
            continue;
        }
        let src_face = copy_val::face(e.copy);
        if src_face & copy_val::PROFILE != 0 {
            continue;
        }
        let src_card = copy_val::card(e.copy);
        let grants = prog.entry_grants(src_card, chars::printed_face(prog, src_card, src_face));
        for gr in grants {
            if gr.n == 0 || !matches_entering(entering_types, &entering_subtypes, gr) {
                continue;
            }
            let amount = if gr.per() {
                let c = count_per(bf, r.slots, &ch, prog, (ctl, si), gr);
                gr.n.saturating_mul(c)
            } else {
                gr.n
            };
            add_counter(&mut out, gr.counter, amount);
        }
    }
    Ok(out)
}
