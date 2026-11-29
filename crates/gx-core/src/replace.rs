//! `gx-core::replace`: the repl_index probe and replacement routines (CR 614 to 616).
//!
//! Design: [07-replacement.md](../../../docs/hld/07-replacement.md) ("Algorithms":
//! probe, Replace frame step, decider); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Phase 1 of 03's batch contract (D4). [`Rows`] is the staged batch with one
//! applied set per row (CR 614.5, 616.1f); [`phase1`] replaces every member
//! in batch order, each to completion, and stops at the first choice. Entry
//! routines are the built-in rewrites of `gx_view::repl_index::routine` until
//! gx-prog carries replacement routines. Self-replacement effects (CR 614.15)
//! never enter the index: the proposing effect passes them as [`OwnRepl`] and
//! they run before any probe (CR 616.1a by construction). Nothing here writes
//! the store or allocates.

use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, ZoneClass, pack_dest, unpack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, DeriveError, PullCx, Source, View};
use gx_view::repl_index::{self, Bits, EMPTY, NIL, ReplIndex, class, filter, flags, qual, routine};

mod entering;
mod numbering;
mod protection;
pub use numbering::numbering_ok;

/// Staged rows a batch may hold in phase 1: the largest `Replace` frame
/// beside the `Sba` frame at eight seats (07 "Failure modes": 184).
pub const MAX_ROWS: usize = 184;

/// A decider's answer that declines optional entry `i` instead of applying
/// it (`DECLINE | i`, CR 614.1 "you may ... instead"): the entry joins the
/// row's applied set without running its routine.
pub const DECLINE: u16 = 0x8000;

/// Result bits of a batch (the `Replace` frame's `result` byte, 07-replace-frame).
pub mod result {
    /// A member was modified.
    pub const MODIFIED: u8 = 1;
    /// A member was replaced by "instead" events.
    pub const INSTEAD: u8 = 2;
    /// A member was dropped (a skip or a "can't").
    pub const SKIPPED: u8 = 4;
    /// A member was prevented (CR 615).
    pub const PREVENTED: u8 = 8;
}

/// A self-replacement of the proposing effect (CR 614.15): `routine` runs on
/// every member of kind `kind` before the index is probed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OwnRepl {
    /// The member kind it rewrites.
    pub kind: K,
    /// A `repl_index::routine` id.
    pub routine: u16,
}

/// Why phase 1 stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReplError {
    /// The staged batch is full: a capacity stall.
    Staging,
    /// The index could not be pulled.
    Derive(DeriveError),
    /// A chosen entry is not a candidate.
    NotCandidate(u16),
}

impl From<DeriveError> for ReplError {
    fn from(e: DeriveError) -> Self {
        Self::Derive(e)
    }
}

/// The staged batch: rows and their applied sets.
pub struct Rows {
    /// The rows; `0..n` are staged.
    pub ev: [Event; MAX_ROWS],
    /// Each row's applied set (CR 614.5).
    pub applied: [Bits; MAX_ROWS],
    /// Rows staged.
    pub n: usize,
    /// The batch's [`result`] bits.
    pub result: u8,
}

impl Rows {
    /// An empty batch.
    pub const EMPTY: Self = Self {
        ev: [Event::ZERO; MAX_ROWS],
        applied: [EMPTY; MAX_ROWS],
        n: 0,
        result: 0,
    };

    /// Stages `ev` with an empty applied set.
    pub fn push(&mut self, ev: Event) -> Result<(), ReplError> {
        let i = self.n;
        *self.ev.get_mut(i).ok_or(ReplError::Staging)? = ev;
        *self.applied.get_mut(i).ok_or(ReplError::Staging)? = EMPTY;
        self.n += 1;
        Ok(())
    }

    /// The staged rows.
    pub fn rows(&self) -> &[Event] {
        self.ev.get(..self.n).unwrap_or(&[])
    }

    pub(crate) fn remove(&mut self, at: usize) {
        if at >= self.n {
            return;
        }
        if let Some(t) = self.ev.get_mut(at..self.n) {
            t.rotate_left(1);
        }
        if let Some(t) = self.applied.get_mut(at..self.n) {
            t.rotate_left(1);
        }
        self.n -= 1;
    }

    /// Inserts `ev` after row `at`, inheriting its applied set (CR 614.5).
    fn insert_child(&mut self, at: usize, ev: Event) -> Result<(), ReplError> {
        let applied = self.applied_of(at);
        self.push(ev)?;
        let end = self.n;
        if let Some(t) = self.ev.get_mut(at + 1..end) {
            t.rotate_right(1);
        }
        if let Some(t) = self.applied.get_mut(at + 1..end) {
            t.rotate_right(1);
        }
        if let Some(a) = self.applied.get_mut(at + 1) {
            *a = applied;
        }
        Ok(())
    }

    /// Row `at`'s applied set.
    pub fn applied_of(&self, at: usize) -> Bits {
        self.applied.get(at).copied().unwrap_or(EMPTY)
    }

    /// Sets row `at`'s applied set (a `Replace` frame's rows read back).
    pub fn set_applied(&mut self, at: usize, set: Bits) -> Result<(), ReplError> {
        if at >= self.n {
            return Err(ReplError::Staging);
        }
        *self.applied.get_mut(at).ok_or(ReplError::Staging)? = set;
        Ok(())
    }
}

/// What an event affects (07 "Decider"): a player, an object, or nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Affected {
    /// A player.
    Seat(u8),
    /// An object, by ObjRef.
    Obj(u32),
    /// An object a `ZoneMove` with cause `Create` brings into the game: it
    /// has no ObjRef yet; its owner, from the row's `b` (03 catalogue).
    Created(u8),
    /// Nothing a filter can name.
    Nothing,
}

/// The affected player or object of `ev`.
pub fn affected(ev: &Event) -> Affected {
    match ev.event_kind() {
        Some(K::Draw | K::GainLife | K::LoseLife | K::TurnBegin | K::StepBegin | K::Shuffle) => {
            if ev.seat() == SEAT_NONE {
                Affected::Nothing
            } else {
                Affected::Seat(ev.seat())
            }
        }
        Some(K::AddCounters | K::RemoveCounters) if ev.seat() != SEAT_NONE => {
            Affected::Seat(ev.seat())
        }
        Some(K::ZoneMove) if ev.cause == Cause::Create as u8 => {
            Affected::Created((ev.b >> 24) as u8)
        }
        Some(K::DamageDealt) => match u8::try_from(ev.b) {
            Ok(seat) if ev.b < crate::exec::SEAT_LIMIT => Affected::Seat(seat),
            _ => Affected::Obj(ev.b),
        },
        Some(
            K::ZoneMove
            | K::MarkDamage
            | K::TurnFaceUp
            | K::TurnFaceDown
            | K::SetFace
            | K::PhaseOut
            | K::PhaseIn
            | K::Attach
            | K::Unattach
            | K::ControlChange
            | K::Tap
            | K::Untap
            | K::AddCounters
            | K::RemoveCounters
            | K::ClearDamage,
        ) => Affected::Obj(ev.a),
        _ => Affected::Nothing,
    }
}

fn slot_of<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<usize> {
    store::resolve(g.regions().slots, ObjRef::from_u32(v)).map(|s| s as usize)
}

/// The controller of a live object: on the battlefield its layer-2
/// controller from `chars` (D12, CR 613.1b), on the stack its controller
/// (CR 108.4, 109.4), else its owner (CR 108.4a, 616.1). A spell entering
/// the battlefield as it resolves keeps its controller, the entering
/// controller (07 "Decider"). `ch` is a current `chars` view.
fn controller_of<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, v: u32) -> Option<u8> {
    if v < crate::exec::SEAT_LIMIT {
        return u8::try_from(v).ok();
    }
    let si = slot_of(g, v)?;
    let r = g.regions();
    let (bf, stack) = (zone::battlefield(r.n), zone::stack(r.n));
    let s = r.slots.get(si)?;
    Some(if s.zone == bf {
        chars::get(ch, si).map_or(s.controller(), |e| e.controller())
    } else if s.zone == stack {
        s.controller()
    } else {
        s.owner()
    })
}

/// The owner of live object `v`, if it is one (CR 108.3).
fn owner_of<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<u8> {
    let r = g.regions();
    let si = store::resolve(r.slots, ObjRef::from_u32(v))?;
    r.slots.get(usize::from(si)).map(|s| s.owner())
}

/// The seat that orders the replacements of `ev` (CR 616.1; 07 "Decider"):
/// the affected player, an object's controller (its owner off the
/// battlefield), or the active player for an event that affects nothing.
/// `ch` is a current `chars` view (the layer-2 controller, D12).
pub fn decider<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, ev: &Event) -> u8 {
    match affected(ev) {
        Affected::Seat(s) | Affected::Created(s) => s,
        Affected::Obj(v) => match controller_of(g, ch, v) {
            Some(c) => c,
            None => g.regions().turn_plan.active,
        },
        Affected::Nothing => g.regions().turn_plan.active,
    }
}

/// The seat a filter's "you" names for entry `e`: its source's controller,
/// or for a rules-sourced entry on a seat, that seat.
fn you_of<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, e: &ReplEntry) -> Option<u8> {
    if e.source < crate::exec::SEAT_LIMIT {
        return u8::try_from(e.source).ok();
    }
    controller_of(g, ch, e.source)
}

/// Whether a thing whose seat is `seat` (its own seat, or its controller)
/// and which is `itself` the entry's source passes filter `f` (stub
/// relations until `gx-prog::filter` reads `chars`).
fn relation_ok(f: u16, itself: bool, seat: Option<u8>, you: Option<u8>) -> bool {
    match f {
        filter::ANY => true,
        filter::SELF => itself,
        filter::YOU => seat.is_some() && seat == you,
        filter::OPPONENT => seat.is_some() && you.is_some() && seat != you,
        _ => false,
    }
}

/// Whether `ev` passes entry `e`'s affected filter. `SELF` names the
/// source object, or for a shield row its recipient, an object or a seat
/// (CR 615.7).
fn affected_ok<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, e: &ReplEntry, ev: &Event) -> bool {
    let you = you_of(g, ch, e);
    let (itself, seat) = match affected(ev) {
        Affected::Seat(s) => (e.source == u32::from(s), Some(s)),
        Affected::Obj(v) => (v == e.source, controller_of(g, ch, v)),
        Affected::Created(s) => (false, Some(s)),
        Affected::Nothing => (false, None),
    };
    relation_ok(e.affected_filter, itself, seat, you)
}

/// The source of `ev`: the object or seat dealing the damage or causing the
/// life change (03 catalogue), if the kind names one.
pub fn source(ev: &Event) -> Option<u32> {
    match ev.event_kind()? {
        K::MarkDamage => Some(ev.b),
        K::DamageDealt | K::GainLife | K::LoseLife => Some(ev.a),
        _ => None,
    }
}

/// Whether `ev`'s source passes entry `e`'s source filter (CR 614.2, 615.2;
/// 07 "Algorithms"). A kind with no source passes only `ANY`.
fn source_ok<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, e: &ReplEntry, ev: &Event) -> bool {
    if e.source_filter == filter::ANY {
        return true;
    }
    let Some(src) = source(ev) else {
        return false;
    };
    let you = you_of(g, ch, e);
    let seat = controller_of(g, ch, src);
    relation_ok(e.source_filter, src == e.source, seat, you)
}

/// Whether `ev` passes entry `e`'s qualifier row: cause, from-zone and
/// to-zone masks for a `ZoneMove`, the cause alone otherwise (07
/// "Algorithms": `qual_test`).
fn qual_ok<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, ev: &Event) -> bool {
    if e.qualifier == qual::ANY {
        return true;
    }
    if ev.event_kind() != Some(K::ZoneMove) {
        let cause = 1u32.checked_shl(ev.cause.into()).unwrap_or(0);
        return qual::row(e.qualifier).is_some_and(|r| r.causes & cause != 0);
    }
    let from = slot_of(g, ev.a).map_or(zone::NONE, |si| {
        g.regions().slots.get(si).map_or(zone::NONE, |s| s.zone)
    });
    let n = g.regions().n;
    let (fk, tk) = (zone::kind(from, n), zone::kind(unpack_dest(ev.c()).0, n));
    qual::test(e.qualifier, ev.cause, fk, tk)
}

/// The zone-move class of a `ZoneMove` row (03 "Bucket keys").
/// The zone-move class of `ev` (03 "Bucket keys"), from the moving slot's zone now.
pub(crate) fn zone_class_of<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> ZoneClass {
    let from = slot_of(g, ev.a).map_or(zone::NONE, |si| {
        g.regions().slots.get(si).map_or(zone::NONE, |s| s.zone)
    });
    let to = unpack_dest(ev.c()).0;
    let n = g.regions().n;
    zone::zone_class(ev.cause, from, to, n)
}

/// A shield's "prevent all" amount (07-shield.toml).
pub const SHIELD_ALL: u16 = 0xFFFF;

/// The amount `ShieldUse` rows already staged in `rows` take from shield
/// row `k` (CR 615.7: one shield spread over a batch).
fn staged_use(rows: &[Event], k: u16) -> u32 {
    rows.iter()
        .filter(|r| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(k))
        .map(|r| r.b)
        .sum()
}

/// The shield row's remaining amount for entry `e`, less what the batch's
/// staged uses already took, if it has a shield. `SHIELD_ALL` stays all.
fn shield_left<G: Source + ?Sized>(g: &G, e: &ReplEntry, rows: &[Event]) -> Option<u16> {
    if e.shield == NIL {
        return None;
    }
    let r = g
        .facts()
        .shields
        .get(e.shield as usize)
        .map_or(0, |s| s.remaining);
    if r == SHIELD_ALL {
        return Some(r);
    }
    let used = u16::try_from(staged_use(rows, e.shield)).unwrap_or(u16::MAX);
    Some(r.saturating_sub(used))
}

/// The probe (07 "Algorithms"): the candidates of `ev` not in `applied`.
/// One AND and one branch when the kind bit is clear. `staged` is the
/// batch so far, whose `ShieldUse` rows lower a shield's amount left;
/// `ch` is the current `chars` view the filters read (D12).
pub fn probe<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    ev: &Event,
    applied: &Bits,
    staged: &[Event],
) -> Bits {
    let Some(kind) = ev.event_kind() else {
        return EMPTY;
    };
    if idx.kinds() & kind.mask() == 0 {
        return EMPTY;
    }
    let q = if matches!(kind, K::ZoneMove) {
        let q = zone_class_of(g, ev);
        if idx.zq() & (1 << q as u16) == 0 {
            return EMPTY;
        }
        q
    } else {
        ZoneClass::Enter
    };
    let mut c = idx.bucket(gx_state::event::bucket::id(kind, q));
    for (w, a) in c.iter_mut().zip(applied.iter()) {
        *w &= !*a;
    }
    let mut out = EMPTY;
    let mut m = c;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = idx.entry(i);
        let shield_ok = shield_left(g, &e, staged) != Some(0);
        if shield_ok && qual_ok(g, &e, ev) && affected_ok(g, ch, &e, ev) && source_ok(g, ch, &e, ev)
        {
            repl_index::insert(&mut out, i);
        }
    }
    out
}

/// The candidates of the earliest CR 616.1 class present, and whether that
/// class is "can't" (CR 614.17c).
pub fn narrow(idx: &ReplIndex<'_>, cand: &Bits) -> (Bits, bool) {
    let mut best = u8::MAX;
    let mut m = *cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        best = best.min(idx.entry(i).class());
    }
    let mut out = EMPTY;
    let mut m = *cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if idx.entry(i).class() == best {
            repl_index::insert(&mut out, i);
        }
    }
    (out, best == class::CANT)
}

/// The amount field of a row: damage, life, counters.
fn amount(ev: &Event) -> u32 {
    match ev.event_kind() {
        Some(K::MarkDamage | K::DamageDealt) => ev.c(),
        Some(K::GainLife | K::LoseLife) => ev.b,
        Some(K::AddCounters | K::RemoveCounters) => ev.c() >> 8,
        _ => 0,
    }
}

fn with_amount(ev: &Event, n: u32) -> Event {
    match ev.event_kind() {
        Some(K::MarkDamage | K::DamageDealt) => ev.with_c(n.min(0xFF_FFFF)),
        Some(K::GainLife | K::LoseLife) => ev.with_b(n),
        Some(K::AddCounters | K::RemoveCounters) => {
            ev.with_c((ev.c() & 0xFF) | (n.min(0xFFFF) << 8))
        }
        _ => *ev,
    }
}

/// The zone number of exec zone code `code` for the moved object's owner.
fn redirect_zone<G: EmitStore + ?Sized>(g: &mut G, ev: &Event, code: u16) -> Option<u8> {
    let si = slot_of(g, ev.a)?;
    let r = g.regions();
    let owner = r.slots.get(si)?.owner() as usize;
    let n = r.n;
    use crate::exec::zone_code as z;
    Some(match u8::try_from(code).ok()? {
        z::LIBRARY => zone::library(owner),
        z::HAND => zone::hand(owner),
        z::BATTLEFIELD => zone::battlefield(n),
        z::GRAVEYARD => zone::graveyard(owner),
        z::EXILE => zone::exile(n),
        z::COMMAND => zone::command(n),
        _ => return None,
    })
}

/// Runs routine `id` on row `at`; returns the result bit. A row that ends
/// dropped is removed.
pub fn rewrite<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows,
    at: usize,
    id: u16,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let arg = routine::arg(id);
    let set = |rows: &mut Rows, e: Event| {
        if let Some(r) = rows.ev.get_mut(at) {
            *r = e;
        }
    };
    Ok(match routine::form(id) {
        routine::DROP => {
            rows.remove(at);
            result::SKIPPED
        }
        routine::PREVENT => {
            let left = if arg == routine::ALL {
                0
            } else {
                amount(&ev).saturating_sub(arg as u32)
            };
            if left == 0 {
                rows.remove(at);
            } else {
                set(rows, with_amount(&ev, left));
            }
            result::PREVENTED
        }
        routine::MULTIPLY => {
            set(
                rows,
                with_amount(&ev, amount(&ev).saturating_mul(arg as u32)),
            );
            result::MODIFIED
        }
        routine::ADD => {
            set(
                rows,
                with_amount(&ev, amount(&ev).saturating_add(arg as u32)),
            );
            result::MODIFIED
        }
        routine::REDIRECT => {
            if let Some(to) = redirect_zone(g, &ev, arg) {
                set(rows, ev.with_c(pack_dest(to, Pos::Top)));
            }
            result::MODIFIED
        }
        routine::REPEAT => {
            for _ in 1..arg.max(1) {
                rows.insert_child(at, ev)?;
            }
            result::INSTEAD
        }
        routine::GAIN_INSTEAD => {
            let seat = match affected(&ev) {
                Affected::Seat(s) => s,
                _ => decider(g, ch, &ev),
            };
            set(rows, Event::gain_life(ev.batch, seat, arg as u32, 0));
            result::INSTEAD
        }
        _ => 0,
    })
}

/// A shield's use on row `at` (CR 615.7, 07 "Shields"): prevents
/// `min(amount, left)` and stages a `ShieldUse` with the amount used, in
/// place of a fully prevented row or right after a reduced one.
fn use_shield<G: Source + ?Sized>(
    g: &G,
    rows: &mut Rows,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let left = shield_left(g, e, rows.rows()).unwrap_or(0);
    let n = amount(&ev);
    let used = if left == SHIELD_ALL {
        n
    } else {
        n.min(u32::from(left))
    };
    let shield_use = Event::new(K::ShieldUse, ev.batch)
        .with_c(u32::from(e.shield))
        .with_b(used);
    if used >= n {
        if let Some(r) = rows.ev.get_mut(at) {
            *r = shield_use;
        }
    } else {
        if let Some(r) = rows.ev.get_mut(at) {
            *r = with_amount(&ev, n - used);
        }
        rows.insert_child(at, shield_use)?;
    }
    Ok(result::PREVENTED)
}

/// Applies entry `i` of `idx` to row `at`: records it in the applied set,
/// then runs its routine (and its shield's use, CR 615.7). The applied set
/// bounds applications (CR 614.5); no routine proposes events through `act`
/// yet, so there is no nesting to count (07 "Invariants").
pub fn apply_entry<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &mut Rows,
    at: usize,
    i: usize,
) -> Result<(), ReplError> {
    let e = idx.entry(i);
    if let Some(a) = rows.applied.get_mut(at) {
        repl_index::insert(a, i);
    }
    let bit = if routine::form(e.routine) == routine::SHIELD {
        use_shield(g, rows, at, &e)?
    } else {
        rewrite(g, ch, rows, at, e.routine)?
    };
    let prevent = e.flags() & flags::PREVENTION != 0;
    rows.result |= if prevent { result::PREVENTED } else { bit };
    Ok(())
}

/// Where phase 1 stopped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase1 {
    /// Every member is final.
    Done,
    /// Row `cursor` needs the decider's choice among `cand` (CR 616.1).
    Choose {
        /// The row.
        cursor: usize,
        /// The earliest-class candidates.
        cand: Bits,
        /// Who chooses.
        decider: u8,
    },
}

/// Runs the self-replacements `own` on every member of their kind (CR 614.15,
/// 616.1a), before any probe; `ch` is a current `chars` view.
pub fn own_first<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows,
    own: &[OwnRepl],
) -> Result<(), ReplError> {
    let mut at = 0;
    let n0 = rows.n;
    let mut seen = 0;
    while at < rows.n && seen < n0 {
        seen += 1;
        let before = rows.n;
        // Every self-replacement of the member applies, in the proposing
        // effect's order, before any other (CR 616.1a); one that drops the
        // row or changes its kind ends the rest.
        for o in own {
            if rows.n < before || rows.ev.get(at).and_then(Event::event_kind) != Some(o.kind) {
                continue;
            }
            rows.result |= rewrite(g, ch, rows, at, o.routine)?;
        }
        // Children of an "instead" are part of the effect itself: skip them.
        at += 1 + rows.n.saturating_sub(before);
        if rows.n < before {
            at -= 1;
        }
    }
    Ok(())
}

/// The decider's answer `c` for row `at` among candidates `cand`: apply
/// the entry, or decline an optional one (it joins the applied set).
fn answer_row<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &mut Rows,
    at: usize,
    cand: &Bits,
    c: u16,
) -> Result<(), ReplError> {
    let (sub, _) = narrow(idx, cand);
    let i = usize::from(c & !DECLINE);
    if !repl_index::has(&sub, i) {
        return Err(ReplError::NotCandidate(c));
    }
    if c & DECLINE == 0 {
        return apply_entry(g, idx, ch, rows, at, i);
    }
    if idx.entry(i).flags() & flags::OPTIONAL == 0 {
        return Err(ReplError::NotCandidate(c));
    }
    if let Some(a) = rows.applied.get_mut(at) {
        repl_index::insert(a, i);
    }
    Ok(())
}

/// Phase 1 from row `cursor` (07 "Flow"): each member replaced to
/// completion; `chosen` is an entry the decider picked for row `cursor`, or
/// [`DECLINE`] with an optional entry it declined. A lone candidate applies
/// with no choice only when it is mandatory (07 "Replace frame step").
pub fn phase1<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows,
    mut cursor: usize,
    mut chosen: Option<u16>,
) -> Result<Phase1, ReplError>
where
    G::Derived: Buffer,
{
    while cursor < rows.n {
        // The pull refreshes `chars` first; both are then read shared.
        repl_index::refresh_only(g, d, &pcx.prog, &mut pcx.work)?;
        let dv: &G::Derived = d;
        let idx = repl_index::read(dv)?;
        let ch = dv.view();
        let ev = *rows.ev.get(cursor).ok_or(ReplError::Staging)?;
        // CR 702.16e: protection prevents the damage before any entry.
        if protection::prevents(g, &ch, &ev) {
            rows.remove(cursor);
            rows.result |= result::PREVENTED;
            chosen = None;
            continue;
        }
        let cand = probe(g, &idx, &ch, &ev, &rows.applied_of(cursor), rows.rows());
        if let Some(c) = chosen.take() {
            answer_row(g, &idx, &ch, rows, cursor, &cand, c)?;
            continue;
        }
        if repl_index::is_empty(&cand) {
            cursor = advance(g, d, pcx, rows, cursor)?;
            continue;
        }
        let (sub, cant) = narrow(&idx, &cand);
        let first = repl_index::first(&sub).unwrap_or(0);
        let mandatory = idx.entry(first).flags() & flags::OPTIONAL == 0;
        if cant || (repl_index::count(&sub) == 1 && mandatory) {
            apply_entry(g, &idx, &ch, rows, cursor, first)?;
            continue;
        }
        // A lone entry its affected object's owner decides (903.9b) asks
        // that owner; otherwise the 616.1 decider chooses.
        let owner = (repl_index::count(&sub) == 1
            && repl_index::commander::owner_decides(&idx.entry(first)))
        .then(|| owner_of(g, ev.a))
        .flatten();
        let decider = owner.unwrap_or_else(|| decider(g, &ch, &ev));
        return Ok(Phase1::Choose {
            cursor,
            cand: sub,
            decider,
        });
    }
    Ok(Phase1::Done)
}

/// The cursor past final row `cursor`. A final `DamageDealt` row first
/// stages its results right after it, with empty applied sets, so they are
/// probed next; one that deals nothing is dropped (07 "Damage", CR 120.3,
/// 120.8). The cursor passes a row once, so no result is staged twice.
fn advance<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows,
    cursor: usize,
) -> Result<usize, ReplError>
where
    G::Derived: Buffer,
{
    let ev = *rows.ev.get(cursor).ok_or(ReplError::Staging)?;
    if ev.event_kind() == Some(K::Attach) && !entering::attach_holds(g, rows, cursor, &ev) {
        rows.remove(cursor);
        return Ok(cursor);
    }
    if ev.event_kind() != Some(K::DamageDealt) {
        return Ok(cursor + 1);
    }
    let mut out = [Event::ZERO; crate::act::MAX_RESULTS];
    let n = crate::act::damage_results(g, d, pcx, &ev, &mut out)?;
    if n == 0 {
        rows.remove(cursor);
        return Ok(cursor);
    }
    for (j, r) in out.iter().take(n).enumerate() {
        rows.insert_child(cursor + j, *r)?;
        rows.set_applied(cursor + j + 1, EMPTY)?;
    }
    Ok(cursor + 1)
}
