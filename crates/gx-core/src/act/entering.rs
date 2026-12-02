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
//! event), and each counter pair adds an `AddCounters` row naming the
//! object the move makes, placed after the move and any `Attach` of that
//! object (the pattern of `control::resolve`'s `entering_attach`).
//!
//! "Enters tapped unless ..." ([`flags::TAPPED_IF`]) tests the entry's
//! conditions with the trigger path's evaluator (`trigger::cond::holds`), for
//! the controller the permanent will have, before the batch is written: the
//! permanent is not yet on the battlefield (CR 614.12), so "other lands" and
//! "lands" count the same set. It pulls `chars` once, only for a batch that
//! holds such an entry.
//!
//! Rows that name the object a move makes ([`made`], [`resolves`]) are the
//! one definition phase 1 (`replace::entering`) and the departure rebuild
//! (`control::replace::rebuild`) read.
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
use gx_view::ce::part::level_src;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use crate::replace::{ReplError, Rows};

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

/// Whether `rows` holds a `TurnFaceDown` naming the object `ZoneMove` `ev`
/// makes (CR 701.40a, 701.58a, 708.2, 614.12): a card put onto the
/// battlefield face down skips its hidden front face's own entry modifiers.
#[inline]
fn turned_face_down(rows: &[Event], ev: &Event) -> bool {
    if rows.len() <= 1 {
        return false;
    }
    let me = made_ref(ev);
    rows.iter()
        .any(|r| r.event_kind() == Some(K::TurnFaceDown) && r.a == me)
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
    let face = enter_face_of(ev, s);
    let e = prog.entry(s.card, face);
    if !e.any() {
        return None;
    }
    // CR 717.2a: an entering object is at no Class level above 1.
    let active = chars::record_active(
        prog,
        chars::level_of(prog, 0),
        (s.card, face),
        level_src::ENTRY,
        0,
    );
    active.then_some(e)
}

/// The slot and entry of the object `ev` moves, when `ev` is a `ZoneMove`
/// onto the battlefield (not a `Create`) of a card with an entry.
fn entry_of<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ev: &Event,
) -> Option<(usize, Entry)> {
    if ev.event_kind() != Some(K::ZoneMove) || ev.cause == Cause::Create as u8 {
        return None;
    }
    let r = g.regions();
    if zone::unpack_dest(ev.c()).0 != zone::battlefield(r.n) {
        return None;
    }
    let si = store::resolve(r.slots, ObjRef::from_u32(ev.a))? as usize;
    let s = r.slots.get(si)?;
    entry_for(prog, ev, s, r.n).map(|e| (si, e))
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

/// Whether `ev` is an impossible move dropped at staging: a token that has
/// already left the battlefield (CR 111.8) or a face-up instant or sorcery
/// card entering the battlefield (CR 400.4a, 304.4, 307.4).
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
    store::resolve(r.slots, ObjRef::from_u32(ev.a))
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_some_and(|s| {
            is_stranded_slot(ev, s, bf)
                || (zone::unpack_dest(ev.c()).0 == bf && is_spell_entry(prog, events, ev, s, r.n))
        })
}

/// Checks one non-`Create`, non-`Cease` `ZoneMove` row for a dropped move
/// (CR 111.8, 400.4a) or an own entry onto the battlefield (CR 614.12),
/// resolving its slot once.
#[inline(never)]
fn scan_move<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    events: &[Event],
    ev: &Event,
    seen: u8,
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
    if zone::unpack_dest(ev.c()).0 != bf {
        return 0;
    }
    if is_spell_entry(prog, events, ev, s, r.n) {
        return Scan::STRANDED;
    }
    if seen & Scan::ENTRIES == 0
        && prog.has_entries()
        && entry_for(prog, ev, s, r.n).is_some()
        && !turned_face_down(events, ev)
    {
        return Scan::ENTRIES;
    }
    0
}

/// Scans `events` in a single pass for own entries (CR 614.12) and dropped
/// moves (stranded tokens, CR 111.8; face-up instant/sorcery moves onto the
/// battlefield, CR 400.4a).
#[inline]
pub(crate) fn any<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, events: &[Event]) -> Scan {
    let mut flags = 0u8;
    for ev in events {
        if ev.event_kind() != Some(K::ZoneMove)
            || ev.cause == Cause::Create as u8
            || ev.cause == Cause::Cease as u8
        {
            continue;
        }
        flags |= scan_move(g, prog, events, ev, flags);
        if flags == (Scan::ENTRIES | Scan::STRANDED) {
            break;
        }
    }
    Scan(flags)
}

/// Inserts `ev` at row `at` with an empty applied set.
fn insert(rows: &mut Rows, at: usize, ev: Event) -> Result<(), ReplError> {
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
/// is [`any`]'s answer.
pub(crate) fn stage<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows,
    (events, batch): (&[Event], u16),
    scan: Scan,
) -> Result<(), ReplError>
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
        apply(g, d, pcx, rows)?;
    }
    Ok(())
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

/// Rewrites every staged move of `rows` whose card has an entry (CR
/// 614.1c, 614.1d, 122.6), before `replace::own_first` and any probe.
fn apply<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let mut i = 0;
    while i < rows.n {
        let ev = *rows.ev.get(i).ok_or(ReplError::Staging)?;
        let Some((si, e)) = entry_of(g, pcx.prog, &ev) else {
            i += 1;
            continue;
        };
        if turned_face_down(rows.rows(), &ev) {
            i += 1;
            continue;
        }
        if tapped(g, d, pcx, (&e, si, ev.a))?
            && let Some(r) = rows.ev.get_mut(i)
        {
            r.b |= enter_face::TAPPED;
        }
        let me = made_ref(&ev);
        // CR 107.3m: X is the X its spell was cast with, 0 otherwise.
        let x = g.regions().slots.get(si).map_or(0, |s| s.cast_x);
        let x = u8::try_from(x).unwrap_or(u8::MAX);
        let mut at = i + 1;
        while rows
            .ev
            .get(at)
            .is_some_and(|r| at < rows.n && r.event_kind() == Some(K::Attach) && r.a == me)
        {
            at += 1;
        }
        for k in 0..2 {
            if let Some((id, n)) = e.counter(k, x) {
                let c = u32::from(id) | u32::from(n) << 8;
                insert(
                    rows,
                    at,
                    Event::new(K::AddCounters, ev.batch).with_a(me).with_c(c),
                )?;
                at += 1;
            }
        }
        i = at;
    }
    Ok(())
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
    })
}
