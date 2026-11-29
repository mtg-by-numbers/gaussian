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
use gx_state::zone::{self, Pos, ZoneClass, pack_dest, unpack_dest};
use gx_view::derive::{Buffer, DeriveError, PullCx, Source};
use gx_view::repl_index::{self, Bits, EMPTY, NIL, ReplIndex, class, filter, flags, routine};

/// Staged rows a batch may hold in phase 1: the largest `Replace` frame
/// beside the `Sba` frame at eight seats (07 "Failure modes": 184).
pub const MAX_ROWS: usize = 184;

/// Applications to one member before the batch is refused (07 "Invariants":
/// `Replace` depth never exceeds 8).
pub const MAX_DEPTH: u8 = 8;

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
    /// A member was replaced more than [`MAX_DEPTH`] times.
    Depth,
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
    /// Each row's application count.
    pub depth: [u8; MAX_ROWS],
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
        depth: [0; MAX_ROWS],
        n: 0,
        result: 0,
    };

    /// Stages `ev` with an empty applied set.
    pub fn push(&mut self, ev: Event) -> Result<(), ReplError> {
        let i = self.n;
        *self.ev.get_mut(i).ok_or(ReplError::Staging)? = ev;
        *self.applied.get_mut(i).ok_or(ReplError::Staging)? = EMPTY;
        *self.depth.get_mut(i).ok_or(ReplError::Staging)? = 0;
        self.n += 1;
        Ok(())
    }

    /// The staged rows.
    pub fn rows(&self) -> &[Event] {
        self.ev.get(..self.n).unwrap_or(&[])
    }

    fn remove(&mut self, at: usize) {
        if at >= self.n {
            return;
        }
        if let Some(t) = self.ev.get_mut(at..self.n) {
            t.rotate_left(1);
        }
        if let Some(t) = self.applied.get_mut(at..self.n) {
            t.rotate_left(1);
        }
        if let Some(t) = self.depth.get_mut(at..self.n) {
            t.rotate_left(1);
        }
        self.n -= 1;
    }

    /// Inserts `ev` after row `at`, inheriting its applied set (CR 614.5).
    fn insert_child(&mut self, at: usize, ev: Event) -> Result<(), ReplError> {
        let (applied, depth) = (
            self.applied_of(at),
            self.depth.get(at).copied().unwrap_or(0),
        );
        self.push(ev)?;
        let end = self.n;
        if let Some(t) = self.ev.get_mut(at + 1..end) {
            t.rotate_right(1);
        }
        if let Some(t) = self.applied.get_mut(at + 1..end) {
            t.rotate_right(1);
        }
        if let Some(t) = self.depth.get_mut(at + 1..end) {
            t.rotate_right(1);
        }
        if let Some(a) = self.applied.get_mut(at + 1) {
            *a = applied;
        }
        if let Some(d) = self.depth.get_mut(at + 1) {
            *d = depth;
        }
        Ok(())
    }

    /// Row `at`'s applied set.
    pub fn applied_of(&self, at: usize) -> Bits {
        self.applied.get(at).copied().unwrap_or(EMPTY)
    }
}

/// What an event affects (07 "Decider"): a player, an object, or nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Affected {
    /// A player.
    Seat(u8),
    /// An object, by ObjRef.
    Obj(u32),
    /// Nothing a filter can name.
    Nothing,
}

/// The affected player or object of `ev`.
pub fn affected(ev: &Event) -> Affected {
    match ev.event_kind() {
        Some(K::Draw | K::GainLife | K::LoseLife | K::TurnBegin | K::StepBegin) => {
            if ev.seat() == SEAT_NONE {
                Affected::Nothing
            } else {
                Affected::Seat(ev.seat())
            }
        }
        Some(K::AddCounters | K::RemoveCounters) if ev.seat() != SEAT_NONE => {
            Affected::Seat(ev.seat())
        }
        Some(
            K::ZoneMove
            | K::MarkDamage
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

/// The controller of a live object: its controller on the battlefield, else
/// its owner (CR 108.4a, 616.1).
fn controller_of<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<u8> {
    let si = slot_of(g, v)?;
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    let s = r.slots.get(si)?;
    Some(if s.zone == bf {
        s.controller()
    } else {
        s.owner()
    })
}

/// The seat that orders the replacements of `ev` (CR 616.1; 07 "Decider"):
/// the affected player, an object's controller (its owner off the
/// battlefield), or the active player for an event that affects nothing.
pub fn decider<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> u8 {
    match affected(ev) {
        Affected::Seat(s) => s,
        Affected::Obj(v) => match controller_of(g, v) {
            Some(c) => c,
            None => g.regions().turn_plan.active,
        },
        Affected::Nothing => g.regions().turn_plan.active,
    }
}

/// The seat a filter's "you" names for entry `e`: its source's controller,
/// or for a rules-sourced entry on a seat, that seat.
fn you_of<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry) -> Option<u8> {
    if e.source < crate::exec::SEAT_LIMIT {
        return u8::try_from(e.source).ok();
    }
    controller_of(g, e.source)
}

/// Whether `ev` passes entry `e`'s affected filter (stub relations until
/// `gx-prog::filter` reads `chars`).
fn affected_ok<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, ev: &Event) -> bool {
    let who = affected(ev);
    let you = you_of(g, e);
    let seat = match who {
        Affected::Seat(s) => Some(s),
        Affected::Obj(v) => controller_of(g, v),
        Affected::Nothing => None,
    };
    match e.affected_filter {
        filter::ANY => true,
        filter::SELF => who == Affected::Obj(e.source),
        filter::YOU => seat.is_some() && seat == you,
        filter::OPPONENT => seat.is_some() && you.is_some() && seat != you,
        _ => false,
    }
}

/// The zone-move class of a `ZoneMove` row (03 "Bucket keys").
fn zone_class_of<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> ZoneClass {
    let from = slot_of(g, ev.a).map_or(zone::NONE, |si| {
        g.regions().slots.get(si).map_or(zone::NONE, |s| s.zone)
    });
    let to = unpack_dest(ev.c()).0;
    let n = g.regions().n;
    zone::zone_class(ev.cause, from, to, n)
}

/// The shield row's remaining amount for entry `e`, if it has a shield.
fn shield_left<G: Source + ?Sized>(g: &G, e: &ReplEntry) -> Option<u16> {
    if e.shield == NIL {
        return None;
    }
    Some(
        g.facts()
            .shields
            .get(e.shield as usize)
            .map_or(0, |s| s.remaining),
    )
}

/// The probe (07 "Algorithms"): the candidates of `ev` not in `applied`.
/// One AND and one branch when the kind bit is clear.
pub fn probe<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ev: &Event,
    applied: &Bits,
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
        let qual = e.qualifier == 0 || e.qualifier.wrapping_sub(1) == ev.cause;
        let shield_ok = shield_left(g, &e) != Some(0);
        if qual && shield_ok && affected_ok(g, &e, ev) {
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
        Some(K::MarkDamage) => ev.c(),
        Some(K::GainLife | K::LoseLife) => ev.b,
        Some(K::AddCounters | K::RemoveCounters) => ev.c() >> 8,
        _ => 0,
    }
}

fn with_amount(ev: &Event, n: u32) -> Event {
    match ev.event_kind() {
        Some(K::MarkDamage) => ev.with_c(n.min(0xFF_FFFF)),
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
                _ => decider(g, &ev),
            };
            set(rows, Event::gain_life(ev.batch, seat, arg as u32, 0));
            result::INSTEAD
        }
        _ => 0,
    })
}

/// Applies entry `i` of `idx` to row `at`: records it in the applied set,
/// then runs its routine (and its shield's use, CR 615.7).
pub fn apply_entry<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    rows: &mut Rows,
    at: usize,
    i: usize,
) -> Result<(), ReplError> {
    let e = idx.entry(i);
    if let Some(a) = rows.applied.get_mut(at) {
        repl_index::insert(a, i);
    }
    let d = rows.depth.get_mut(at).ok_or(ReplError::Staging)?;
    *d += 1;
    if *d > MAX_DEPTH {
        return Err(ReplError::Depth);
    }
    let bit = rewrite(g, rows, at, e.routine)?;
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
/// 616.1a), before any probe.
pub fn own_first<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows,
    own: &[OwnRepl],
) -> Result<(), ReplError> {
    let mut at = 0;
    let n0 = rows.n;
    let mut seen = 0;
    while at < rows.n && seen < n0 {
        seen += 1;
        let before = rows.n;
        let kind = rows.ev.get(at).and_then(Event::event_kind);
        for o in own {
            if kind == Some(o.kind) {
                rows.result |= rewrite(g, rows, at, o.routine)?;
                break;
            }
        }
        // Children of an "instead" are part of the effect itself: skip them.
        at += 1 + rows.n.saturating_sub(before);
        if rows.n < before {
            at -= 1;
        }
    }
    Ok(())
}

/// Phase 1 from row `cursor` (07 "Flow"): each member replaced to
/// completion; `chosen` is an entry the decider picked for row `cursor`.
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
        let idx = repl_index::pull(g, d, &pcx.prog, &mut pcx.work)?;
        let ev = *rows.ev.get(cursor).ok_or(ReplError::Staging)?;
        let cand = probe(g, &idx, &ev, &rows.applied_of(cursor));
        if let Some(i) = chosen.take() {
            let (sub, _) = narrow(&idx, &cand);
            if !repl_index::has(&sub, i as usize) {
                return Err(ReplError::NotCandidate(i));
            }
            apply_entry(g, &idx, rows, cursor, i as usize)?;
            continue;
        }
        if repl_index::is_empty(&cand) {
            cursor += 1;
            continue;
        }
        let (sub, cant) = narrow(&idx, &cand);
        let one = repl_index::count(&sub) == 1;
        let first = repl_index::first(&sub).unwrap_or(0);
        if cant || one {
            apply_entry(g, &idx, rows, cursor, first)?;
            continue;
        }
        let decider = decider(g, &ev);
        return Ok(Phase1::Choose {
            cursor,
            cand: sub,
            decider,
        });
    }
    Ok(Phase1::Done)
}
