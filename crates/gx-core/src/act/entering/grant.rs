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
//! entering with it is counted (CR 614.12). An object entering face down
//! (or a token copying a face-down profile) meets grants as a 2/2 creature
//! with no subtypes (CR 708.2a, 707.2), while a face-up changeling is every
//! creature type (CR 702.73a). Grants are read for the seat the entering
//! object will be controlled by (CR 614.12): the resolving spell's controller
//! from the stack, the card's owner otherwise, exactly as
//! `gx_state::zone::reset_transient` writes it (CR 110.2a, 608.3). Its own
//! entry's and the granted counters accumulate per kind ([`Counters`], CR
//! 122.6).

use gx_prog::enter::Grant;
use gx_prog::filter::Subtypes;
use gx_state::event::{EmitStore, Event};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Cause, status};
use gx_view::ce::part::{Program, copy_val};
use gx_view::chars::{self, ch_flag, has_subtype, kw};
use gx_view::derive::{Buffer, PullCx, Source, View, ViewId};

use crate::replace::ReplError;

/// Entering counters for one object: up to [`KINDS`] distinct
/// `(counter_id, amount)` pairs, unused cells `(0, 0)` after the used ones.
/// Amounts are `u16` so merging the own entry's and the granted counters of
/// one kind loses none (`AddCounters` carries 24 bits of amount).
pub(super) type Counters = [(u8, u16); KINDS];

/// The distinct counter kinds one entering object can receive in one entry
/// (its own entry's and every grant's, CR 122.6, 614.1c).
pub(super) const KINDS: usize = 8;

/// Accumulates `amount` of counter kind `kind` into `out`, merging equal
/// kinds (saturating `u16`; CR 122.6: one event puts them all). A kind past
/// [`KINDS`] distinct ones is a counted capacity stall
/// ([`ReplError::Staging`]), never a dropped kind.
pub(super) fn add_counter(out: &mut Counters, kind: u8, amount: u16) -> Result<(), ReplError> {
    if amount == 0 {
        return Ok(());
    }
    for pair in out.iter_mut() {
        if pair.1 == 0 {
            *pair = (kind, amount);
            return Ok(());
        }
        if pair.0 == kind {
            pair.1 = pair.1.saturating_add(amount);
            return Ok(());
        }
    }
    Err(ReplError::Staging)
}

/// The characteristics an object enters with, as entry grants test them
/// (CR 614.12: as it would exist on the battlefield).
#[derive(Clone, Copy)]
pub(super) struct Entering {
    /// Card types.
    types: u16,
    /// Subtype ids (empty cells 0).
    subtypes: Subtypes,
    /// Whether the face has changeling (CR 702.73a): every creature type.
    changeling: bool,
    /// The seat that will control it.
    ctl: u8,
}

impl Entering {
    /// Face-down profile `profile` under `ctl` (CR 708.2a, 701.58a): a 2/2
    /// creature with no subtypes and no abilities, changeling included.
    fn face_down(prog: &dyn Program, profile: u8, ctl: u8) -> Self {
        Self {
            types: prog.face_down(profile).types,
            subtypes: [0; 4],
            changeling: false,
            ctl,
        }
    }

    /// Printed face `face` of `card` under `ctl`.
    fn face(prog: &dyn Program, (card, face): (u16, u8), ctl: u8) -> Self {
        let printed = prog.face(card, face);
        Self {
            types: printed.types,
            subtypes: prog.subtypes(card, face),
            changeling: printed.keywords & kw::CHANGELING != 0,
            ctl,
        }
    }
}

/// Whether entering characteristics `e` meet grant `gr`: a bare subtype
/// grant also meets a face-up changeling entering, which is every creature
/// type (CR 702.73a), exactly as [`has_subtype`] counts one.
fn matches_entering(e: &Entering, prog: &dyn Program, gr: &Grant) -> bool {
    (gr.types_any == 0 || e.types & gr.types_any != 0)
        && (gr.subtype == 0
            || e.subtypes.contains(&gr.subtype)
            || (gr.subtype != 0 && e.changeling && prog.is_creature_subtype(gr.subtype)))
}

/// What the object slot `si` enters as for `ZoneMove` `ev` (CR 614.12):
/// face down (CR 708.2a: a 2/2 creature with no subtypes) when it is a
/// face-down spell leaving the stack (CR 708.4), when `down` names the
/// profile of the `TurnFaceDown` paired with the move (CR 701.40a,
/// 701.58a), or when a token copies a face-down permanent's profile
/// (`copy_val::PROFILE`, CR 707.2); else its printed face.
pub(super) fn entering_info<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    si: usize,
    ev: &Event,
    down: Option<u8>,
) -> Option<Entering> {
    if ev.cause == Cause::Create as u8 {
        let (card, face, ctl) = (ev.b as u16, (ev.b >> 16) as u8, (ev.b >> 24) as u8);
        if face & copy_val::PROFILE != 0 {
            return Some(Entering::face_down(prog, face & !copy_val::PROFILE, ctl));
        }
        return Some(Entering::face(prog, (card, face), ctl));
    }
    let r = g.regions();
    let slot = r.slots.get(si)?;
    // CR 110.2a, 608.3: the seat the move makes the controller is the one
    // `zone::reset_transient` writes — the resolving spell's controller from
    // the stack, the card's owner for every other move. Grants are tested
    // against it (CR 614.12: as it would exist on the battlefield).
    let ctl = if slot.zone == zone::stack(r.n) {
        slot.controller()
    } else {
        slot.owner()
    };
    if slot.status & status::FACE_DOWN != 0 && slot.zone == zone::stack(r.n) {
        return Some(Entering::face_down(prog, slot.down, ctl));
    }
    if let Some(profile) = down {
        return Some(Entering::face_down(prog, profile, ctl));
    }
    let face = super::enter_face_of(ev, slot);
    Some(Entering::face(prog, (slot.card, face), ctl))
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

/// Adds to `out` the entering counters granted to slot `si`, entering as
/// `ent` ([`entering_info`]), by phased-in, face-up permanents its controller
/// already controls on the battlefield (CR 614.1c, 614.12, 122.6), and
/// returns it.
pub(super) fn counters<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (si, ent): (usize, &Entering),
    mut out: Counters,
) -> Result<Counters, ReplError>
where
    G::Derived: Buffer,
{
    let prog = pcx.prog;
    let ctl = ent.ctl;
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let r = g.regions();
    let ch = d.view();
    let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));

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
            if gr.n == 0 || !matches_entering(ent, prog, gr) {
                continue;
            }
            let amount = if gr.per() {
                let c = count_per(bf, r.slots, &ch, prog, (ctl, si), gr);
                u16::from(gr.n).saturating_mul(u16::from(c))
            } else {
                u16::from(gr.n)
            };
            add_counter(&mut out, gr.counter, amount)?;
        }
    }
    Ok(out)
}
