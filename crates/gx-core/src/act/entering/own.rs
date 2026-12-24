//! Own entry modifiers for entering permanents and token copies
//! (`active_entry`, `entry_for`, `create_entry`, `entering_move`, `tapped`,
//! `apply_own`; CR 614.1c, 614.1d, 614.12, 107.3m, 707.2, 719.3b).

use gx_prog::enter::{Entry, flags};
use gx_state::event::emit::enter_face;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, ZoneClass};
use gx_view::ce::part::{copy_val, level_src};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};
use gx_view::repl_index;

use super::{chapter, chosen, enter_face_of, grant, insert};
use crate::replace::{ReplError, Rows, probe};

/// The owner/controller seat of a `Cause::Create` `ZoneMove` row: `ev.seat()`
/// when `CREATE_PATCH` places the patch id in `ev.b`'s high byte (CR 707.9b),
/// else `(ev.b >> 24) as u8`.
#[inline(never)]
pub(crate) fn create_owner(ev: &Event) -> u8 {
    if ev.flags() & gx_state::event::emit::CREATE_PATCH != 0 {
        ev.seat()
    } else {
        (ev.b >> 24) as u8
    }
}

/// The copy-exception patch a created token holds (`CREATE_PATCH`, CR 707.9b), `0` for none.
pub(crate) fn create_patch(ev: &Event) -> u8 {
    if ev.cause == Cause::Create as u8 && ev.flags() & gx_state::event::emit::CREATE_PATCH != 0 {
        (ev.b >> 24) as u8
    } else {
        0
    }
}

/// The seat that puts the counters an entry stages (CR 122.6, 122.6a): the
/// controller the object enters under ([`entering_ctl`]) — the seat an effect
/// names, the resolving spell's controller from the stack, the creator for a
/// `Cause::Create` token, else the card's owner (CR 110.2a, 608.3, 707.2).
#[inline]
pub(super) fn entry_seat<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    si: usize,
    ev: &Event,
) -> u8 {
    if ev.cause == Cause::Create as u8 {
        let ctl = create_owner(ev);
        return prog.entry_counter_seat(ctl, ctl);
    }
    let r = g.regions();
    let (stack, owner) = r
        .slots
        .get(si)
        .map_or((false, 0), |s| (s.zone == zone::stack(r.n), s.owner()));
    // Engine point: wrong, the seat an effect names is not read.
    let ctl = if !stack && gx_state::mutant::on("entry-seat-not-named") {
        owner
    } else {
        entering_ctl(g, (si, ev)).0
    };
    prog.entry_counter_seat(ctl, owner)
}

/// Whether `rows` stages a layer-6 `Op::RemoveAll` `CeAdd` scoped to `me` (any object: `None`) in
/// the same batch (CR 611.2e, 613.1f, 614.12).
#[inline]
pub(super) fn staged_remove_all(
    prog: &dyn Program,
    rows: &[Event],
    payload: &[u16],
    me: Option<u32>,
) -> bool {
    !payload.is_empty() && staged_remove_all_slow(prog, rows, payload, me)
}

#[cold]
#[inline(never)]
fn staged_remove_all_slow(
    prog: &dyn Program,
    rows: &[Event],
    payload: &[u16],
    me: Option<u32>,
) -> bool {
    use gx_view::ce::part::{Op, layer};
    rows.iter().any(|r| {
        r.kind == K::CeAdd as u8
            && payload
                .get(r.a as usize..)
                .and_then(gx_state::event::emit::record_from_words)
                .is_some_and(|rec| {
                    me.is_none_or(|o| rec.scope == o)
                        && (rec.part..rec.part.saturating_add(gx_view::ce::RECORD_PARTS))
                            .map_while(|i| prog.part(rec.routine, i))
                            .any(|p| p.op == Op::RemoveAll && p.layer == layer::L6)
                })
    })
}

/// The entry of `(card, face)`, if non-empty and active at Class level 1
/// (CR 717.2a). Normalizes prototyped faces (`face == 1`, `layout::PROTOTYPE`)
/// via `chars::printed_face` so prototyped permanents and token copies of them
/// keep printed face `0`'s entry modifiers (CR 719.3b, 707.2).
#[inline]
pub(super) fn active_entry(prog: &dyn Program, card: u16, face: u8) -> Option<Entry> {
    if face & copy_val::PROFILE != 0 {
        return None;
    }
    let face = chars::printed_face(prog, card, face);
    let mut e = prog.entry(card, face);
    // Engine point (CR 715.3a): a Saga enters with two lore counters, not one.
    if gx_state::mutant::on("saga-enters-with-two-lore") {
        for p in &mut e.counters {
            if p.0 == gx_view::sba_cand::counter::LORE {
                p.1 = p.1.saturating_add(1);
            }
        }
    }
    // CR 702.155b: a read-ahead Saga has an entry with no counters of its own.
    if !e.any() && !chapter::face_ahead(prog, card, face) {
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
pub(super) fn entry_for(
    prog: &dyn Program,
    rows: &[Event],
    ev: &Event,
    s: &Slot,
    n: usize,
) -> Option<Entry> {
    if let Some((card, face)) = super::meld::face(rows, ev) {
        return active_entry(prog, card, face);
    }
    // CR 708.2, 708.4, 614.12: an already face-down object on the stack enters
    // face down without its hidden front face's own entry modifiers; a
    // face-down object off the stack enters face up unless turned face down.
    if s.status & zone::status::FACE_DOWN != 0 && s.zone == zone::stack(n) {
        return None;
    }
    let face = enter_face_of(ev, s);
    active_entry(prog, s.card, face).or_else(|| {
        // Engine point (CR 701.27i, 712.11a): entering transformed applies "as this transforms".
        (ev.b & enter_face::TRANSFORMED != 0
            && prog.has_turn_entries()
            && gx_state::mutant::on("turn-entry-on-enter-transformed"))
        .then(|| prog.turn_entry(s.card, face))
        .filter(Entry::any)
    })
}

/// The entry of a `Cause::Create` token or copy onto the battlefield
/// (CR 707.2, 614.1c, 614.12), if face up and active at Class level 1 (CR 717.2a).
#[cold]
#[inline(never)]
pub(super) fn create_entry(prog: &dyn Program, ev: &Event) -> Option<Entry> {
    let (card, face) = (ev.b as u16, (ev.b >> 16) as u8);
    (prog.has_entries() && face & copy_val::PROFILE == 0).then(|| active_entry(prog, card, face))?
}

/// The slot and optional own entry of the object `ev` moves onto the
/// battlefield (CR 614.1c, 614.12): non-`Create` moves check `entry_for` when
/// `has_entries` is set; both `Create` and non-`Create` moves pass when
/// `has_grants` is set.
pub(super) fn entering_move<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &[Event],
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
    let own = has_entries
        .then(|| entry_for(prog, rows, ev, s, r.n))
        .flatten();
    if own.is_none() && !has_grants {
        return None;
    }
    Some((si, own))
}

/// Whether the entry `e` of the object in slot `si` moved by `ev` enters
/// tapped (CR 614.1d, 614.1c, 614.12, 707.2): always, or when its condition
/// holds ([`holds`]).
fn tapped<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (e, si, ev): (&Entry, usize, &Event),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    if e.flags & flags::TAPPED != 0 {
        // Engine point (CR 603.6d): wrong, "enters tapped" lands after the
        // entry, as a trigger would put it, so the move itself carries no tap.
        if gx_state::mutant::on("entry-tap-lands-late") {
            return Ok(false);
        }
        // Engine point (CR 614.1d): the entry is read only for a permanent
        // spell that resolves, not for a permanent put onto the battlefield.
        if gx_state::mutant::on("enters-tapped-only-from-stack") {
            let r = g.regions();
            return Ok(r.slots.get(si).is_some_and(|s| s.zone == zone::stack(r.n)));
        }
        return Ok(true);
    }
    if e.flags & flags::TAPPED_IF == 0 {
        return Ok(false);
    }
    holds(g, d, pcx, &e.conds, (si, ev))
}

/// The controller the object in slot `si` moved by `ev` will have, and the
/// zone it comes from, read as it would enter (CR 614.12, 110.2a, 400.6): for
/// a `Cause::Create` the slot is still free, so the controller is
/// `(ev.b >> 24) as u8`.
fn entering_ctl<G: EmitStore + ?Sized>(g: &mut G, (si, ev): (usize, &Event)) -> (u8, u32) {
    let create = ev.cause == Cause::Create as u8;
    let ctl = if create {
        super::create_owner(ev)
    } else {
        let r = g.regions();
        r.slots
            .get(si)
            .map_or(0, |s| grant::enters_under(r.n, s, ev))
    };
    (ctl, if create { 0 } else { ev.a })
}

/// The player "you" names in the amount of a counted entry (CR 614.12, 109.5):
/// the controller the object will have, not the one its slot names before the
/// move (in a graveyard, its owner).
pub(super) fn counted_ctl<G: EmitStore + ?Sized>(g: &mut G, si: usize, ev: &Event) -> u8 {
    // Engine point: wrong, the slot's controller before the move.
    if gx_state::mutant::on("counted-entry-reads-slot-controller")
        && ev.cause != Cause::Create as u8
    {
        return g.regions().slots.get(si).map_or(0, |s| s.controller());
    }
    entering_ctl(g, (si, ev)).0
}

/// Whether every test of `conds` holds for the object in slot `si` moved by
/// `ev`, read as it would enter (CR 614.12): for the controller it will
/// have, `chars` pulled first. For `Cause::Create`, the slot is still free so
/// the entering controller comes from `(ev.b >> 24) as u8`.
fn holds<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    conds: &[gx_prog::spell::Cond],
    (si, ev): (usize, &Event),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let (ctl, from) = entering_ctl(g, (si, ev));
    let mut all = true;
    for c in conds {
        all = all && crate::trigger::cond::holds(g, &*d, pcx.prog, c, ctl, from, None);
    }
    Ok(all)
}

/// Applies an entering permanent's own `Entry` `e` (tapped, choice marks,
/// own counters) at move index `i`, inserting rows starting at `at`.
pub(super) fn apply_own<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (acc, defer): &mut (&mut grant::Counters, &mut Option<bool>),
    (i, mut at, si, me, ev, e): (usize, usize, usize, u32, &Event, &Entry),
) -> Result<(usize, bool), ReplError>
where
    G::Derived: Buffer,
{
    let create = ev.cause == Cause::Create as u8;
    // CR 614.1c, 616.1c, 707.2: "may enter as a copy" is asked first and the rest of its entry is
    // staged once the answer is known (`copying::restage`).
    if e.copies().is_some() && !create {
        return Ok((super::copying::stage_mark(rows, at, (ev.batch, me))?, true));
    }
    // CR 614.1c, 614.12, 701.20a, 118.12: a reveal land with a card to reveal
    // asks its controller (the mark below) and is tapped when they decline;
    // with none it enters tapped and nothing is asked.
    let mut tap = tapped(g, d, pcx, (e, si, ev))?;
    let mut reveal = None;
    if !tap {
        (tap, reveal) = revealed(g, d, pcx, (e, si, ev))?;
    }
    // CR 616.1e, 616.1f: beside another effect on this entering the choice is part of the object's
    // own option of the order and is asked when that option is applied ([`deferred_own`]).
    let waits =
        (e.riot || reveal.is_some()) && !create && beside((g, d, pcx), rows.rows(), defer, i)?;
    let mut chose = false;
    if waits {
        rows.result |= crate::replace::result::OWN_DEFERRED;
    } else if let Some(card) = reveal {
        at = stage_reveal(g, rows, (at, ev.batch, me), card)?;
        chose = true;
    }
    for link in chosen::links(e) {
        insert(rows, at, chosen::mark_row(ev.batch, me, link))?;
        at += 1;
        chose = true;
    }
    // CR 702.155b, 715.3b: a Saga with read ahead chooses its lore count as it
    // enters; its one lore row (merged with granted counters) is raised to the
    // answer by the entry stage.
    if chapter::ahead(g, pcx.prog, rows.rows(), ev) {
        insert(
            rows,
            at,
            chosen::mark_row(ev.batch, me, chapter::READ_AHEAD_LINK),
        )?;
        at += 1;
        chose = true;
        grant::add_counter(acc, gx_view::sba_cand::counter::LORE, 1)?;
    }
    // CR 702.136a: riot's choice is asked before phase 1 runs; its +1/+1
    // counter row (merged with the others) is lowered by one by the entry
    // stage when its controller chooses haste.
    if e.riot && !waits {
        insert(
            rows,
            at,
            chosen::mark_row(ev.batch, me, crate::chosen::RIOT_LINK),
        )?;
        at += 1;
        chose = true;
        grant::add_counter(acc, gx_view::sba_cand::counter::PLUS_ONE, 1)?;
    }
    // CR 702.98a: unleash's choice is asked before phase 1 runs, like riot's;
    // its +1/+1 counter row is lowered by one by the entry stage when its
    // controller declines. The mark stays either way (block check).
    if e.unleash {
        insert(
            rows,
            at,
            chosen::mark_row(ev.batch, me, crate::chosen::UNLEASH_LINK),
        )?;
        at += 1;
        chose = true;
        grant::add_counter(acc, gx_view::sba_cand::counter::PLUS_ONE, 1)?;
    }
    let (more, picks) = pick_marks(rows, acc, (at, ev.batch, me), e)?;
    (at, chose) = (more, chose || picks);
    stage_own_mods((g, d, pcx), rows, (acc, defer), (i, si, ev, e, tap))?;
    Ok((at, chose))
}

/// What the entry `e`'s "you may reveal a card; if you don't, it enters tapped" does to the move
/// `ev` of slot `si` (CR 614.1c, 614.12): whether it is tapped with nothing to ask, and the card to
/// ask for.
fn revealed<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (e, si, ev): (&Entry, usize, &Event),
) -> Result<(bool, Option<u32>), ReplError>
where
    G::Derived: Buffer,
{
    if e.reveal.kind == gx_prog::spell::cond::NONE {
        return Ok((false, None));
    }
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let cf = entering_ctl(g, (si, ev));
    let card = crate::trigger::cond::first_match(g, &*d, pcx.prog, &e.reveal, cf);
    Ok((card.is_none(), card))
}

/// Stages the mark (asked) of a reveal land at `at` and the reveal of `card` it stands for (every
/// player sees the card, CR 701.20a); declining drops both and taps the land. Returns the next row.
fn stage_reveal<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (at, batch, me): (usize, u16, u32),
    card: u32,
) -> Result<usize, ReplError> {
    let mark = chosen::mark_row(batch, me, crate::chosen::REVEAL_LINK);
    insert(rows, at, mark)?;
    let all = (1u32 << g.regions().n) - 1;
    let shown = Event::new(K::Reveal, batch).with_a(card).with_b(all);
    insert(rows, at + 1, shown)?;
    Ok(at + 2)
}

/// Whether another replacement effect applies to the move at row `i`, so that the object's own
/// choice waits for the order (CR 616.1, 616.1e). `defer` is the batch's answer, read once; a copy
/// answered before phase 1 holds `Some(false)`.
#[cold]
#[inline(never)]
fn beside<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rs: &[Event],
    defer: &mut Option<bool>,
    i: usize,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 616.1e, wrong): the object's own choice is always applied last.
    if gx_state::mutant::on("own-entry-choice-always-last") {
        return Ok(false);
    }
    let any = match *defer {
        Some(v) => v,
        None => *defer.insert(should_defer_own((g, d, pcx), rs, i..rs.len())?),
    };
    Ok(any && should_defer_own((g, d, pcx), rs, i..i + 1)?)
}

/// Applies or defers an entering permanent's own tap/counter modifiers (CR 614.1c, 616.1e).
fn stage_own_mods<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    (acc, defer): (&mut grant::Counters, &mut Option<bool>),
    (i, si, ev, e, tap): (usize, usize, &Event, &Entry, bool),
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    if ev.cause == Cause::Create as u8 {
        if tap && let Some(r) = rows.ev.get_mut(i) {
            *r = r.with_flags(r.flags() | enter_face::CREATE_TAPPED);
        }
        return collect_own_counters((g, d, pcx), (si, ev, e), acc);
    }
    let mut own_acc: grant::Counters = [(0, 0); grant::KINDS];
    collect_own_counters((g, d, pcx), (si, ev, e), &mut own_acc)?;
    if !tap && own_acc[0].1 == 0 {
        return Ok(());
    }
    let d0 = match *defer {
        Some(v) => v,
        None => *defer.insert(should_defer_own((g, d, pcx), rows.rows(), i..rows.n)?),
    };
    if d0 {
        rows.result |= crate::replace::result::OWN_DEFERRED;
        return Ok(());
    }
    if tap && let Some(r) = rows.ev.get_mut(i) {
        r.b |= enter_face::TAPPED;
    }
    for (id, n) in own_acc.into_iter().take_while(|p| p.1 != 0) {
        grant::add_counter(acc, id, n)?;
    }
    Ok(())
}

/// Adds an entering permanent's own fixed, X, conditional, and counted counters
/// into `acc` (CR 107.3m, 122.6, 614.1c, 614.12).
fn collect_own_counters<G: EmitStore + Source + ?Sized>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    (si, ev, e): (usize, &Event, &Entry),
    acc: &mut grant::Counters,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 107.3m): wrong, an entering permanent's X reads 0.
    let x = if ev.cause == Cause::Create as u8 || gx_state::mutant::on("enter-x-reads-zero") {
        0
    } else {
        u8::try_from(g.regions().slots.get(si).map_or(0, |s| s.cast_x)).unwrap_or(u8::MAX)
    };
    for k in 0..2 {
        if let Some((id, n)) = e.counter(k, x) {
            if k == 1
                && e.pair1_if.kind != gx_prog::spell::cond::NONE
                && !gx_state::mutant::on("enter-pair1-if-ignored")
                && !holds(g, d, pcx, core::slice::from_ref(&e.pair1_if), (si, ev))?
            {
                continue;
            }
            grant::add_counter(acc, id, u16::from(n))?;
        }
    }
    if let Some(c) = e.counted() {
        let n = super::counted_amount(g, d, pcx, c, (si, ev))?;
        grant::add_counter(acc, e.counters[0].0, n)?;
    }
    Ok(())
}

/// Whether any non-`Create` entering move in `rs[span]` meets an entering replacement
/// (CR 614.1c, 614.12, 616.1e); when false, own modifiers stay inline so phase 1 pays nothing.
#[cold]
#[inline(never)]
fn should_defer_own<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rs: &[Event],
    span: core::ops::Range<usize>,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let mask = K::ZoneMove.mask();
    if gx_state::mutant::on("own-entry-not-616-candidate")
        || repl_index::may_hear(&*g, &mut *d, pcx.prog).is_some_and(|k| k & mask == 0)
    {
        return Ok(false);
    }
    repl_index::refresh_only(&*g, &mut *d, &pcx.prog, &mut pcx.work).map_err(ReplError::Derive)?;
    let dv: &G::Derived = &*d;
    let idx = repl_index::read(dv).map_err(ReplError::Derive)?;
    let (ch, bf) = (dv.view(), zone::battlefield(g.regions().n));
    Ok(idx.kinds() & mask != 0
        && idx.zq() & ZoneClass::Enter.bit() != 0
        && rs.get(span).unwrap_or(&[]).iter().any(|ev| {
            ev.kind == K::ZoneMove as u8
                && ev.cause != Cause::Create as u8
                && ev.cause != Cause::Cease as u8
                && zone::unpack_dest(ev.c()).0 == bf
                && !repl_index::is_empty(&probe(g, pcx.prog, &idx, &ch, ev, &repl_index::EMPTY, rs))
        }))
}

/// Whether `rows` holds a mark of `me` with `link`, answered or not.
pub(super) fn marked(rows: &[Event], me: u32, link: u16) -> bool {
    rows.iter()
        .any(|r| r.a == me && chosen::link_of(r) == Some(link))
}

/// Probes (`apply == false`) or applies (`apply == true`) `cursor`'s deferred own entering
/// modifier in phase 1 (CR 614.1c, 616.1e, 616.1f). Its choice (a reveal, riot) is staged as a mark
/// that phase 1 has answered before anything else applies ([`chosen::own_asked`]); one whose mark
/// is in the batch already was asked outside the order.
#[cold]
#[inline(never)]
pub(crate) fn deferred_own<G: EmitStore + Source + ?Sized>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    cursor: usize,
    apply: bool,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let ev = *rows.ev.get(cursor).ok_or(ReplError::Staging)?;
    let rs = rows.rows();
    let Some((si, Some(e))) = (ev.cause != Cause::Create as u8)
        .then(|| entering_move(g, pcx.prog, rs, &ev, true, false))
        .flatten()
    else {
        return Ok(false);
    };
    let (down, mf) = (
        super::face_down_profile(rs, &ev),
        super::meld::face(rs, &ev),
    );
    if asks_copy(Some(e), &ev)
        || (down.is_some() && !super::face_down_entry_kept())
        || super::remove_all::check(g, d, pcx, (si, mf, 0), &ev)?
    {
        return Ok(false);
    }
    let me = super::made_ref_of(g, &ev, si);
    let mut tap = tapped(g, d, pcx, (&e, si, &ev))?;
    let mut reveal = None;
    if !tap {
        (tap, reveal) = revealed(g, d, pcx, (&e, si, &ev))?;
    }
    let rs = rows.rows();
    reveal = reveal.filter(|_| !marked(rs, me, crate::chosen::REVEAL_LINK));
    let riot = e.riot && !marked(rs, me, crate::chosen::RIOT_LINK);
    let mut acc: grant::Counters = [(0, 0); grant::KINDS];
    collect_own_counters((g, d, pcx), (si, &ev, &e), &mut acc)?;
    let has = tap || acc[0].1 != 0 || reveal.is_some() || riot;
    if apply && has {
        stage_choice(g, rows, (cursor, ev.batch, me), (reveal, riot), &mut acc)?;
        rows.result |= crate::replace::result::OWN_APPLIED | crate::replace::result::MODIFIED;
        if tap && let Some(r) = rows.ev.get_mut(cursor) {
            r.b |= enter_face::TAPPED;
        }
        if acc[0].1 != 0 {
            merge_own_counters(g, pcx.prog, rows, (cursor, si, &ev), acc)?;
        }
    }
    Ok(has)
}

/// Stages the choice of the object `me`, whose move is row `cursor`, right after the move and what
/// belongs to it: the card its reveal asks for, and riot's mark with its counter in `acc`.
fn stage_choice<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (cursor, batch, me): (usize, u16, u32),
    (reveal, riot): (Option<u32>, bool),
    acc: &mut grant::Counters,
) -> Result<(), ReplError> {
    let own = |r: &&Event| super::meld::is_child_after_move(r) && r.a == me;
    let mut at = cursor + 1;
    at += rows.rows().iter().skip(at).take_while(own).count();
    if let Some(card) = reveal {
        at = stage_reveal(g, rows, (at, batch, me), card)?;
    }
    if riot {
        stage_riot(rows, (at, batch, me), acc)?;
    }
    Ok(())
}

/// Stages riot's mark for `me` at `at`, with its +1/+1 counter in `acc` (CR 702.136a). Returns the
/// next row.
pub(super) fn stage_riot(
    rows: &mut Rows<'_>,
    (at, batch, me): (usize, u16, u32),
    acc: &mut grant::Counters,
) -> Result<usize, ReplError> {
    insert(
        rows,
        at,
        chosen::mark_row(batch, me, crate::chosen::RIOT_LINK),
    )?;
    grant::add_counter(acc, gx_view::sba_cand::counter::PLUS_ONE, 1)?;
    Ok(at + 1)
}

fn merge_own_counters<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
    (cursor, si, ev): (usize, usize, &Event),
    acc: grant::Counters,
) -> Result<(), ReplError> {
    let (me, seat) = (
        super::made_ref_of(g, ev, si),
        super::entry_seat(g, prog, si, ev),
    );
    let mut at = cursor + 1;
    let is_child = |r: &Event| {
        r.kind == K::Reveal as u8
            || (r.a == me
                && (super::meld::is_child_after_move(r)
                    || chosen::is_mark(r)
                    || r.kind == K::AddCounters as u8))
    };
    while at < rows.n && rows.ev.get(at).is_some_and(is_child) {
        at += 1;
    }
    for (id, n) in acc.into_iter().take_while(|p| p.1 != 0) {
        let same =
            |r: &Event| r.kind == K::AddCounters as u8 && r.a == me && (r.c() & 0xff) as u8 == id;
        if let Some(j) = (cursor + 1..rows.n).find(|&j| rows.ev.get(j).is_some_and(same))
            && let Some(r) = rows.ev.get_mut(j)
        {
            *r = r
                .with_c(u32::from(id) | (r.c() >> 8).saturating_add(u32::from(n)).min(0xFFFF) << 8);
        } else {
            super::insert_counter(rows, at, ev.batch, me, seat, (id, n))?;
            at += 1;
        }
    }
    Ok(())
}

/// Where the entering object is: its slot, ref, the next mark row,
/// the face it enters down as, and whether its own entry has unleash.
type Where = (usize, u32, usize, Option<u8>, Option<Entry>);

/// Whether the move `ev` has the "may enter as a copy" of `entry` to ask (CR 614.1c, 707.2): its
/// grants are read once the copy is answered, for the card it enters as (CR 616.1c;
/// `copying::restage`).
pub(super) fn asks_copy(entry: Option<Entry>, ev: &Event) -> bool {
    ev.cause != Cause::Create as u8 && entry.is_some_and(|e| e.copies().is_some())
}

/// What battlefield permanents grant the object slot `si` entering by `ev`
/// (CR 614.1c, 614.12): their counters into `acc`, and the mark rows of the
/// choices they pose at `at` (riot, unleash, read ahead; CR 702.136a, 702.98a, 702.155a). Returns the next row and whether a
/// choice was posed.
pub(super) fn granted<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    (rows, gs, acc): (
        &mut Rows<'_>,
        &mut grant::Granters<'_>,
        &mut grant::Counters,
    ),
    (si, me, at, down, own): Where,
    ev: &Event,
) -> Result<(usize, bool), ReplError>
where
    G::Derived: Buffer,
{
    if asks_copy(own, ev) {
        return Ok((at, false));
    }
    let own_unleash = own.is_some_and(|e| e.unleash);
    let Some(mut ent) = grant::entering_info(g, pcx.prog, rows.rows(), si, ev, down) else {
        return Ok((at, false));
    };
    super::retype::project(g, d, pcx, &mut ent, si, ev)?;
    // Read ahead is redundant (CR 702.155c): an object that asks it already is
    // not asked again. Each instance of riot or unleash works separately
    // (CR 702.136b, 702.98a).
    let ahead = chapter::ahead(g, pcx.prog, rows.rows(), ev);
    let mut asked;
    (*acc, asked) = grant::counters(&mut *g, &*d, gs, pcx.prog, (&ent, ahead), *acc)?;
    // Wrong engine (CR 702.98a): a grant of unleash to an object that has it
    // already is not asked (one mark per kind).
    if own_unleash && gx_state::mutant::on("granted-choice-asked-once") {
        asked.unleash = 0;
    }
    if asked.none() {
        return Ok((at, false));
    }
    Ok((granted_marks(rows, at, (ev.batch, me), asked)?, true))
}

/// Stages the mark rows of the choices battlefield permanents grant the
/// entering object `me` (riot, unleash, read ahead; CR 614.1c, 702.136a, 702.98a, 702.155a) at
/// `at`, one row for each instance, before its counters: the entry stage lowers
/// the +1/+1 counter row the grants added, or raises the Saga's lore row, by
/// the answers. Returns the next row.
pub(super) fn granted_marks(
    rows: &mut Rows<'_>,
    mut at: usize,
    (batch, me): (u16, u32),
    asked: grant::Asked,
) -> Result<usize, ReplError> {
    let ahead = u8::from(asked.ahead);
    for (n, link, flag) in [
        (asked.riot, crate::chosen::RIOT_LINK, 0),
        (asked.unleash, crate::chosen::UNLEASH_LINK, 1),
        (ahead, chapter::READ_AHEAD_LINK, 0),
    ] {
        for _ in 0..n {
            // Operand 1 marks a granted instance (`replace::entry::kept_value`).
            insert(rows, at, chosen::mark_row(batch, me, link).with_c(flag))?;
            at += 1;
        }
    }
    Ok(at)
}

/// Stages the mark rows of devour's and amplify's pick lists and tribute's opponent
/// (CR 702.82a, 702.38a, 702.104a) at `at`: asked before phase 1 runs, with a +1/+1
/// counter row (merged with the others) of one counter that the answer sets to the
/// amount it earns. Returns the next row and
/// whether a list was posed.
fn pick_marks(
    rows: &mut Rows<'_>,
    acc: &mut grant::Counters,
    (mut at, batch, me): (usize, u16, u32),
    e: &Entry,
) -> Result<(usize, bool), ReplError> {
    let mut posed = false;
    for (n, link) in [
        (e.devour, crate::chosen::DEVOUR_LINK),
        (e.amplify, crate::chosen::AMPLIFY_LINK),
        (e.tribute, crate::chosen::TRIBUTE_LINK),
    ] {
        if n != 0 {
            insert(rows, at, chosen::mark_row(batch, me, link))?;
            at += 1;
            posed = true;
            grant::add_counter(acc, gx_view::sba_cand::counter::PLUS_ONE, 1)?;
        }
    }
    Ok((at, posed))
}
