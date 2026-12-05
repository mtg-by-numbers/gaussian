//! `gx-core::act::entering::aura`: an Aura card entering the battlefield
//! other than by resolving as an Aura spell, with nothing it could enchant
//! (CR 303.4g).
//!
//! An Aura spell enters attached to its target (CR 608.3c: the resolution
//! stages an `Attach` row beside the move). Any other move of an Aura card
//! onto the battlefield carries no `Attach` row; when no permanent on the
//! battlefield is a legal object for its enchant ability (the attach
//! legality of `gx_view::sba_cand::attach::host_fits`: its enchant
//! restriction, "you control", protection), the Aura remains in its current
//! zone, or, from the stack, is put into its owner's graveyard instead
//! (303.4g). Staging drops or redirects the move before any replacement
//! sees it, so nothing moves and nothing triggers.
//!
//! Not built here: the choice of CR 303.4f when a legal object does exist
//! (such an Aura still enters unattached and the state-based check puts it
//! into its owner's graveyard, 704.5m); brief RS-303-4f. Enchant player is
//! not lowered, so every Aura enchants a permanent.
//!
//! Cost: [`is_entry`] is one face read per move onto the battlefield; the
//! legality walk ([`outcome`]) runs only for a batch that holds an Aura
//! card's move with no `Attach` row: one `chars` pull and one walk of the
//! battlefield.

use gx_state::event::emit::kind_of;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, status};
use gx_view::ce::part::attach;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use crate::replace::ReplError;

/// What staging does with one row (CR 303.4g).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Outcome {
    /// The row goes on as proposed.
    Keep,
    /// The Aura remains in its current zone: the row is dropped.
    Stay,
    /// The Aura was on the stack: it goes to this destination (its owner's
    /// graveyard, packed) instead of the battlefield.
    To(u32),
}

/// Whether non-`Create`, non-`Cease` `ZoneMove` `ev` puts an Aura card onto
/// the battlefield face up with no `Attach` row for the object it makes: the
/// moves [`outcome`] tests (CR 303.4g). A face-down entry is a 2/2 creature,
/// no Aura (CR 708.2a).
pub(super) fn is_entry<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    events: &[Event],
    ev: &Event,
) -> bool {
    if kind_of(ev.kind) != Some(K::ZoneMove)
        || ev.cause == Cause::Cease as u8
        || ev.cause == Cause::Create as u8
    {
        return false;
    }
    let r = g.regions();
    if zone::unpack_dest(ev.c()).0 != zone::battlefield(r.n) {
        return false;
    }
    let Some(s) =
        store::resolve(r.slots, ObjRef::from_u32(ev.a)).and_then(|si| r.slots.get(usize::from(si)))
    else {
        return false;
    };
    if s.status & status::FACE_DOWN != 0 && s.zone == zone::stack(r.n) {
        return false;
    }
    let face = super::enter_face_of(ev, s);
    if prog.face(s.card, face).attach != attach::AURA || super::turned_face_down(events, ev) {
        return false;
    }
    let me = super::made_ref(ev);
    !events
        .iter()
        .any(|r| kind_of(r.kind) == Some(K::Attach) && r.a == me)
}

/// What staging does with row `ev` of `events` (CR 303.4g): [`Outcome::Keep`]
/// for every row but an Aura card's move onto the battlefield ([`is_entry`])
/// when no permanent is a legal object for it to enchant, which stays where
/// it is or, from the stack, goes to its owner's graveyard. The Aura is
/// tested as it would enter: under the move's seat, else (from the stack) its
/// spell's controller, else its owner (CR 110.2a, 303.4f).
pub(super) fn outcome<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    events: &[Event],
    ev: &Event,
) -> Result<Outcome, ReplError>
where
    G::Derived: Buffer,
{
    if !is_entry(g, pcx.prog, events, ev) {
        return Ok(Outcome::Keep);
    }
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let v = d.view();
    let r = g.regions();
    let Some(si) = store::resolve(r.slots, ObjRef::from_u32(ev.a)).map(usize::from) else {
        return Ok(Outcome::Keep);
    };
    let (Some(s), Some(mut e)) = (r.slots.get(si).copied(), chars::get(&v, si)) else {
        return Ok(Outcome::Keep);
    };
    let from_stack = s.zone == zone::stack(r.n);
    let seat = if ev.seat() != SEAT_NONE {
        ev.seat()
    } else if from_stack {
        s.controller()
    } else {
        s.owner()
    };
    e.set_controller(seat);
    let bf = zone::battlefield(r.n);
    let any_host = zone::segment(r.order, r.zones, r.index, bf)
        .iter()
        .any(|&h| {
            let h = usize::from(h);
            let Some(hs) = r.slots.get(h) else {
                return false;
            };
            if hs.status & status::PHASED_OUT != 0 || h == si {
                return false;
            }
            let Some(he) = chars::get(&v, h) else {
                return false;
            };
            let host = ObjRef {
                slot: h as u16,
                incarnation: hs.incarnation,
            };
            let chosen = if chars::protection(&he) & chars::PROTECTION_CHOSEN != 0 {
                chars::chosen::marks_in(r.links, r.links_free, host.to_u32())
            } else {
                chars::chosen::Marks::EMPTY
            };
            gx_view::sba_cand::attach::host_fits(pcx.prog, &e, &he, chosen)
        });
    // The wrong engine lets the Aura enter with nothing to enchant.
    if any_host || gx_state::mutant::on("aura-enters-with-nothing-to-enchant") {
        return Ok(Outcome::Keep);
    }
    if from_stack {
        let gy = zone::graveyard(usize::from(s.owner()));
        return Ok(Outcome::To(zone::pack_dest(gy, Pos::Top)));
    }
    Ok(Outcome::Stay)
}
