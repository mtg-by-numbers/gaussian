//! Own entry modifiers for entering permanents and token copies
//! (`active_entry`, `entry_for`, `create_entry`, `entering_move`, `tapped`,
//! `apply_own`; CR 614.1c, 614.1d, 614.12, 107.3m, 707.2, 719.3b).

use gx_prog::enter::{Entry, flags};
use gx_state::event::emit::enter_face;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause};
use gx_view::ce::part::{copy_val, level_src};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use super::asks::{self, Choices};
use super::exceptions::Exceptions;
use super::{chapter, chosen, enter_face_of, grant, insert};
use crate::replace::{ReplError, Rows};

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

/// The player a created token enters under: its creator, or the one that a replacement names (CR 111.2,
/// 616.1b).
pub(crate) fn create_ctl(ev: &Event) -> u8 {
    zone::under(ev.c()).unwrap_or_else(|| create_owner(ev))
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
        let ctl = create_ctl(ev);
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
pub(crate) fn staged_remove_all(
    prog: &dyn Program,
    rows: &[Event],
    payload: &[u16],
    me: Option<u32>,
) -> bool {
    let adds = |r: &Event| r.kind == K::CeAdd as u8;
    !payload.is_empty() && rows.iter().any(adds) && staged_remove_all_slow(prog, rows, payload, me)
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
    if crate::exec::effect::arrival::keeps_enter_modifiers() {
        return false;
    }
    rows.iter().any(|r| {
        r.kind == K::CeAdd as u8
            // What a permanent makes of others takes no abilities (`gx-compile::enter::becomes`).
            && !super::changed::is_made(r)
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

/// The entry of an object with the copiable value `v`: what its card says, and of a copy of a merged permanent
/// what every card of it says (CR 614.1c, 702.140e, 707.2, 614.12).
#[inline]
pub(crate) fn value_entry(prog: &dyn Program, patches: &[Patch], v: u32) -> Option<Entry> {
    let top = active_entry(prog, copy_val::card(v), copy_val::face(v));
    if copy_val::patch(v) == 0 || !prog.has_entries() {
        return top;
    }
    joined(prog, patches, v, top).unwrap_or(top)
}

/// The entry of the one card of the value `v` that has one, the top's being `top`; `None` when two of them say how it
/// enters. A merged permanent has at most one card without mutate, and no card with mutate has such a text.
#[cold]
#[inline(never)]
fn joined(
    prog: &dyn Program,
    patches: &[Patch],
    v: u32,
    top: Option<Entry>,
) -> Option<Option<Entry>> {
    // Engine point (CR 702.140e, wrong): only the top card of what is copied says how the copy enters.
    if gx_state::mutant::on("copy-enters-by-the-top-card") {
        return Some(top);
    }
    let mut all = top;
    for (card, face) in chars::lower_faces(prog, patches, copy_val::patch(v)) {
        let Some(e) = active_entry(prog, card, face) else {
            continue;
        };
        // How the effect that made a token put it onto the battlefield is no text of it (CR 707.2).
        let e = Entry {
            made_tapped: false,
            ..e
        };
        // CR 702.145b, 723.3a, 707.5: day and night, a prepare spell and an "as a copy" are read of the top alone.
        if e.bound != 0 || e.prepared || e.copies().is_some() {
            return None;
        }
        if all.is_some() {
            return None;
        }
        all = Some(e);
    }
    Some(all.filter(Entry::any))
}

/// Whether [`value_entry`] can't say how a copy with the value `v` enters, as more than one of its cards says it
/// (CR 702.140e, 707.2, 614.12): such a copy is a counted stall, never a wrong entry.
pub(crate) fn entries_clash(prog: &dyn Program, patches: &[Patch], v: u32) -> bool {
    prog.has_entries()
        && copy_val::patch(v) != 0
        && joined(prog, patches, v, {
            active_entry(prog, copy_val::card(v), copy_val::face(v))
        })
        .is_none()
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
pub(crate) fn create_entry(
    (prog, patches): (&dyn Program, &[Patch]),
    rows: &[Event],
    ev: &Event,
) -> Option<Entry> {
    let (card, face) = (ev.b as u16, (ev.b >> 16) as u8);
    if !prog.has_entries() || face & copy_val::PROFILE != 0 {
        return None;
    }
    let made = Exceptions::of(rows, ev);
    let v = copy_val::pack(card, face, made.id());
    made.over(patches, |all| value_entry(prog, all, v))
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
        let own = has_entries
            .then(|| create_entry((prog, r.patches), rows, ev))
            .flatten();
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
    (rs, e, si, ev): (&[Event], &Entry, usize, &Event),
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
    holds(g, d, pcx, &e.conds, (rs, si, ev))
}

/// The controller the object in slot `si` moved by `ev` will have, and the
/// zone it comes from, read as it would enter (CR 614.12, 110.2a, 400.6): for
/// a `Cause::Create` the slot is still free, so the controller is
/// `(ev.b >> 24) as u8`.
fn entering_ctl<G: EmitStore + ?Sized>(g: &mut G, (si, ev): (usize, &Event)) -> (u8, u32) {
    let create = ev.cause == Cause::Create as u8;
    let ctl = if create {
        create_ctl(ev)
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
pub(crate) fn counted_ctl<G: EmitStore + ?Sized>(g: &mut G, si: usize, ev: &Event) -> u8 {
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
    (rs, si, ev): (&[Event], usize, &Event),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    let (ctl, from) = entering_ctl(g, (si, ev));
    let mut all = true;
    for c in conds {
        // CR 107.3g: the X of a copied card is 0, whatever was chosen for the copier's.
        let no_x = c.kind == gx_prog::spell::cond::CAST_X && super::copying::ends_x(rs, ev);
        all = all
            && if no_x {
                crate::trigger::cond::compare(0, c.cmp, c.value)
            } else {
                crate::trigger::cond::holds(g, &*d, pcx.prog, c, ctl, from, None)
            };
    }
    Ok(all)
}

/// The counters [`apply_own`] stages, those it reads for [`granted`] (the object's own, staged now or left
/// to the order of CR 616.1e), the batch's answer whether they wait, and whether the entry is `late`.
pub(super) type OwnMods<'a> = (
    &'a mut grant::Counters,
    &'a mut grant::Counters,
    &'a mut Option<bool>,
    bool,
);

/// Applies an entering permanent's own `Entry` `e` (tapped, choice marks,
/// own counters) at move index `i`, inserting rows starting at `at`. `late`: the entry is a created
/// token's, staged when phase 1 reaches it ([`super::late`]).
pub(super) fn apply_own<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    (acc, with, defer, late): &mut OwnMods<'_>,
    (i, mut at, si, me, ev, e): (usize, usize, usize, u32, &Event, &Entry),
) -> Result<(usize, bool), ReplError>
where
    G::Derived: Buffer,
{
    // CR 616.1b: under whose control it enters goes before all the rest, which reads its controller.
    if asks_under(e, ev) {
        return Ok((super::under::stage_mark(rows, at, (ev.batch, me))?, true));
    }
    // CR 614.1c, 616.1c, 707.2: "may enter as a copy" is asked first and the rest of its entry is
    // staged once the answer is known (`copying::restage`). A token that is a copy of such a permanent
    // has that text too (CR 707.5).
    if asks_copy(Some(*e), ev) {
        return Ok((super::copying::stage_mark(rows, at, (ev.batch, me))?, true));
    }
    let tap = tapped(g, d, pcx, (rows.rows(), e, si, ev))?;
    // CR 614.1c: the keyword it enters with stays on it as a mark; whatever orders its counters leaves it.
    let kw = crate::marks::link::ENTERED_KEYWORD;
    if e.gives != 0
        && !asks::marked(rows.rows(), me, kw)
        && holds(
            g,
            d,
            pcx,
            core::slice::from_ref(&e.pair1_if),
            (rows.rows(), si, ev),
        )?
    {
        let mark = Event::new(K::LinkSet, ev.batch).with_a(me);
        insert(
            rows,
            at,
            mark.with_b(u32::from(kw) | u32::from(e.gives) << 16),
        )?;
        at += 1;
    }
    if let Some(r) = with_ability((g, d, pcx), rows, (me, si, ev), e)? {
        insert(rows, at, r)?;
        at += 1;
    }
    // CR 616.1e, 616.1f: beside another effect on this entering the choices are part of the object's
    // own option of the order and are asked when that option is applied ([`deferred_own`]).
    let early = super::retype::asked_early(g, pcx.prog, rows.rows(), (si, ev, e));
    let mut asks = Choices::of(e, chapter::ahead(g, pcx.prog, rows.rows(), ev)).early(early);
    if asks.counters_if()
        && !holds(
            g,
            d,
            pcx,
            core::slice::from_ref(&e.pair1_if),
            (rows.rows(), si, ev),
        )?
    {
        asks = asks.no_counters();
    }
    let can_wait = ev.cause != Cause::Create as u8 || (*late && !picks_objects(e));
    let mut chose = !asks.none();
    if chose && can_wait && asks::beside((g, d, pcx), rows, defer, i)? {
        rows.result |= crate::replace::result::OWN_DEFERRED;
        chose = false;
    } else {
        at = asks.stage(rows, (at, ev.batch, me), acc)?;
    }
    let (more, picks) = pick_marks(rows, acc, (at, ev.batch, me), e)?;
    (at, chose) = (more, chose || picks);
    stage_own_mods(
        (g, d, pcx),
        rows,
        (acc, with, defer, can_wait),
        (i, si, ev, e, tap),
    )?;
    Ok((at, chose))
}

/// The row of the ability that the permanent `me` enters with (CR 614.1c, 614.12, 702.33d, 702.138c): an effect that
/// is on it for as long as it is there. `None` without one, when its test does not hold, or once it is staged.
fn with_ability<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &Rows<'_>,
    (me, si, ev): (u32, usize, &Event),
    e: &Entry,
) -> Result<Option<Event>, ReplError>
where
    G::Derived: Buffer,
{
    let Some(with) = e.with else {
        return Ok(None);
    };
    let what = u32::from(with.routine) | u32::from(with.part) << 16;
    let is = |r: &Event| super::changed::is_made(r) && r.a == me && r.b & 0x00FF_FFFF == what;
    let test = core::slice::from_ref(e.with_if());
    // Engine point (CR 614.1c, wrong): the ability comes whatever its test says.
    let any = gx_state::mutant::on("enter-ability-if-ignored");
    if rows.rows().iter().any(is) || !any && !holds(g, d, pcx, test, (rows.rows(), si, ev))? {
        return Ok(None);
    }
    let (ctl, _) = entering_ctl(g, (si, ev));
    with_row((g, pcx.prog), rows, (me, ctl, ev.batch), with).map(Some)
}

/// The row of the effect `with` on the object `me`, that `ctl` will control, as it enters.
pub(super) fn with_row<G: EmitStore + ?Sized>(
    (g, prog): (&mut G, &dyn Program),
    rows: &Rows<'_>,
    obj: (u32, u8, u16),
    with: gx_prog::enter::With,
) -> Result<Event, ReplError> {
    let at = (with.routine, with.part);
    let layer = prog.part(at.0, at.1).ok_or(ReplError::Staging)?.layer;
    let free = super::copying::free_record(g, rows.rows()).ok_or(ReplError::Staging)?;
    let row = super::changed::made(obj, at, (layer, free));
    let until = if with.until_end_of_turn {
        gx_state::event::emit::CE_MADE_THIS_TURN
    } else {
        0
    };
    Ok(row.with_b(row.b | until))
}

/// Applies or defers an entering permanent's own tap/counter modifiers (CR 614.1c, 616.1e).
fn stage_own_mods<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rows: &mut Rows<'_>,
    (acc, with, defer, can_wait): OwnMods<'_>,
    (i, si, ev, e, tap): (usize, usize, &Event, &Entry, bool),
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let mut own_acc: grant::Counters = [(0, 0); grant::KINDS];
    collect_own_counters((g, d, pcx), rows.rows(), (si, ev, e), &mut own_acc)?;
    if !tap && own_acc[0].1 == 0 {
        return Ok(());
    }
    for (id, n) in own_acc.into_iter().take_while(|p| p.1 != 0) {
        grant::add_counter(with, id, n)?;
    }
    if can_wait && asks::own_waits((g, d, pcx), rows, defer, i)? {
        rows.result |= crate::replace::result::OWN_DEFERRED;
        return Ok(());
    }
    if tap && let Some(r) = rows.ev.get_mut(i) {
        *r = entered_tapped(r);
    }
    for (id, n) in own_acc.into_iter().take_while(|p| p.1 != 0) {
        grant::add_counter(acc, id, n)?;
    }
    Ok(())
}

/// Whether counter pair `i` of `e` is put, which may have a test of its own (CR 614.1c, 614.12).
#[inline]
fn pair_holds<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (rs, e, i, si, ev): (&[Event], &Entry, usize, usize, &Event),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let test = e.pair_if(i);
    if test.kind == gx_prog::spell::cond::NONE || gx_state::mutant::on("enter-pair1-if-ignored") {
        return Ok(true);
    }
    holds(g, d, pcx, core::slice::from_ref(test), (rs, si, ev))
}

/// Adds an entering permanent's own fixed, X, conditional, and counted counters
/// into `acc` (CR 107.3m, 122.6, 614.1c, 614.12).
fn collect_own_counters<G: EmitStore + Source + ?Sized>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    rs: &[Event],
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
    // CR 107.3g: the X of a copied card is 0, whatever was chosen for the copier's.
    let x = if x != 0 && super::copying::ends_x(rs, ev) {
        0
    } else {
        x
    };
    for k in 0..2 {
        if let Some((id, n)) = e.counter(k, x) {
            // Engine point (CR 614.12, wrong): the other counters of one condition come without it.
            let both = k == 0 && gx_state::mutant::on("enter-pair0-if-ignored");
            if !both && !pair_holds(g, d, pcx, (rs, e, k, si, ev))? {
                continue;
            }
            grant::add_counter(acc, id, u16::from(n))?;
        }
    }
    // A count of what is chosen as it enters comes with the answer (`super::retype::after_choice`).
    if let Some(c) = e.counted().filter(|c| !c.filter.reads_chosen()) {
        let n = super::counted_amount(g, d, pcx, c, (si, ev))?;
        grant::add_counter(acc, e.counters[0].0, n)?;
    }
    // CR 122.6, 608.2c: the second count, under its test if it has one.
    if let Some(c) = e.counted_too()
        && !gx_state::mutant::on("enter-second-count-dropped")
        && pair_holds(g, d, pcx, (rs, e, 1, si, ev))?
    {
        let n = super::counted_amount(g, d, pcx, c, (si, ev))?;
        grant::add_counter(acc, e.counters[1].0, n)?;
    }
    Ok(())
}

/// The move `ev` onto the battlefield, tapped (CR 614.1d).
pub(crate) fn entered_tapped(ev: &Event) -> Event {
    if ev.cause == Cause::Create as u8 {
        ev.with_flags(ev.flags() | enter_face::CREATE_TAPPED)
    } else {
        ev.with_b(ev.b | enter_face::TAPPED)
    }
}

/// Whether entry `e` asks something before its counters are replaced (CR 614.12, 702.136a).
pub(super) const fn asks_any(e: &Entry) -> bool {
    picks_objects(e)
        || e.riot
        || e.unleash
        || e.price.asked()
        || e.either.kinds[0] != 0
        || e.copy.kind != gx_prog::spell::cond::NONE
}

/// Whether entry `e` asks for objects ([`pick_marks`]): a token's is not in the order (#7134).
const fn picks_objects(e: &Entry) -> bool {
    e.devour != 0 || e.amplify != 0 || e.tribute != 0
}

/// The slot and the entry of what `ev` puts onto the battlefield: what enters as a copy does what the
/// copied card says (CR 616.1c, 707.5), once that is chosen.
pub(super) fn says<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rs: &[Event],
    ev: &Event,
) -> Option<(usize, Entry)> {
    let (si, e) = entering_move(g, prog, rs, ev, true, false)?;
    let e = e?;
    if asks_first(Some(e), ev) {
        return Some((
            si,
            super::copying::waiting((prog, g.regions().patches), rs, ev)?,
        ));
    }
    Some((si, e))
}

/// Whether the choices of entry `e`, a token staged at `cursor`, find no room.
fn no_room(prog: (&dyn Program, &[Patch]), rows: &Rows<'_>, cursor: usize, e: &Entry) -> bool {
    // The question and a row for each counter it may bring.
    let need = if e.either.kinds[0] != 0 {
        4
    } else {
        1 + usize::from(e.price.part.n.max(1)).min(usize::from(super::picks::MAX_PICKS))
    };
    picks_objects(e)
        || asks_any(e) && super::late::spare(prog, rows, cursor).is_none_or(|n| n < need)
}

/// Probes (`apply == false`) or applies (`apply == true`) `cursor`'s deferred own entering
/// modifier in phase 1 (CR 614.1c, 616.1e, 616.1f). Its choices are staged as marks that phase 1
/// has answered before anything else applies ([`chosen::own_asked`]); one whose mark is in the batch
/// already is asked outside the order. A token staged with its batch has no option.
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
    let create = ev.cause == Cause::Create as u8;
    let whole = create && (rows.entered == Rows::ALL || super::late::with_batch(rows, &ev));
    let Some((si, e)) = (!whole).then(|| says(g, pcx.prog, rs, &ev)).flatten() else {
        return Ok(false);
    };
    let down = (!create)
        .then(|| super::face_down_profile(rs, &ev))
        .flatten();
    let mf = super::meld::face(rs, &ev);
    if (down.is_some() && !super::face_down_entry_kept())
        || super::remove_all::check(g, d, pcx, (si, mf, Exceptions::of(rs, &ev)), (&ev, rs))?
    {
        return Ok(false);
    }
    let me = super::made_ref_of(g, &ev, si);
    let tap = tapped(g, d, pcx, (rs, &e, si, &ev))?;
    let mut asks = Choices::of(&e, chapter::ahead(g, pcx.prog, rows.rows(), &ev))
        .early(super::retype::counts_chosen(&e).is_some());
    if asks.counters_if() && !holds(g, d, pcx, core::slice::from_ref(&e.pair1_if), (rs, si, &ev))? {
        asks = asks.no_counters();
    }
    // A token there is no room to ask has no option either.
    if create && no_room((pcx.prog, g.regions().patches), rows, cursor, &e) {
        return Ok(false);
    }
    let asks = asks.unasked(rows.rows(), me);
    let mut acc: grant::Counters = [(0, 0); grant::KINDS];
    collect_own_counters((g, d, pcx), rows.rows(), (si, &ev, &e), &mut acc)?;
    let has = tap || acc[0].1 != 0 || !asks.none();
    if apply && has {
        // Right after the move and what belongs to it.
        let own = |r: &&Event| {
            super::meld::is_child_after_move(r) && r.a == me || r.kind == K::CeAdd as u8
        };
        let at = cursor + 1;
        let at = at + rows.rows().iter().skip(at).take_while(own).count();
        asks.stage(rows, (at, ev.batch, me), &mut acc)?;
        rows.result |= crate::replace::result::OWN_APPLIED | crate::replace::result::MODIFIED;
        if tap && let Some(r) = rows.ev.get_mut(cursor) {
            *r = entered_tapped(r);
        }
        if acc[0].1 != 0 {
            let seat = entry_seat(g, pcx.prog, si, &ev);
            merge_own_counters(g, seat, rows, (cursor, si, &ev), acc)?;
        }
    }
    Ok(has)
}

/// Stages `n` more counters of kind `id` for the object the move `ev` at row `at` puts onto the
/// battlefield (CR 614.1c, 122.6), put by the player it enters under.
pub(crate) fn more_counters<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (at, ev): (usize, &Event),
    (id, n): (u8, u16),
) -> Result<(), ReplError> {
    let si = usize::from(gx_state::store::ObjRef::from_u32(ev.a).slot);
    let mut acc = grant::Counters::default();
    grant::add_counter(&mut acc, id, n)?;
    let ctl = if ev.cause == Cause::Create as u8 {
        create_ctl(ev)
    } else {
        entering_ctl(g, (si, ev)).0
    };
    merge_own_counters(g, ctl, rows, (at, si, ev), acc)
}

fn merge_own_counters<G: EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    rows: &mut Rows<'_>,
    (cursor, si, ev): (usize, usize, &Event),
    acc: grant::Counters,
) -> Result<(), ReplError> {
    let me = super::made_ref_of(g, ev, si);
    let mut at = cursor + 1;
    let is_child = |r: &Event| {
        r.kind == K::Reveal as u8
            || r.kind == K::CeAdd as u8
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
/// the face it enters down as, its own entry, and the counters that gives it.
type Where = (
    usize,
    u32,
    usize,
    Option<u8>,
    Option<Entry>,
    grant::Counters,
);

/// Whether the move `ev` has the "may enter as a copy" of `entry` to ask (CR 614.1c, 707.2): its
/// grants are read once the copy is answered, for the card it enters as (CR 616.1c;
/// `copying::restage`).
///
/// "It enters under the control of an opponent of your choice" is asked in the same way (CR 616.1b).
pub(super) fn asks_first(entry: Option<Entry>, ev: &Event) -> bool {
    entry.is_some_and(|e| asks_under(&e, ev)) || asks_copy(entry, ev)
}

/// Whether the move `ev` has "it enters under the control of an opponent of your choice" of `e` to ask
/// (CR 614.1c, 616.1b): once, so not when the move names the player.
fn asks_under(e: &Entry, ev: &Event) -> bool {
    e.flags & flags::UNDER != 0 && zone::under(ev.c()).is_none()
}

/// Whether the move `ev` has the "may enter as a copy" of `entry` to ask (CR 614.1c, 707.2).
fn asks_copy(entry: Option<Entry>, ev: &Event) -> bool {
    // Engine point (CR 707.5, wrong): a created token is not asked.
    let skipped =
        || ev.cause == Cause::Create as u8 && gx_state::mutant::on("entry-copy-skips-tokens");
    entry.is_some_and(|e| e.copies().is_some()) && !skipped()
}

/// What battlefield permanents grant the object slot `si` entering by `ev`, and what effects gave
/// its spell ([`super::spell_fact::given`]; CR 614.1c, 614.12): their counters into `acc`, and the mark rows of the
/// choices they pose at `at` (riot, unleash, read ahead; CR 702.136a, 702.98a, 702.155a). Returns the next row and whether a
/// choice was posed.
pub(super) fn granted<G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'_>),
    (rows, gs, acc): (
        &mut Rows<'_>,
        &mut grant::Granters<'_>,
        &mut grant::Counters,
    ),
    (si, me, mut at, down, own, with): Where,
    ev: &Event,
) -> Result<(usize, bool), ReplError>
where
    G::Derived: Buffer,
{
    if asks_first(own, ev) {
        return Ok((at, false));
    }
    let own_unleash = own.is_some_and(|e| e.unleash);
    let Some(mut ent) = grant::entering_info(g, pcx.prog, rows.rows(), si, ev, down) else {
        return Ok((at, false));
    };
    ent.enters_with(with);
    super::retype::project(g, d, pcx, &mut ent, si, (ev, rows.rows()))?;
    if gs.make_something() {
        at = grant::become_so((g, d, pcx), rows, gs, (&mut ent, si, at), ev)?;
    }
    // Read ahead is redundant (CR 702.155c): an object that asks it already is
    // not asked again. Each instance of riot or unleash works separately
    // (CR 702.136b, 702.98a).
    let ahead = chapter::ahead(g, pcx.prog, rows.rows(), ev);
    let mut asked;
    (*acc, asked) = grant::counters(&mut *g, &*d, gs, pcx.prog, (&ent, ev.a, ahead), *acc)?;
    super::spell_fact::add_given(g, (&ent, ev), acc)?;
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
