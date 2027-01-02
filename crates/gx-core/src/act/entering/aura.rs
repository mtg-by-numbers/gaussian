//! `gx-core::act::entering::aura`: an Aura card entering the battlefield
//! other than by resolving as an Aura spell, with nothing it could enchant
//! (CR 303.4g).
//!
//! An Aura spell enters attached to its target (CR 608.3c: the resolution
//! asks [`fits`] and stages an `Attach` row beside the move). Any other move of an Aura card
//! onto the battlefield carries no `Attach` row; when no permanent on the
//! battlefield and no player is legal for its enchant ability (the attach
//! legality of `gx_view::sba_cand::attach::host_fits`: its enchant
//! restriction, "you control", protection), the Aura remains in its current
//! zone, or, from the stack, is put into its owner's graveyard instead
//! (303.4g). Staging drops or redirects the move before any replacement
//! sees it, so nothing moves and nothing triggers.
//!
//! When a legal object does exist, the player the Aura enters under chooses
//! what it enchants as it enters (CR 303.4f): staging puts a pending `Attach`
//! row ([`HOST_PENDING`]) right after the move, and the `Replace` frame's
//! entry stage asks it like an "as this enters, choose" mark
//! (`control::replace::entry`), offering every permanent [`fits`] accepts,
//! of any controller. The choice does not target: shroud and hexproof do not
//! stop it, protection does (CR 702.16c). The answer becomes the row's host.
//! An Aura that enchants a player is offered every player still in the game
//! that [`seat_fits`] accepts, by the same choice (CR 303.4f, 702.5d).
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
    /// A legal object exists: the row goes on, followed by a pending host row
    /// ([`host_row`]) its controller-to-be answers (CR 303.4f).
    Choose,
}

/// The host operand of a staged `Attach` row still waiting for the choice of
/// CR 303.4f: no live object has it (slot `0xFFFF`).
pub(crate) const HOST_PENDING: u32 = u32::MAX;

/// The tag `control::replace::entry` gives a pending host row among the
/// entry marks it asks: a frame-local tag, never a links-pool id.
pub(crate) const HOST_TAG: u16 = 0xFFFE;

/// The pending host row of the Aura `ZoneMove` `ev` makes (CR 303.4f).
pub(super) fn host_row<G: EmitStore + ?Sized>(g: &mut G, batch: u16, ev: &Event) -> Event {
    let me = if ev.cause == Cause::Create as u8 {
        super::made_ref_of(g, ev, usize::from(ObjRef::from_u32(ev.a).slot))
    } else {
        super::made_ref(ev)
    };
    Event::new(K::Attach, batch).with_a(me).with_b(HOST_PENDING)
}

/// Whether `ev` is a staged `Attach` row still waiting for its host
/// (CR 303.4f).
pub(crate) fn host_pending(ev: &Event) -> bool {
    kind_of(ev.kind) == Some(K::Attach) && ev.b == HOST_PENDING
}

/// Whether `ev` waits for a player or permanent that is chosen from a list made as it is asked: the host of an
/// Aura ([`host_pending`]), what an entering creature attacks (CR 508.4; `act::joins`), or the card that goes into a
/// library next (CR 401.4;
/// `act::placed`). All are asked under
/// [`HOST_TAG`].
pub(crate) fn object_pending(ev: &Event) -> bool {
    host_pending(ev) || crate::act::placed::is(ev) || crate::act::joins::asked(ev)
}

/// Whether seat `seat`, still in the game by the mask `live`, is a legal player
/// for the Aura `e` (its controller set as for [`fits`]) to enchant (CR 303.4f,
/// 702.5d). Engine point `aura-host-permanents-only`: wrong, no player is.
pub(crate) fn seat_fits(
    prog: &dyn Program,
    live: u8,
    e: &gx_state::store::d06_layers::ChEntry,
    seat: u8,
) -> bool {
    live & 1u8.checked_shl(u32::from(seat)).unwrap_or(0) != 0
        && gx_view::sba_cand::attach::player_host_fits(prog, e, seat)
        && !gx_state::mutant::on("aura-host-permanents-only")
}

/// The seats still in the game that have no protection from the Aura `e` of the object `me` (CR 303.4g,
/// 702.16c, 800.4a): the mask [`seat_fits`] takes.
pub(crate) fn open_seats<G: EmitStore + Source>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    (e, me): (&gx_state::store::d06_layers::ChEntry, u32),
) -> u8 {
    let barred = crate::control::player_rules::protected_seats(prog, g, v, &(*e, me));
    let at = core::mem::offset_of!(store::d13_multiplayer::SeatHeader, left);
    let left = (g.regions().header.seat_fields.get(at)).map_or(0, |b| *b);
    !(left | barred)
}

/// Whether the permanent in slot `h` is a legal object for the Aura `e`
/// (`e`'s controller already set to the one it enters under) to enchant:
/// phased in, not the Aura itself (`si`), and passing
/// `gx_view::sba_cand::attach::host_fits` (its enchant restriction, "you
/// control", protection; CR 303.4f, 702.16c).
pub(crate) fn fits<B: ?Sized>(
    r: &gx_state::event::emit::Regions<'_, B>,
    (v, patches): (
        &gx_view::derive::View<'_>,
        &[gx_state::store::d11_copy_faces::Patch],
    ),
    prog: &dyn Program,
    (si, e): (usize, &gx_state::store::d06_layers::ChEntry),
    h: usize,
) -> bool {
    let Some(hs) = r.slots.get(h) else {
        return false;
    };
    if hs.status & status::PHASED_OUT != 0 || h == si || hs.zone != zone::battlefield(r.n) {
        return false;
    }
    let Some(he) = chars::get(v, h) else {
        return false;
    };
    let host = ObjRef {
        slot: h as u16,
        incarnation: hs.incarnation,
    };
    let chosen = if chars::protection(&he) & chars::PROTECTION_CHOSEN != 0 {
        crate::chosen::choices(r).marks(host.to_u32())
    } else {
        chars::chosen::Marks::EMPTY
    };
    gx_view::sba_cand::attach::host_fits(prog, (r.slots, v, patches), (si, h), e, &he, chosen)
}

/// Whether non-`Create`, non-`Cease` `ZoneMove` `ev` puts an Aura card onto
/// the battlefield face up with no `Attach` row for the object it makes: the
/// moves [`outcome`] tests (CR 303.4g). A face-down entry is a 2/2 creature,
/// no Aura (CR 708.2a).
pub(crate) fn is_entry<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    events: &[Event],
    ev: &Event,
) -> bool {
    if kind_of(ev.kind) != Some(K::ZoneMove) || ev.cause == Cause::Cease as u8 {
        return false;
    }
    let r = g.regions();
    if zone::unpack_dest(ev.c()).0 != zone::battlefield(r.n) {
        return false;
    }
    if ev.cause == Cause::Create as u8 {
        // A created token (a copy of an Aura token): its face is the one the row
        // names (CR 707.2, 303.4f); it enters attached only if a row says so.
        let (card, face) = (ev.b as u16, (ev.b >> 16) as u8);
        if face & gx_view::ce::part::copy_val::PROFILE != 0
            || prog.face(card, face).attach != attach::AURA
        {
            return false;
        }
        let me = super::made_ref_of(g, ev, usize::from(ObjRef::from_u32(ev.a).slot));
        return !events
            .iter()
            .any(|r| kind_of(r.kind) == Some(K::Attach) && r.a == me);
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

/// Whether the Aura that the entry `ev` ([`is_entry`]) puts onto the battlefield would stay where it is, with
/// nothing to enchant (CR 303.4g): asked of a card that is offered for such a put, before the pick.
pub(crate) fn stays<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    Ok(matches!(
        decide(g, d, pcx, ev, None)?,
        Outcome::Stay | Outcome::To(_)
    ))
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
    decide(g, d, pcx, ev, None)
}

/// The entry of an Aura that enters as a copy with the value `v` under `seat`:
/// the copied face's types and colours, as protection and the enchant
/// restriction read them (CR 707.2, 303.4f, 702.16c).
pub(crate) fn copy_entry(
    prog: &dyn Program,
    v: u32,
    seat: u8,
) -> gx_state::store::d06_layers::ChEntry {
    use gx_view::ce::part::copy_val;
    let mut e = chars::face_entry(prog, copy_val::card(v), copy_val::face(v));
    e.copy = v;
    e.set_controller(seat);
    e
}

/// What staging does with the move `ev` of an object that enters as a copy
/// of the value `v` (`copy_val`; CR 707.5, 303.4f, 303.4g): [`Outcome::Keep`]
/// when that value's face is no Aura, else what [`outcome`] says of an Aura
/// with that face. The copy choice is answered after staging, so this is
/// asked once the answer is known, from the entry stage's restaging.
pub(super) fn after_copy<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
    v: u32,
) -> Result<Outcome, ReplError>
where
    G::Derived: Buffer,
{
    let face = gx_view::ce::part::copy_val::face(v);
    let card = gx_view::ce::part::copy_val::card(v);
    if pcx.prog.face(card, face).attach != attach::AURA {
        return Ok(Outcome::Keep);
    }
    decide(g, d, pcx, ev, Some(v))
}

/// The shared tail of [`outcome`] and [`after_copy`]: the Aura's legal
/// objects, read with the copy value `copy` in place of the object's own
/// when it enters as a copy.
fn decide<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
    copy: Option<u32>,
) -> Result<Outcome, ReplError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let v = d.view();
    let r = g.regions();
    let created = ev.cause == Cause::Create as u8;
    let (si, mut e, from_stack, seat, owner) = if created {
        // A created token has no slot contents yet: its face and creator are in the row.
        let (card, face) = (ev.b as u16, (ev.b >> 16) as u8);
        let seat = super::own::create_owner(ev);
        let e = chars::face_entry(pcx.prog, card, face);
        (
            usize::from(ObjRef::from_u32(ev.a).slot),
            e,
            false,
            seat,
            seat,
        )
    } else {
        let Some(si) = store::resolve(r.slots, ObjRef::from_u32(ev.a)).map(usize::from) else {
            return Ok(Outcome::Keep);
        };
        let (Some(s), Some(e)) = (r.slots.get(si).copied(), chars::get(&v, si)) else {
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
        (si, e, from_stack, seat, s.owner())
    };
    e.set_controller(seat);
    if let Some(v) = copy {
        e = copy_entry(pcx.prog, v, seat);
    }
    let open = open_seats(g, &v, pcx.prog, (&e, ev.a));
    let r = g.regions();
    let patches = &*r.patches;
    let bf = zone::battlefield(r.n);
    let any_host = zone::segment(r.order, r.zones, r.index, bf)
        .iter()
        .any(|&h| fits(&r, (&v, patches), pcx.prog, (si, &e), usize::from(h)))
        || (0..r.n as u8).any(|s| seat_fits(pcx.prog, open, &e, s));
    // The wrong engine lets the Aura enter with nothing to enchant.
    if any_host {
        // CR 303.4f: its controller-to-be chooses the host as it enters. The
        // wrong engine poses no choice, so the Aura enters unattached.
        if (created && gx_state::mutant::on("token-copy-host-not-chosen"))
            || (!created && copy.is_none() && gx_state::mutant::on("aura-host-not-chosen"))
            || (copy.is_some() && gx_state::mutant::on("aura-copy-host-not-chosen"))
        {
            return Ok(Outcome::Keep);
        }
        return Ok(Outcome::Choose);
    }
    if gx_state::mutant::on("aura-enters-with-nothing-to-enchant")
        || (copy.is_some() && gx_state::mutant::on("aura-copy-enters-with-nothing-to-enchant"))
    {
        return Ok(Outcome::Keep);
    }
    if from_stack {
        let gy = zone::graveyard(usize::from(owner));
        return Ok(Outcome::To(zone::pack_dest(gy, Pos::Top)));
    }
    Ok(Outcome::Stay)
}
