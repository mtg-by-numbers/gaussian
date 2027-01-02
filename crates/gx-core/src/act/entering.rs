//! The entering and transforming objects' own modifiers (07 "Algorithms",
//! CR 614.1c, 614.1d, 614.12, 122.6, 107.3m, 701.27i).
//!
//! Each `ZoneMove` onto the battlefield with `Program::entry` sets `TAPPED`
//! in `b` and inserts merged `AddCounters` rows naming the new object after
//! the move and any `Attach`/`TurnFaceDown` rows; `turn` stages counter and
//! mark rows on `SetFace` (transform or convert) naming the live permanent.
//!
//! `flags::TAPPED_IF` tests conditions via `trigger::cond::holds` before the
//! batch is written (CR 614.12), pulling `chars` only when needed.
//!
//! Permanents already on the battlefield may also grant entering counters to
//! *other* permanents and tokens their controller puts onto the battlefield
//! (`Program::entry_grants`, child module [`grant`]; CR 614.1c, 614.12, 122.6).
//! Each grant is tested on the entering face as it would exist — printed
//! characteristics with the battlefield's continuous effects applied
//! (`remove_all::project`, CR 614.12, 701.7b), a face-up changeling counts as
//! every creature type (CR 702.73a), and the seat tested is the one the move
//! makes the controller (the resolving spell's controller, else the owner;
//! CR 110.2a, 608.3); an object entering face down (a
//! face-down spell, a move turned face down, a token copying a face-down
//! profile) is a 2/2 creature with no subtypes (CR 708.2a, 707.2), with no own
//! entry but still meeting grants — and scaling grants count phased-in
//! permanents already on the battlefield before the batch is written, so
//! neither the entering object nor anything entering with it is counted. When
//! `has_entry_grants()` is false nothing new runs (one flag test per entering
//! move).
//!
//! Grants, cost: the grant pass runs only when a permanent *on the battlefield*
//! carries them ([`gate`]): one walk of the battlefield per [`any`] call, read
//! off the slots and their copiable values, with no `chars` pull, and only for
//! a batch that holds a move onto the battlefield. A program with a grant card
//! in a library, or a granter that has left, pays nothing. When the pass does
//! run, [`grant::Granters::read`] pulls `chars` and walks the battlefield once
//! for the whole batch, and each scaling grant is counted once per (granter,
//! grant) rather than once per entering object.
//!
//! Rows that name the object a move makes ([`made`], [`resolves`]) are the
//! one definition phase 1 (`replace::entering`) and the departure rebuild
//! (`control::replace::rebuild`) read.
//!
//! "As this enters, choose a creature type or a colour" ([`gx_prog::chosen`];
//! CR 614.1c, 614.12, 607.2, 205.3m, 105.1) is a
//! choice of the entering permanent's controller-to-be, posed before the
//! batch is written: staging inserts one staged mark row after the move
//! ([`chosen`]), and [`stage`] reports it, so `act` holds the batch in a
//! `Replace` frame's entry stage until every one is answered
//! (`control::replace`). A `Cause::Create` token copy stages its copied face's
//! own entry choices, tapped status (`enter_face::CREATE_TAPPED`), and counters
//! too (CR 707.2, 614.1c, 614.1d, 614.12; face-down profiles have none, CR
//! 708.2a), while leaving `ev.b`'s packed `(card, face, owner)` untouched.
//! Active battlefield `Op::RemoveAll` statics suppress an entering permanent's
//! own entry modifiers (`remove_all`, CR 614.12).
//!
//! Staging also drops impossible moves (setting `replace::result::SKIPPED`):
//! a move of a token that has already left the battlefield (CR 111.8), and a
//! non-`Create`, non-`Cease` move of an instant or sorcery card onto the
//! battlefield face up (CR 400.4a, 304.4, 307.4; a card entering face down via
//! manifest, cloak, or a face-down stack spell enters legally under CR 701.40a,
//! 701.58a, 708.2).
//!
//! Cost: a conditional entry adds one battlefield count (two for "A or B") to its permanent's
//! entry. [`any`] reads `has_entries()` once per batch and scans the batch once for own entries
//! (when `has_entries()` is true) and dropped moves (stranded tokens, CR 111.8, and face-up
//! instant/sorcery moves onto the battlefield, CR 400.4a); [`stage`] skips its per-row drop check
//! when [`any`] saw none, and [`apply`] runs only when [`any`] found an entry.

use exceptions::Exceptions;
use gx_prog::enter::counted;
use gx_prog::filter::FilterCx;
use gx_prog::spell::Cond;
use gx_state::event::emit::{enter_face, host_seat, kind_of};
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use super::echo;
use crate::replace::{ReplError, Rows};

mod asks;
pub(crate) mod aura;
mod bound;
pub(crate) mod changed;
pub(crate) mod chapter;
pub(crate) mod chosen;
pub(crate) mod copying;
mod exceptions;
mod gate;
pub(crate) mod grant;
pub(crate) mod late;
pub(crate) mod meld;
pub(crate) mod own;
pub(crate) mod picks;
mod prepared;
mod remove_all;
pub(crate) mod retype;
mod room;
mod spell_entry;
pub(crate) mod spell_fact;
pub(crate) mod stamps;
pub(crate) mod turn;
mod under;
pub(crate) mod when;

use own::entry_seat;
pub(crate) use own::{create_owner, deferred_own};
use spell_entry::is_spell_entry;

/// What [`any`] saw in a single pass over a proposed batch.
#[derive(Clone, Copy, Default)]
pub(crate) struct Scan(u8);

impl Scan {
    /// Non-stranded battlefield move with own entry or grant (CR 614.12).
    const ENTRIES: u8 = 1;
    /// Impossible move dropped at staging (CR 111.8, 400.4a, 304.4, 307.4).
    const STRANDED: u8 = 2;
    /// Live unearthed permanent leaving battlefield to non-exile (CR 702.84a).
    const UNEARTH: u8 = 4;
    /// Non-stranded move onto battlefield while grant gate is open, or of a spell given counters
    /// to enter with (CR 614.1c).
    const GRANTS: u8 = 8;
    /// Aura entering battlefield with no `Attach` row (CR 303.4g, [`aura`]).
    const AURA: u8 = 16;
    /// Battlefield moves out of APNAP controller order (CR 613.7m, [`stamps`]).
    const STAMPS: u8 = 32;
    /// `SetFace` transform or convert with a turn entry (CR 701.27i).
    const TURNS: u8 = 64;
    /// Batch's entering permanents lose all abilities as they enter (CR 614.12, 613.1f).
    const NO_ABILITIES: u8 = 128;

    /// Whether the batch must be staged by `entering`.
    #[inline]
    pub(crate) const fn any(self) -> bool {
        self.0 != 0
    }

    #[inline]
    pub(crate) const fn has_entries(self) -> bool {
        self.0 & Self::ENTRIES != 0
    }

    #[inline]
    pub(crate) const fn with_no_abilities(self) -> Self {
        Self(self.0 | Self::NO_ABILITIES)
    }

    #[inline]
    const fn no_abilities(self) -> bool {
        self.0 & Self::NO_ABILITIES != 0
    }

    #[inline]
    const fn has_grants(self) -> bool {
        self.0 & Self::GRANTS != 0
    }

    #[inline]
    const fn has_stranded(self) -> bool {
        self.0 & Self::STRANDED != 0
    }
}

/// The object `ZoneMove` `ev` makes at its destination (CR 400.7).
#[inline]
fn made_ref(ev: &Event) -> u32 {
    let from = ObjRef::from_u32(ev.a);
    ObjRef {
        slot: from.slot,
        incarnation: zone::next_incarnation(from.incarnation),
    }
    .to_u32()
}

/// Engine point `face-down-keeps-front-entry` (CR 708.3): wrong, a card put in
/// face down still meets the entry of its hidden front face.
#[cold]
pub(super) fn face_down_entry_kept() -> bool {
    gx_state::mutant::on("face-down-keeps-front-entry")
}

/// The face-down profile of a `TurnFaceDown` in `rows` naming the object
/// `ZoneMove` `ev` makes (CR 701.40a, 701.58a, 708.2, 614.12), if any: a card
/// put onto the battlefield face down skips its hidden front face's own entry
/// modifiers and enters as that profile.
#[inline]
pub(crate) fn face_down_profile(rows: &[Event], ev: &Event) -> Option<u8> {
    if rows.len() <= 1 {
        return None;
    }
    let me = made_ref(ev);
    rows.iter()
        .find(|r| kind_of(r.kind) == Some(K::TurnFaceDown) && r.a == me)
        .map(|r| r.cause)
}

/// Whether `rows` holds a `TurnFaceDown` naming the object `ZoneMove` `ev`
/// makes ([`face_down_profile`]).
#[inline]
fn turned_face_down(rows: &[Event], ev: &Event) -> bool {
    face_down_profile(rows, ev).is_some()
}

/// The face `ZoneMove` `ev` enters with: the move's, else the slot's
/// (moves.rs `enter_face_put`; a `b` of `TAPPED` alone names no face).
#[inline]
fn enter_face_of(ev: &Event, s: &Slot) -> u8 {
    if ev.b & !enter_face::TAPPED != 0 {
        (ev.b & enter_face::FACE) as u8
    } else {
        s.face
    }
}

/// The object `ZoneMove` `ev` makes at its destination (CR 400.7), using
/// slot `si`'s pre-move incarnation when `ev` is `Cause::Create` (whose `a`
/// high half carries the card id rather than an incarnation).
#[inline]
pub(crate) fn made_ref_in(slots: &[Slot], ev: &Event, si: usize) -> u32 {
    let from = ObjRef::from_u32(ev.a);
    let inc = if ev.cause == Cause::Create as u8 {
        slots.get(si).map_or(0, |s| s.incarnation)
    } else {
        from.incarnation
    };
    ObjRef {
        slot: from.slot,
        incarnation: zone::next_incarnation(inc),
    }
    .to_u32()
}

/// [`made_ref_in`] reading `g`'s slot table.
#[inline]
pub(crate) fn made_ref_of<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, si: usize) -> u32 {
    made_ref_in(g.regions().slots, ev, si)
}

/// Whether a non-`Create` `ZoneMove` `ev` of slot `s` would move a token that
/// has already left the battlefield `bf` (CR 111.8): such a token cannot move
/// to another zone or return to the battlefield and stays in its current zone
/// until SBA 704.5d ceases it (`Cause::Cease`).
#[inline]
fn is_stranded_slot(ev: &Event, s: &Slot, bf: u8) -> bool {
    ev.cause != Cause::Cease as u8
        && s.status & zone::status::TOKEN != 0
        && s.zone != bf
        // Engine point (CR 111.8): wrong, a token that left the battlefield moves on.
        && !gx_state::mutant::on("stranded-token-moves")
}

/// Whether non-`Create`, non-`Cease` `ZoneMove` `ev` of slot `s` onto the
/// battlefield would enter under the control of a seat that has left the game
/// (CR 800.4b): the move's explicit seat when set, else the spell's controller
/// (from the stack, CR 110.2a, 608.3), else the card's owner (CR 110.2a).
#[inline]
fn is_departed_entry(ev: &Event, s: &Slot, n: usize, left: u8) -> bool {
    if left == 0 {
        return false;
    }
    let seat = if let Some(seat) = zone::under(ev.c()) {
        seat
    } else if ev.seat() != SEAT_NONE {
        ev.seat()
    } else if s.zone == zone::stack(n) {
        s.controller()
    } else {
        s.owner()
    };
    seat < 8 && left & (1u8 << seat) != 0
}

/// The seats that have left the game, one bit each (CR 800.4a).
fn left_seats(h: &gx_state::store::d01_store_identity_zones::Header) -> u8 {
    let at = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
    h.seat_fields.get(at).copied().unwrap_or(0)
}

/// Whether the move `ev` would put an object onto the battlefield under a player who has left the game:
/// it stays where it is (CR 800.4b). A batch that was waiting when that player left asks this of its moves.
#[cold]
#[inline(never)]
pub(crate) fn enters_for_left<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    // Engine point (CR 800.4b): wrong, the cards enter under the player who left.
    if ev.kind != K::ZoneMove as u8 || gx_state::mutant::on("leaver-still-puts-cards-down") {
        return false;
    }
    let r = g.regions();
    zone::unpack_dest(ev.c()).0 == zone::battlefield(r.n)
        && store::resolve(r.slots, ObjRef::from_u32(ev.a))
            .and_then(|si| r.slots.get(usize::from(si)))
            .is_some_and(|s| is_departed_entry(ev, s, r.n, left_seats(r.header)))
}

/// Whether `ev` is an impossible move dropped at staging: a token that has
/// already left the battlefield (CR 111.8), a face-up instant or sorcery card
/// entering the battlefield (CR 400.4a, 304.4, 307.4), or a permanent entering
/// under a departed player's control (CR 800.4b).
#[inline]
fn dropped_move<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    events: &[Event],
    ev: &Event,
) -> bool {
    if ev.kind != K::ZoneMove as u8 {
        return meld::blocked_face_down(g, prog, ev);
    }
    if ev.cause == Cause::Cease as u8 || ev.cause == Cause::Create as u8 {
        return false;
    }
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    let left = left_seats(r.header);
    store::resolve(r.slots, ObjRef::from_u32(ev.a))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| {
            is_stranded_slot(ev, s, bf)
                || (zone::unpack_dest(ev.c()).0 == bf
                    && (is_spell_entry(prog, events, ev, s, r.n)
                        || is_departed_entry(ev, s, r.n, left)))
        })
}

/// Checks one non-`Create`, non-`Cease` `ZoneMove` row for a dropped move
/// (CR 111.8, 400.4a) or an entry onto the battlefield (CR 614.12), resolving
/// its slot once; `grant` is [`gate::battlefield_grants`]'s answer, read once
/// per [`any`] call.
#[inline(never)]
fn scan_move<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    events: &[Event],
    ev: &Event,
    seen: u8,
    grant: bool,
) -> u8 {
    let r = g.regions();
    let Some((si, s)) = store::resolve(r.slots, ObjRef::from_u32(ev.a))
        .and_then(|si| r.slots.get(usize::from(si)).map(|s| (si, s)))
    else {
        return 0;
    };
    let bf = zone::battlefield(r.n);
    if is_stranded_slot(ev, s, bf) {
        return Scan::STRANDED;
    }
    let dest = zone::unpack_dest(ev.c()).0;
    if dest != bf {
        if seen & Scan::UNEARTH == 0
            && s.zone == bf
            && dest != zone::exile(r.n)
            && r.facts
                .get(usize::from(si))
                .is_some_and(|&w| crate::replace::unearth::is_unearthed(w))
        {
            return Scan::UNEARTH;
        }
        return 0;
    }
    if is_spell_entry(prog, events, ev, s, r.n) {
        return Scan::STRANDED;
    }
    let left = left_seats(r.header);
    if is_departed_entry(ev, s, r.n, left) {
        return Scan::STRANDED;
    }
    let (s, n) = (*s, r.n);
    // A move turned face down has no own entry (CR 708.2a) but still meets
    // entry grants as a face-down 2/2 creature (CR 614.1c, 614.12).
    // So does a spell that effects gave counters to enter with (CR 614.1c).
    if grant || s.zone == zone::stack(n) && spell_fact::spell_given(g, ev) {
        return Scan::ENTRIES | Scan::GRANTS;
    }
    if seen & Scan::ENTRIES == 0
        && (prog.has_entries() || prog.has_turn_entries())
        && own::entry_for(prog, events, ev, &s, n).is_some()
        // Engine point (CR 708.3): a card put in face down still meets the
        // entry of its hidden front face.
        && (!turned_face_down(events, ev) || face_down_entry_kept())
    {
        return Scan::ENTRIES;
    }
    0
}

/// Scans `events` in a single pass for own entries, entering grants (CR 614.12)
/// and dropped moves (stranded tokens, CR 111.8; face-up instant/sorcery moves
/// onto the battlefield, CR 400.4a). The battlefield's zone id and the grant
/// gate are each read at most once per call, the gate only under a move onto
/// the battlefield.
///
/// `batch` holds `events`: its other rows name the exceptions that a token is made with.
pub(crate) fn any<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (events, batch): (&[Event], &[Event]),
) -> Scan {
    let mut flags = 0u8;
    let (mut bf, mut grant) = (None, None);
    let mut seen = stamps::Seen::default();
    for ev in events {
        if ev.kind != K::ZoneMove as u8 || ev.cause == Cause::Cease as u8 {
            flags |= if when::is(ev) {
                Scan::ENTRIES
            } else if prog.has_turn_entries() && turn::has_entry(g, prog, ev) {
                Scan::TURNS
            } else {
                u8::from(meld::blocked_face_down(g, prog, ev)) * Scan::STRANDED
            };
            continue;
        }
        let to_bf = zone::unpack_dest(ev.c()).0
            == *bf.get_or_insert_with(|| zone::battlefield(g.regions().n));
        let granted = to_bf
            && prog.has_entry_grants()
            && *grant.get_or_insert_with(|| gate::battlefield_grants(&mut *g, prog));
        if ev.cause == Cause::Create as u8 {
            // CR 707.2, 614.1c, 614.12: a token meets grants and its copied
            // face's own entry (choices, tapped, and counters).
            if granted {
                flags |= Scan::ENTRIES | Scan::GRANTS;
            } else if to_bf && own::create_entry((prog, g.regions().patches), batch, ev).is_some() {
                flags |= Scan::ENTRIES;
            }
        } else {
            flags |= scan_move(g, prog, events, ev, flags, granted);
            flags |= u8::from(to_bf && room::uncast(g, prog, ev)) * room::FLAG;
        }
        if to_bf && flags & Scan::AURA == 0 && aura::is_entry(g, prog, events, ev) {
            flags |= Scan::AURA;
        }
        if to_bf && events.len() > 1 {
            seen.see(g, ev);
        }
        if flags == (Scan::ENTRIES | Scan::GRANTS | Scan::STRANDED | Scan::UNEARTH | Scan::AURA)
            && (seen.out || events.len() < 2)
        {
            break;
        }
    }
    if seen.out {
        flags |= Scan::STAMPS;
    }
    Scan(flags)
}

/// Inserts `ev` at row `at` with an empty applied set.
pub(crate) fn insert(rows: &mut Rows<'_>, at: usize, ev: Event) -> Result<(), ReplError> {
    rows.push(ev)?;
    let end = rows.n;
    if let Some(t) = rows.ev.get_mut(at..end) {
        t.rotate_right(1);
    }
    if let Some(t) = rows.applied.get_mut(at..end) {
        t.rotate_right(1);
    }
    Ok(())
}

/// Stages `events` into `rows`, each stamped with `batch`, dropping any
/// impossible move (stranded token, CR 111.8; face-up instant or sorcery card
/// entering the battlefield, CR 400.4a) when `scan` saw one, then rewrites
/// every move whose card has an entry ([`apply`]) when `scan` saw one; `scan`
/// is [`any`]'s answer. Returns whether an entering move poses an "as this
/// enters" choice (CR 614.1c, 614.12) or an Aura's host choice (CR 303.4f),
/// which the caller must answer before the batch runs.
pub(crate) fn stage<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (events, payload, batch): (&[Event], &[u16], u16),
    scan: Scan,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let mut hosting = false;
    let mut skip_enters = false;
    for ev in events {
        if skip_enters && ev.kind == K::CeAdd as u8 && changed::is(ev) {
            continue;
        }
        if ev.kind == K::ZoneMove as u8 {
            skip_enters = false;
        }
        if scan.has_stranded() && dropped_move(g, pcx.prog, events, ev) {
            rows.result |= crate::replace::result::SKIPPED;
            skip_enters = ev.kind == K::ZoneMove as u8;
            continue;
        }
        if scan.0 & Scan::AURA != 0 {
            match aura::outcome(g, d, pcx, events, ev)? {
                aura::Outcome::Keep => {}
                aura::Outcome::Stay => {
                    rows.result |= crate::replace::result::SKIPPED;
                    skip_enters = true;
                    continue;
                }
                aura::Outcome::To(dest) => {
                    rows.push(Event {
                        batch,
                        ..ev.with_c(dest)
                    })?;
                    skip_enters = true;
                    continue;
                }
                aura::Outcome::Choose => {
                    rows.push(Event { batch, ..*ev })?;
                    rows.push(aura::host_row(g, batch, ev))?;
                    hosting = true;
                    continue;
                }
            }
        }
        let ev = room::staged(g, pcx.prog, ev, scan.0 & room::FLAG != 0);
        rows.push(Event { batch, ..ev })?;
    }
    let mut choosing = hosting;
    // CR 616.1g: how a created token enters is settled in phase 1.
    let which = if late::at_once(pcx.prog, rows.rows(), payload, scan.no_abilities()) {
        rows.entered = Rows::ALL;
        Which::All
    } else {
        Which::Moved
    };
    if scan.has_entries() {
        when::settle(g, d, pcx, rows, true)?;
        choosing |= apply(g, d, pcx, (rows, payload), (scan, which), &mut None)?;
        when::settle(g, d, pcx, rows, false)?;
    }
    if scan.0 & Scan::TURNS != 0 {
        choosing |= turn::apply(g, d, pcx, rows)?;
    }
    Ok(choosing)
}

/// The amount of a counted entry (CR 122.6, 614.1c, 614.12): the objects
/// passing `c`'s filter (a graveyard its controller owns, or the
/// battlefield), counted before the batch is written, so an object that enters
/// from the graveyard or the hand that is counted is one of them, and in a
/// count of the battlefield it never is; or the greatest power, the total toughness, the
/// total mana value or the counters of a kind among them, on the one walk a condition counts by ([`counted`], CR 208.1, 202.3), 0 for none or less than 0
/// (CR 107.1b). The amount is that times the number `c.cmp` holds. The
/// controller is the one the object enters under (`own::counted_ctl`): the
/// resolving spell's from the stack, the creator of a `Cause::Create` token,
/// the seat an effect names, else the owner. Saturates at `u16::MAX`.
#[cold]
#[inline(never)]
pub(super) fn counted_amount<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    c: &Cond,
    (si, ev): (usize, &Event),
) -> Result<u16, ReplError>
where
    G::Derived: Buffer,
{
    if let Some(n) = spell_fact::read(g, c, si, ev) {
        return Ok(n.saturating_mul(counted_times(c)));
    }
    let controller = own::counted_ctl(g, si, ev);
    let cx = FilterCx {
        controller,
        ..FilterCx::EMPTY
    };
    counted_over(g, d, pcx, c, (&cx, None))
}

/// [`counted_amount`] of a grant of the permanent `source` that `controller` controls: no fact of a
/// spell, as nothing that enters is read (CR 614.1c, 614.12).
#[cold]
#[inline(never)]
pub(super) fn granted_amount<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    c: &Cond,
    (controller, source): (u8, u32),
) -> Result<u16, ReplError>
where
    G::Derived: Buffer,
{
    match spell_fact::of_player(g, c, controller) {
        Some(n) => Ok(n.saturating_mul(counted_times(c))),
        None => {
            let cx = FilterCx {
                controller,
                source,
                ..FilterCx::EMPTY
            };
            counted_over(g, d, pcx, c, (&cx, None))
        }
    }
}

/// The number each of what the count `c` finds is times (CR 122.6).
fn counted_times(c: &Cond) -> u16 {
    // Engine point: wrong, "two counters for each" puts one.
    let once = gx_state::mutant::on("enter-counted-times-dropped");
    if once {
        1
    } else {
        u16::from(counted::parts(c.cmp).1)
    }
}

/// [`counted_amount`] over the objects themselves, tested with `cx` (its player, its permanent and what was chosen),
/// without the object in slot `but`: a permanent that is turned face up is on the battlefield as it counts
/// the others (CR 708.11).
fn counted_over<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    c: &Cond,
    (cx, but): (&FilterCx, Option<usize>),
) -> Result<u16, ReplError>
where
    G::Derived: Buffer,
{
    let (kind, times) = (counted::parts(c.cmp).0, counted_times(c));
    // Engine point (CR 708.11; wrong): it counts itself.
    let but = but.filter(|_| !gx_state::mutant::on("turned-up-counts-itself"));
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let v = d.view();
    if kind == counted::DISTINCT {
        let each = gx_state::mutant::on("enter-counted-distinct-is-count");
        let mut seen = chars::values::Values::new(c.value as u8);
        let mut fits = true;
        crate::trigger::cond::each_passing(g, &v, pcx.prog, &c.filter, cx, |_, e| {
            fits &= seen.add(pcx.prog, e, each).is_some();
        });
        // More values than the engine holds is a capacity stall, never a smaller number.
        let n = fits.then(|| seen.number()).ok_or(ReplError::Staging)?;
        return Ok(u16::try_from(n).unwrap_or(u16::MAX).saturating_mul(times));
    }
    let mut n = 0i32;
    if kind == counted::COUNTERS && !gx_state::mutant::on("enter-counted-counters-is-count") {
        let mut on: crate::control::combat::SlotSet = [0; crate::control::activate::SLOT_WORDS];
        crate::trigger::cond::each_passing(g, &v, pcx.prog, &c.filter, cx, |i, _| {
            if let Some(w) = on.get_mut(i / 32) {
                *w |= 1 << (i % 32);
            }
        });
        let sum = crate::control::combat::members(&on, 0).fold(0u32, |n, i| {
            n.saturating_add(crate::exec::counters::counters_on(g, i, c.value as u8))
        });
        return Ok(u16::try_from(sum).unwrap_or(u16::MAX).saturating_mul(times));
    }
    crate::trigger::cond::each_passing(g, &v, pcx.prog, &c.filter, cx, |i, e| {
        n = match kind {
            _ if but == Some(i) => n,
            counted::MAX_POWER if !gx_state::mutant::on("enter-counted-max-is-count") => {
                n.max(chars::power(&v, i).unwrap_or(0).into())
            }
            counted::SUM_TOUGHNESS => n + i32::from(chars::toughness(&v, i).unwrap_or(0)),
            counted::SUM_MANA_VALUE => n + i32::from(e.mana_value),
            _ => n + 1,
        };
    });
    Ok(u16::try_from(n.max(0))
        .unwrap_or(u16::MAX)
        .saturating_mul(times))
}

/// Inserts one `AddCounters` row for object `me` at `at`, naming the seat
/// that puts the counters (CR 122.6, 122.6a): the row lands in the entering
/// batch, so a trigger on the counters being put hears that player.
pub(super) fn insert_counter(
    rows: &mut Rows<'_>,
    at: usize,
    batch: u16,
    me: u32,
    seat: u8,
    (id, n): (u8, u16),
) -> Result<(), ReplError> {
    let c = u32::from(id) | u32::from(n) << 8;
    insert(
        rows,
        at,
        Event::new(K::AddCounters, batch)
            .with_a(me)
            .with_c(c)
            .with_seat(seat),
    )
}

/// Stages at `at` the counters `acc` that object `me` enters with, put by `seat`; returns the row after
/// them. What puts it there may give it counters too, in a row behind its move: those of one kind are one
/// event, whatever gives them (CR 122.6, 614.1c), so an effect that adds to the number applies once
/// (CR 614.5).
fn stage_counters(
    rows: &mut Rows<'_>,
    (mut at, batch, me, seat): (usize, u16, u32, u8),
    acc: grant::Counters,
) -> Result<usize, ReplError> {
    for (id, n) in acc.into_iter().take_while(|p| p.1 != 0) {
        let end = rows.n;
        let same = |r: &&mut Event| {
            r.kind == K::AddCounters as u8 && r.a == me && (r.c() & 0xff) as u8 == id
        };
        // Engine point (CR 614.5, wrong): the counters of its own are an event of their own.
        let apart = gx_state::mutant::on("entry-counters-two-events");
        let staged = rows
            .ev
            .get_mut(at..end)
            .and_then(|t| t.iter_mut().find(same));
        if let Some(r) = staged.filter(|_| !apart) {
            let amount = ((r.c() >> 8) + u32::from(n)).min(0xFF_FFFF);
            *r = r.with_c(u32::from(id) | amount << 8).with_seat(seat);
            continue;
        }
        insert_counter(rows, at, batch, me, seat, (id, n))?;
        at += 1;
    }
    Ok(at)
}

/// Stages at `at`, behind the counters the object `me` of move `ev` (row `i`, slot `si`) enters
/// with, what else its own entry does; returns the row after it.
fn after_counters<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
    (i, mut at, si, me): (usize, usize, usize, u32),
    ev: &Event,
    own: Option<gx_prog::enter::Entry>,
) -> Result<usize, ReplError> {
    let Some(e) = own else {
        return Ok(at);
    };
    // CR 702.30a: an echo permanent is due for the controller it enters
    // under, after its counters.
    if e.flags & gx_prog::enter::flags::ECHO != 0
        && let Some(seat) = chosen::chooser_in(g, rows.rows(), at, me)
    {
        insert(rows, at, echo::seat_row(me, seat, ev.batch))?;
        at += 1;
    }
    // CR 723.3a, 614.1c: designated in the batch that makes it, with its copy.
    if e.prepared {
        at = prepared::rows(g, prog, rows, (at, si, me, ev))?;
    }
    // CR 702.145b, 702.145d: a day or night face enters in its face for the designation.
    if e.bound != 0 {
        at = bound::rows(g, rows, (i, at, e.bound))?;
    }
    Ok(at)
}

/// Which entering moves [`apply`] rewrites.
#[derive(Clone, Copy)]
enum Which {
    /// Every one.
    All,
    /// All but the creations, whose entries wait ([`late`]).
    Moved,
    /// The one at this row.
    Row(usize),
}

impl Which {
    /// The rows it looks at first and up to, of `n`.
    const fn span(self, n: usize) -> (usize, usize) {
        match self {
            Self::All | Self::Moved => (0, n),
            Self::Row(at) => (at, at + 1),
        }
    }
}

/// Rewrites every staged move of `rows` whose card has an own entry or that
/// receives entering counters from a permanent's grant (CR 614.1c, 614.1d,
/// 614.12, 122.6), before `replace::own_first` and any probe. Returns whether
/// some entering move poses an "as this enters" choice (CR 614.12, 607.2).
#[inline(never)]
fn apply<'a, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'a>,
    (rows, payload): (&mut Rows<'_>, &[u16]),
    (scan, which): (Scan, Which),
    granters: &mut Option<grant::Granters<'a>>,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let (has_grants, no_abilities) = (scan.has_grants(), scan.no_abilities());
    let has_entries = pcx.prog.has_entries() || pcx.prog.has_turn_entries();
    let mut defer = None;
    if has_grants && granters.is_none() {
        *granters = Some(grant::Granters::read(g, d, pcx)?);
    }
    let mut choosing = false;
    let mut i = which.span(0).0;
    while i < which.span(rows.n).1 {
        if matches!(which, Which::Moved) && rows.rows().get(i).is_some_and(late::is_create) {
            i += 1;
            continue;
        }
        let entry = bound::entering(g, pcx.prog, rows, i, (has_entries, has_grants))?;
        let Some((ev, si, own_entry)) = entry else {
            i += 1;
            continue;
        };
        let down = (ev.cause != Cause::Create as u8)
            .then(|| face_down_profile(rows.rows(), &ev))
            .flatten();
        let mf = meld::face(rows.rows(), &ev);
        let me = made_ref_of(g, &ev, si);
        let suppressed = no_abilities
            || (down.is_some() && !face_down_entry_kept())
            || (own_entry.is_some()
                && (own::staged_remove_all(pcx.prog, rows.rows(), payload, Some(me))
                    || remove_all::check(
                        g,
                        d,
                        pcx,
                        (si, mf, Exceptions::of(rows.rows(), &ev)),
                        (&ev, rows.rows()),
                    )?));
        let own_entry = own_entry.filter(|_| !suppressed);
        if own_entry.is_none() && !has_grants {
            i += 1;
            continue;
        }
        let seat = entry_seat(g, pcx.prog, si, &ev);
        let mut at = i + 1;
        while rows
            .ev
            .get(at)
            .is_some_and(|r| at < rows.n && meld::is_child_after_move(r) && r.a == me)
        {
            at += 1;
        }
        let (mut acc, mut with) = (grant::NO_COUNTERS, grant::NO_COUNTERS);
        if let Some(e) = own_entry {
            let chose;
            let mut a = (
                &mut acc,
                &mut with,
                &mut defer,
                matches!(which, Which::Row(_)),
            );
            (at, chose) = own::apply_own(g, d, pcx, rows, &mut a, (i, at, si, me, &ev, &e))?;
            choosing |= chose;
        }
        if let Some(gs) = granters.as_mut() {
            let k = (si, me, at, down, own_entry, with);
            let own = asks::waiting(rows.rows(), me, own_entry);
            let (a, c) = own::granted((g, d, pcx), (rows, gs, &mut acc), k, &ev)?;
            choosing |= c;
            at = asks::along(rows, (a, ev.batch, me), own, &mut acc)?;
        }
        spell_fact::tap(g, rows, i, &ev);
        at = stage_counters(rows, (at, ev.batch, me, seat), acc)?;
        at = after_counters(g, pcx.prog, rows, (i, at, si, me), &ev, own_entry)?;
        i = at;
    }
    Ok(choosing)
}

/// Whether object `v` is the one the nearest `ZoneMove` of its slot before
/// row `at` of `rows` makes on the battlefield (CR 608.3c, 614.1c): an
/// Aura's `Attach` or an entering permanent's `AddCounters`, named before
/// the object exists.
pub(crate) fn made<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], at: usize, v: u32) -> bool {
    made_in(g, rows, at, v) == Some(zone::battlefield(g.regions().n))
}

/// Whether the counters of row `at` are put on the object that a move before it makes: a permanent that enters
/// with them ([`made`]), or a card that is exiled with them (CR 122.1, 400.7, 614.6).
pub(crate) fn made_with<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    at: usize,
    v: u32,
) -> bool {
    let n = g.regions().n;
    made_in(g, rows, at, v).is_some_and(|z| z == zone::battlefield(n) || z == zone::exile(n))
}

/// The zone in which the nearest `ZoneMove` of its slot before row `at` of `rows` makes the object `v`.
fn made_in<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], at: usize, v: u32) -> Option<u8> {
    let slot = ObjRef::from_u32(v).slot;
    let mv = rows
        .get(..at)
        .unwrap_or(&[])
        .iter()
        .rev()
        .find(|m| kind_of(m.kind) == Some(K::ZoneMove) && ObjRef::from_u32(m.a).slot == slot);
    g.regions().made_in(mv, v)
}

/// Whether `ev` names the object a move before it makes: `Attach`, `TurnFaceDown`,
/// `AddCounters`/`Designate`, chosen marks, or meld `SetFace`/`Cease`.
#[inline]
pub(crate) fn names_moved(ev: &Event) -> bool {
    match ev.kind {
        k if k == K::Attach as u8 || k == K::TurnFaceDown as u8 => true,
        k if k == K::AddCounters as u8 || k == K::Designate as u8 => ev.a != 0,
        k if k == K::LinkSet as u8 => chosen::names_made_object(ev),
        k if k == K::SetFace as u8 => ev.cause == gx_state::event::emit::face_change::MELD,
        k if k == K::ZoneMove as u8 => meld::is_meld_cease(ev),
        k if k == K::DeclareAttacker as u8 => super::joins::asked(ev),
        _ => false,
    }
}

/// Whether row `at` of `rows` has every operand live now
/// (`Regions::operands_resolve`), an `Attach` or object `AddCounters` row
/// reading the object the nearest move of its slot makes ([`made`]).
pub(crate) fn resolves<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], at: usize) -> bool {
    let Some(ev) = rows.get(at) else {
        return true;
    };
    let live = |g: &mut G, v: u32| store::resolve(g.regions().slots, ObjRef::from_u32(v)).is_some();
    match kind_of(ev.kind) {
        Some(K::Attach) => {
            (aura::host_pending(ev) || player_host(g, ev.b) || live(g, ev.b))
                && (live(g, ev.a) || made(g, rows, at, ev.a))
        }
        Some(K::TurnFaceDown) => live(g, ev.a) || made(g, rows, at, ev.a),
        Some(K::SetFace) if meld::is_meld_face(ev) => live(g, ev.a) || made(g, rows, at, ev.a),
        Some(K::AddCounters) if ev.a != 0 => live(g, ev.a) || made_with(g, rows, at, ev.a),
        Some(K::Designate) if ev.a != 0 => live(g, ev.a) || made(g, rows, at, ev.a),
        Some(K::LinkSet) if chosen::names_made_object(ev) => {
            live(g, ev.a) || made(g, rows, at, ev.a)
        }
        Some(K::DeclareAttacker) if super::joins::asked(ev) => made(g, rows, at, ev.a),
        _ => {
            let prev = at.checked_sub(1).and_then(|p| rows.get(p));
            g.regions().operands_resolve(ev, prev)
        }
    }
}

/// Whether the `Attach` operand `host` is a player still in the game (CR 303.4h, 800.4a).
fn player_host<G: EmitStore + ?Sized>(g: &mut G, host: u32) -> bool {
    let left = zone::left_seats(&g.regions().header.seat_fields);
    host_seat(host).is_some_and(|s| left & (1 << s) == 0)
}

/// Whether row `at` names the object a move before it makes and has no
/// other operand gone: kept through a departure while the move is
/// ([`resolves`] decides it), never dropped as gone (CR 800.4a).
pub(crate) fn names_made<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], at: usize) -> bool {
    rows.get(at).is_some_and(|ev| {
        matches!(kind_of(ev.kind), Some(K::Attach))
            || (kind_of(ev.kind) == Some(K::TurnFaceDown) && made(g, rows, at, ev.a))
            || (matches!(kind_of(ev.kind), Some(K::AddCounters | K::Designate))
                && ev.a != 0
                && made_with(g, rows, at, ev.a))
            || ((chosen::names_made_object(ev) || super::joins::asked(ev))
                && made(g, rows, at, ev.a))
            || meld::names_made(g, rows, at, ev)
    })
}
