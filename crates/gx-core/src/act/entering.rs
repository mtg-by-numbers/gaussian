//! The entering objects' own entry modifiers (07 "Algorithms", the ETB
//! projection's narrow case; CR 614.1c, 614.1d, 614.12, 122.6, 107.3m).
//!
//! A permanent that enters tapped or with counters by its own ability
//! applies that self-replacement once, to the proposed batch, before any
//! probe (614.12: it reads the permanent as it would exist). "Tapped" and
//! "with N counters" commute with every other replacement, so no CR 616.1
//! order arises. Each `ZoneMove` onto the battlefield (not a `Create`)
//! whose card has a `Program::entry` is rewritten: `TAPPED` sets
//! `enter_face::TAPPED` in its `b` (the fold sets the status, no `Tap`
//! event), and each counter kind adds one `AddCounters` row naming the
//! object the move makes (its own and granted counters of one kind merged:
//! one event, CR 122.6, 616.1), placed after the move and any `Attach` or
//! `TurnFaceDown` of that object (the pattern of `control::resolve`'s
//! `entering_attach`).
//!
//! "Enters tapped unless ..." ([`flags::TAPPED_IF`]) tests the entry's
//! conditions with the trigger path's evaluator (`trigger::cond::holds`), for
//! the controller the permanent will have, before the batch is written: the
//! permanent is not yet on the battlefield (CR 614.12), so "other lands" and
//! "lands" count the same set. It pulls `chars` once, only for a batch that
//! holds such an entry.
//!
//! Permanents already on the battlefield may also grant entering counters to
//! *other* permanents and tokens their controller puts onto the battlefield
//! (`Program::entry_grants`, child module [`grant`]; CR 614.1c, 614.12, 122.6).
//! Each grant is tested on the entering face as it would exist — printed
//! characteristics are used, a face-up changeling counts as every creature
//! type (CR 702.73a), and the seat tested is the one the move makes the
//! controller (the resolving spell's controller, else the owner; CR 110.2a,
//! 608.3) — which is exact unless another effect changes the
//! entering object's subtypes as it enters; an object entering face down (a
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
//! "As this enters, choose a creature type or a colour" ([`flags::CHOOSE_TYPE`],
//! [`flags::CHOOSE_COLOUR`]; CR 614.1c, 614.12, 607.2, 205.3m, 105.1) is a
//! choice of the entering permanent's controller-to-be, posed before the
//! batch is written: staging inserts one staged mark row after the move
//! ([`chosen`]), and [`stage`] reports it, so `act` holds the batch in a
//! `Replace` frame's entry stage until every one is answered
//! (`control::replace`). A `Cause::Create` token copy stages its copied face's
//! own entry choices and counters too (CR 707.2, 614.1c, 614.12; face-down
//! profiles have none, CR 708.2a), while leaving `ev.b`'s packed `(card, face,
//! owner)` untouched. Active battlefield `Op::RemoveAll` statics suppress an
//! entering permanent's own entry modifiers (`remove_all`, CR 614.12).
//!
//! Staging also drops impossible moves (setting `replace::result::SKIPPED`):
//! a move of a token that has already left the battlefield (CR 111.8), and a
//! non-`Create`, non-`Cease` move of an instant or sorcery card onto the
//! battlefield face up (CR 400.4a, 304.4, 307.4; a card entering face down via
//! manifest, cloak, or a face-down stack spell enters legally under CR 701.40a,
//! 701.58a, 708.2).
//!
//! Cost: a conditional entry adds one battlefield count (two for "A or B") to
//! its permanent's entry. [`any`] reads `has_entries()` once per batch and scans
//! the batch once for own entries (when `has_entries()` is true) and dropped
//! moves (stranded tokens, CR 111.8, and face-up instant/sorcery moves onto the
//! battlefield, CR 400.4a); [`stage`] skips its per-row drop check when [`any`]
//! saw none, and [`apply`] runs only when [`any`] found an entry.

use gx_prog::enter::{Entry, flags};
use gx_state::event::emit::enter_face;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause};
use gx_view::ce::part::{copy_val, level_src};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use crate::replace::{ReplError, Rows};

pub(crate) mod chosen;
mod gate;
mod grant;
mod remove_all;

/// What [`any`] saw in a single pass over a proposed batch.
#[derive(Clone, Copy, Default)]
pub(crate) struct Scan(u8);

impl Scan {
    /// Some non-stranded move enters the battlefield with an own entry (CR 614.12).
    const ENTRIES: u8 = 1;
    /// Some row is an impossible move dropped at staging: a token that has
    /// already left the battlefield (CR 111.8), or an instant or sorcery card
    /// entering the battlefield face up (CR 400.4a, 304.4, 307.4).
    const STRANDED: u8 = 2;
    /// Some row moves a live unearthed permanent off the battlefield to a
    /// non-exile zone and must enter phase 1 for redirect (CR 702.84a).
    const UNEARTH: u8 = 4;

    /// Whether the batch must be staged by `entering`.
    #[inline]
    pub(crate) const fn any(self) -> bool {
        self.0 != 0
    }

    #[inline]
    const fn has_entries(self) -> bool {
        self.0 & Self::ENTRIES != 0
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

/// The face-down profile of a `TurnFaceDown` in `rows` naming the object
/// `ZoneMove` `ev` makes (CR 701.40a, 701.58a, 708.2, 614.12), if any: a card
/// put onto the battlefield face down skips its hidden front face's own entry
/// modifiers and enters as that profile.
#[inline]
fn face_down_profile(rows: &[Event], ev: &Event) -> Option<u8> {
    if rows.len() <= 1 {
        return None;
    }
    let me = made_ref(ev);
    rows.iter()
        .find(|r| r.event_kind() == Some(K::TurnFaceDown) && r.a == me)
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

/// The entry of `(card, face)`, if non-empty and active at Class level 1 (CR 717.2a).
#[inline]
fn active_entry(prog: &dyn Program, card: u16, face: u8) -> Option<Entry> {
    let e = prog.entry(card, face);
    if !e.any() {
        return None;
    }
    let active = chars::record_active(
        prog,
        chars::level_of(prog, 0),
        (card, face),
        level_src::ENTRY,
        0,
    );
    active.then_some(e)
}

/// The entry of the object in slot `s` moved onto the battlefield by `ev`, if
/// active at Class level 1 (CR 717.2a).
#[inline]
fn entry_for(prog: &dyn Program, ev: &Event, s: &Slot, n: usize) -> Option<Entry> {
    // CR 708.2, 708.4, 614.12: an already face-down object on the stack enters
    // face down without its hidden front face's own entry modifiers; a
    // face-down object off the stack enters face up unless turned face down.
    if s.status & zone::status::FACE_DOWN != 0 && s.zone == zone::stack(n) {
        return None;
    }
    active_entry(prog, s.card, enter_face_of(ev, s))
}

/// The entry of a `Cause::Create` token or copy onto the battlefield
/// (CR 707.2, 614.1c, 614.12), if face up and active at Class level 1 (CR 717.2a).
#[cold]
#[inline(never)]
fn create_entry(prog: &dyn Program, ev: &Event) -> Option<Entry> {
    let (card, face) = (ev.b as u16, (ev.b >> 16) as u8);
    (prog.has_entries() && face & copy_val::PROFILE == 0).then(|| active_entry(prog, card, face))?
}

/// The object `ZoneMove` `ev` makes at its destination (CR 400.7), using
/// slot `si`'s pre-move incarnation when `ev` is `Cause::Create` (whose `a`
/// high half carries the card id rather than an incarnation).
#[inline]
fn made_ref_of<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, si: usize) -> u32 {
    let from = ObjRef::from_u32(ev.a);
    let inc = if ev.cause == Cause::Create as u8 {
        g.regions().slots.get(si).map_or(0, |s| s.incarnation)
    } else {
        from.incarnation
    };
    ObjRef {
        slot: from.slot,
        incarnation: zone::next_incarnation(inc),
    }
    .to_u32()
}

/// The slot and optional own entry of the object `ev` moves onto the
/// battlefield (CR 614.1c, 614.12): non-`Create` moves check `entry_for` when
/// `has_entries` is set; both `Create` and non-`Create` moves pass when
/// `has_grants` is set.
fn entering_move<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
    has_entries: bool,
    has_grants: bool,
) -> Option<(usize, Option<Entry>)> {
    if ev.event_kind() != Some(K::ZoneMove) || ev.cause == Cause::Cease as u8 {
        return None;
    }
    let r = g.regions();
    if zone::unpack_dest(ev.c()).0 != zone::battlefield(r.n) {
        return None;
    }
    if ev.cause == Cause::Create as u8 {
        let own = has_entries.then(|| create_entry(prog, ev)).flatten();
        if own.is_none() && !has_grants {
            return None;
        }
        let si = usize::from(ObjRef::from_u32(ev.a).slot);
        return (si < r.slots.len()).then_some((si, own));
    }
    let si = store::resolve(r.slots, ObjRef::from_u32(ev.a))? as usize;
    let s = r.slots.get(si)?;
    let own = has_entries.then(|| entry_for(prog, ev, s, r.n)).flatten();
    if own.is_none() && !has_grants {
        return None;
    }
    Some((si, own))
}

/// Whether a non-`Create` `ZoneMove` `ev` of slot `s` would move a token that
/// has already left the battlefield `bf` (CR 111.8): such a token cannot move
/// to another zone or return to the battlefield and stays in its current zone
/// until SBA 704.5d ceases it (`Cause::Cease`).
#[inline]
fn is_stranded_slot(ev: &Event, s: &Slot, bf: u8) -> bool {
    ev.cause != Cause::Cease as u8 && s.status & zone::status::TOKEN != 0 && s.zone != bf
}

/// Whether non-`Create`, non-`Cease` `ZoneMove` `ev` of slot `s` onto the
/// battlefield would put an instant or sorcery card onto the battlefield face
/// up (CR 400.4a, 304.4, 307.4): dropped unless paired with a `TurnFaceDown`
/// (manifest or cloak, CR 701.40a, 701.58a) or already face down on the stack
/// (CR 708.2).
#[inline]
fn is_spell_entry(prog: &dyn Program, events: &[Event], ev: &Event, s: &Slot, n: usize) -> bool {
    let face = enter_face_of(ev, s);
    prog.face(s.card, face).types & crate::exec::faces::SPELL_TYPES != 0
        && !(s.status & zone::status::FACE_DOWN != 0 && s.zone == zone::stack(n))
        && !turned_face_down(events, ev)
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
    let seat = if ev.seat() != SEAT_NONE {
        ev.seat()
    } else if s.zone == zone::stack(n) {
        s.controller()
    } else {
        s.owner()
    };
    seat < 8 && left & (1u8 << seat) != 0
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
    if ev.event_kind() != Some(K::ZoneMove)
        || ev.cause == Cause::Cease as u8
        || ev.cause == Cause::Create as u8
    {
        return false;
    }
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    let left = r
        .header
        .seat_fields
        .get(core::mem::offset_of!(
            gx_state::store::d13_multiplayer::SeatHeader,
            left
        ))
        .copied()
        .unwrap_or(0);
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
    let Some(s) =
        store::resolve(r.slots, ObjRef::from_u32(ev.a)).and_then(|si| r.slots.get(usize::from(si)))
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
            && crate::replace::unearth::has_live_links(r.links_free, r.links.len())
            && crate::replace::unearth::is_unearthed(r.links, r.links_free, ev.a)
        {
            return Scan::UNEARTH;
        }
        return 0;
    }
    if is_spell_entry(prog, events, ev, s, r.n) {
        return Scan::STRANDED;
    }
    let left = r
        .header
        .seat_fields
        .get(core::mem::offset_of!(
            gx_state::store::d13_multiplayer::SeatHeader,
            left
        ))
        .copied()
        .unwrap_or(0);
    if is_departed_entry(ev, s, r.n, left) {
        return Scan::STRANDED;
    }
    // A move turned face down has no own entry (CR 708.2a) but still meets
    // entry grants as a face-down 2/2 creature (CR 614.1c, 614.12).
    if seen & Scan::ENTRIES == 0
        && (grant
            || (prog.has_entries()
                && entry_for(prog, ev, s, r.n).is_some()
                && !turned_face_down(events, ev)))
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
pub(crate) fn any<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, events: &[Event]) -> Scan {
    let mut flags = 0u8;
    let (mut bf, mut grant) = (None, None);
    for ev in events {
        if ev.event_kind() != Some(K::ZoneMove) || ev.cause == Cause::Cease as u8 {
            continue;
        }
        let to_bf = zone::unpack_dest(ev.c()).0
            == *bf.get_or_insert_with(|| zone::battlefield(g.regions().n));
        let granted = to_bf
            && prog.has_entry_grants()
            && *grant.get_or_insert_with(|| gate::battlefield_grants(&mut *g, prog));
        if ev.cause == Cause::Create as u8 {
            // CR 707.2, 614.1c, 614.12: a token meets grants and its copied
            // face's own entry (choices and counters).
            if granted || (to_bf && create_entry(prog, ev).is_some()) {
                flags |= Scan::ENTRIES;
            }
        } else {
            flags |= scan_move(g, prog, events, ev, flags, granted);
        }
        if flags == (Scan::ENTRIES | Scan::STRANDED | Scan::UNEARTH) {
            break;
        }
    }
    Scan(flags)
}

/// Inserts `ev` at row `at` with an empty applied set.
fn insert(rows: &mut Rows<'_>, at: usize, ev: Event) -> Result<(), ReplError> {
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
/// enters" choice (CR 614.1c, 614.12), which the caller must answer before
/// the batch runs.
pub(crate) fn stage<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (events, batch): (&[Event], u16),
    scan: Scan,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    for ev in events {
        if scan.has_stranded() && dropped_move(g, pcx.prog, events, ev) {
            rows.result |= crate::replace::result::SKIPPED;
            continue;
        }
        rows.push(Event { batch, ..*ev })?;
    }
    if scan.has_entries() {
        return apply(g, d, pcx, rows);
    }
    Ok(false)
}

/// Whether the entry `e` of the object in slot `si` (named `from` before
/// it moves) enters tapped (CR 614.1d, 614.1c, 614.12): always, or when its
/// condition holds for the controller it will have, `chars` pulled first.
fn tapped<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (e, si, from): (&Entry, usize, u32),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    if e.flags & flags::TAPPED != 0 {
        return Ok(true);
    }
    if e.flags & flags::TAPPED_IF == 0 {
        return Ok(false);
    }
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let ctl = g.regions().slots.get(si).map_or(0, |s| s.controller());
    let mut all = true;
    for c in &e.conds {
        all = all && crate::trigger::cond::holds(g, &*d, pcx.prog, c, ctl, from);
    }
    Ok(all)
}

/// Inserts one `AddCounters` row for object `me` at `at`.
fn insert_counter(
    rows: &mut Rows<'_>,
    at: usize,
    batch: u16,
    me: u32,
    (id, n): (u8, u16),
) -> Result<(), ReplError> {
    let c = u32::from(id) | u32::from(n) << 8;
    insert(
        rows,
        at,
        Event::new(K::AddCounters, batch).with_a(me).with_c(c),
    )
}

/// Applies an entering permanent's own `Entry` `e` (tapped, choice marks,
/// own counters) at move index `i`, inserting rows starting at `at`.
fn apply_own<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    acc: &mut grant::Counters,
    (i, mut at, si, me, ev, e): (usize, usize, usize, u32, &Event, &Entry),
) -> Result<(usize, bool), ReplError>
where
    G::Derived: Buffer,
{
    let create = ev.cause == Cause::Create as u8;
    // On `Cause::Create`, `ev.b` carries `(card, face, owner)`, never `enter_face::TAPPED`.
    if !create
        && tapped(g, d, pcx, (e, si, ev.a))?
        && let Some(r) = rows.ev.get_mut(i)
    {
        r.b |= enter_face::TAPPED;
    }
    let mut chose = false;
    for link in chosen::links(e) {
        insert(rows, at, chosen::mark_row(ev.batch, me, link))?;
        at += 1;
        chose = true;
    }
    // CR 107.3m: X is the X its spell was cast with, 0 otherwise.
    let x = if create {
        0
    } else {
        u8::try_from(g.regions().slots.get(si).map_or(0, |s| s.cast_x)).unwrap_or(u8::MAX)
    };
    for k in 0..2 {
        if let Some((id, n)) = e.counter(k, x) {
            grant::add_counter(acc, id, u16::from(n))?;
        }
    }
    Ok((at, chose))
}

/// Rewrites every staged move of `rows` whose card has an own entry or that
/// receives entering counters from a permanent's grant (CR 614.1c, 614.1d,
/// 614.12, 122.6), before `replace::own_first` and any probe. Returns whether
/// some entering move poses an "as this enters" choice (CR 614.12, 607.2).
#[inline(never)]
fn apply<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let has_entries = pcx.prog.has_entries();
    let has_grants = pcx.prog.has_entry_grants();
    let mut granters = if has_grants {
        Some(grant::Granters::read(g, d, pcx)?)
    } else {
        None
    };
    let mut choosing = false;
    let mut i = 0;
    while i < rows.n {
        let ev = *rows.ev.get(i).ok_or(ReplError::Staging)?;
        let Some((si, own)) = entering_move(g, pcx.prog, &ev, has_entries, has_grants) else {
            i += 1;
            continue;
        };
        let down = (ev.cause != Cause::Create as u8)
            .then(|| face_down_profile(rows.rows(), &ev))
            .flatten();
        let own = match own.filter(|_| down.is_none()) {
            Some(e) if !remove_all::check(g, d, pcx, si, &ev)? => Some(e),
            _ => None,
        };
        if own.is_none() && !has_grants {
            i += 1;
            continue;
        }
        let me = made_ref_of(g, &ev, si);
        let mut at = i + 1;
        while rows.ev.get(at).is_some_and(|r| {
            at < rows.n && matches!(r.event_kind(), Some(K::Attach | K::TurnFaceDown)) && r.a == me
        }) {
            at += 1;
        }
        let mut acc: grant::Counters = [(0, 0); grant::KINDS];
        if let Some(e) = own {
            let chose;
            (at, chose) = apply_own(g, d, pcx, rows, &mut acc, (i, at, si, me, &ev, &e))?;
            choosing |= chose;
        }
        if let Some(gs) = granters.as_mut()
            && let Some(ent) = grant::entering_info(g, pcx.prog, si, &ev, down)
        {
            acc = grant::counters(&mut *g, &*d, gs, pcx.prog, &ent, acc)?;
        }
        for (id, n) in acc {
            if n == 0 {
                break;
            }
            insert_counter(rows, at, ev.batch, me, (id, n))?;
            at += 1;
        }
        i = at;
    }
    Ok(choosing)
}

/// Whether object `v` is the one the nearest `ZoneMove` of its slot before
/// row `at` of `rows` makes on the battlefield (CR 608.3c, 614.1c): an
/// Aura's `Attach` or an entering permanent's `AddCounters`, named before
/// the object exists.
pub(crate) fn made<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], at: usize, v: u32) -> bool {
    let slot = ObjRef::from_u32(v).slot;
    let mv = rows
        .get(..at)
        .unwrap_or(&[])
        .iter()
        .rev()
        .find(|m| m.event_kind() == Some(K::ZoneMove) && ObjRef::from_u32(m.a).slot == slot);
    mv.is_some() && g.regions().makes(mv, v)
}

/// Whether `ev` names the object a move before it makes: an `Attach`, an
/// entering `TurnFaceDown`, or an object row of the move (`AddCounters`,
/// `Designate`, and the chosen-type/colour marks of [`chosen`]).
pub(crate) fn names_moved(ev: &Event) -> bool {
    match ev.event_kind() {
        Some(K::Attach | K::TurnFaceDown) => true,
        Some(K::AddCounters | K::Designate) => ev.seat() == SEAT_NONE,
        Some(K::LinkSet) => chosen::is_mark(ev),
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
    match ev.event_kind() {
        Some(K::Attach) => live(g, ev.b) && (live(g, ev.a) || made(g, rows, at, ev.a)),
        Some(K::TurnFaceDown) => live(g, ev.a) || made(g, rows, at, ev.a),
        Some(K::AddCounters | K::Designate) if ev.seat() == SEAT_NONE => {
            live(g, ev.a) || made(g, rows, at, ev.a)
        }
        Some(K::LinkSet) if chosen::is_mark(ev) => live(g, ev.a) || made(g, rows, at, ev.a),
        _ => {
            let prev = at.checked_sub(1).and_then(|p| rows.get(p));
            g.regions().operands_resolve(ev, prev)
        }
    }
}

/// Whether row `at` names the object a move before it makes and has no
/// other operand gone: kept through a departure while the move is
/// ([`resolves`] decides it), never dropped as gone (CR 800.4a).
pub(crate) fn names_made<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], at: usize) -> bool {
    rows.get(at).is_some_and(|ev| {
        matches!(ev.event_kind(), Some(K::Attach))
            || (ev.event_kind() == Some(K::TurnFaceDown) && made(g, rows, at, ev.a))
            || (matches!(ev.event_kind(), Some(K::AddCounters | K::Designate))
                && ev.seat() == SEAT_NONE
                && made(g, rows, at, ev.a))
            || (chosen::is_mark(ev) && made(g, rows, at, ev.a))
    })
}
