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
use gx_view::derive::{Buffer, DeriveError, PullCx, ReplBuf, Source, View, WorkParts};
use gx_view::repl_index::{self, Bits, EMPTY, NIL, ReplIndex, class, filter, flags, routine};

mod apnap;
mod counters;
mod damage_amount;
mod entering;
pub(crate) mod lifelink;
mod numbering;
mod phase1;
mod protection;
mod qual;
mod regen;
mod rider;
mod shield;
mod source;
pub(crate) mod unearth;
mod values;
mod zone_redirect;
pub use apnap::apnap_order;
pub use numbering::numbering_ok;
pub use phase1::phase1;
use qual::qual_ok;
pub use shield::add_event;
pub(crate) use shield::{shield_answer_ok, shield_choice, shield_contested};
use shield::{shield_serves, use_shield};
use values::{amount, redirect_zone, with_amount};

/// Staged rows a batch may hold in phase 1 (07 "Failure modes"). A four-seat
/// combat staged 225 (#1994); the control stack bounds a batch at a choice.
pub const MAX_ROWS: usize = 384;

const _: () = assert!(MAX_ROWS == gx_state::scratch::REPL_ROWS);
const _: () = assert!(
    core::mem::size_of::<Bits>() == gx_state::scratch::REPL_SET_WORDS * core::mem::size_of::<u64>()
);

/// A decider's answer that declines optional entry `i` instead of applying
/// it (`DECLINE | i`, CR 614.1 "you may ... instead"): the entry joins the
/// row's applied set without running its routine.
pub const DECLINE: u16 = 0x8000;

/// A decider's answer for a row: the entry index (with optional [`DECLINE`]
/// bit) and, for a contested finite shield, the amount to prevent (`0` = as
/// much as the shield can, for every non-split candidate; CR 615.7).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Chosen {
    /// Entry index, or `DECLINE | entry`.
    pub entry: u16,
    /// Amount to prevent (`1..=m` for a contested finite shield; `0` otherwise).
    pub amount: u8,
}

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
    /// `routine::REPEAT` met a `Cause::Create` row: staged creations carry
    /// a pre-picked slot, so copying the row would collide at fold time.
    RepeatCreate,
}

impl From<DeriveError> for ReplError {
    fn from(e: DeriveError) -> Self {
        Self::Derive(e)
    }
}

/// The staged batch: rows and their applied sets, borrowed from `Scratch`.
pub struct Rows<'a> {
    /// The rows; `0..n` are staged.
    pub ev: &'a mut [Event],
    /// Each row's applied set (CR 614.5).
    pub applied: &'a mut [Bits],
    /// Rows staged.
    pub n: usize,
    /// The batch's [`result`] bits.
    pub result: u8,
}

impl<'a> Rows<'a> {
    /// An empty batch over `Scratch`'s `buf` (resets `n` and `result` only:
    /// every reader is bounded by `n` and [`push`] writes both `ev[i]` and
    /// `applied[i]`).
    pub fn over(buf: ReplBuf<'a>) -> Self {
        Self {
            ev: buf.ev,
            applied: buf.applied,
            n: 0,
            result: 0,
        }
    }

    /// Returns the borrowed `Scratch` buffer.
    pub fn into_buf(self) -> ReplBuf<'a> {
        ReplBuf {
            ev: self.ev,
            applied: self.applied,
        }
    }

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

/// Takes `Scratch`'s replacement buffer for one [`Rows`] scope. A nested use
/// (buffer already held) trips a debug assert and returns [`ReplError::Staging`]
/// (a counted capacity stall).
pub(crate) fn take_rows<'a>(work: &mut WorkParts<'a>) -> Result<Rows<'a>, ReplError> {
    if let Some(buf) = work.take_repl() {
        return Ok(Rows::over(buf));
    }
    debug_assert!(false, "nested Rows");
    Err(ReplError::Staging)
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
        Some(K::SeatLeaves) if ev.b.count_ones() == 1 => {
            Affected::Seat(ev.b.trailing_zeros() as u8)
        }
        Some(K::AddCounters | K::RemoveCounters) if ev.a == 0 => Affected::Seat(ev.seat()),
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
    decider_in(g, ch, ev, &[])
}

/// [`decider`] for a row of the batch `staged`: an object the batch's own move
/// makes (an entering permanent's counters) is decided by the controller it
/// will have (CR 614.1c, 616.1).
pub fn decider_in<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    ev: &Event,
    staged: &[Event],
) -> u8 {
    match affected(ev) {
        Affected::Seat(s) | Affected::Created(s) => s,
        Affected::Obj(v) => {
            match controller_of(g, ch, v).or_else(|| entering::made_seat(g, staged, v)) {
                Some(c) => c,
                None => g.regions().turn_plan.active,
            }
        }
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
        filter::YOU | filter::YOUR_OBJECT => seat.is_some() && seat == you,
        filter::OPPONENT => seat.is_some() && you.is_some() && seat != you,
        _ => false,
    }
}

/// Whether `ev` passes entry `e`'s affected filter. `SELF` names the
/// source object, or for a shield row its recipient, an object or a seat
/// (CR 615.7). A "would win" entry ([`qual::WON`]) names seats too: the
/// event's winner mask must intersect them (CR 104.2b, 101.2).
fn affected_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    e: &ReplEntry,
    (ev, staged): (&Event, &[Event]),
) -> bool {
    if e.qualifier == gx_view::repl_index::qual::WON {
        return qual::win_ok(g, ch, e, ev);
    }
    if let Some(r) = damage_amount::affected_obj(g, ch, e, ev) {
        return r;
    }
    let you = you_of(g, ch, e);
    if e.affected_filter == filter::OPPONENT_NONTOKEN_CREATURE {
        return matches!(affected(ev), Affected::Obj(v) if rider::nontoken_opponent_creature(g, ch, v, you));
    }
    let (itself, seat) = match affected(ev) {
        Affected::Seat(s) => (e.source == u32::from(s), Some(s)),
        // An entering permanent's own counters name the object its move
        // makes: it is "a permanent you control" as it enters (CR 614.1c).
        Affected::Obj(v) => (
            v == e.source,
            entering::obj_seat(g, ch, staged, ev, (v, e.affected_filter)),
        ),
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
fn source_ok<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ch: &View<'_>,
    e: &ReplEntry,
    ev: &Event,
) -> bool {
    if e.source_filter == filter::ANY {
        return true;
    }
    let Some(src) = source(ev) else {
        return false;
    };
    // The source clause of a created prevention (CR 615.2): every creature
    // but the one subtype its routine names.
    if e.source_filter == filter::NON_SUBTYPE_CREATURE {
        return source::non_subtype_creature(g, prog, ch, src, routine::arg(e.routine));
    }
    if source::recorded_ignored(e) {
        return true;
    }
    if let Some(r) = damage_amount::source(g, ch, e, src) {
        return r;
    }
    let you = you_of(g, ch, e);
    let seat = controller_of(g, ch, src);
    if gx_state::mutant::on("source-filter-battlefield-only") && !source::on_battlefield(g, src) {
        return false;
    }
    if e.source_filter == filter::CREATURE {
        return source::creature(g, ch, src);
    }
    if let Some(r) = source::quality(g, ch, e.source_filter, src) {
        return r;
    }
    relation_ok(e.source_filter, src == e.source, seat, you)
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

/// What a replacement entry's filters read of the engine: the store it tests
/// objects in, and the program whose definitions and subtype ids it serves
/// (CR 615.2: a created shield's source clause names a subtype).
pub struct Reads<'a, G: ?Sized> {
    /// The store.
    pub g: &'a mut G,
    /// The program.
    pub prog: &'a dyn gx_view::ce::part::Program,
}

/// The probe (07 "Algorithms"): the candidates of `ev` not in `applied`.
/// One AND and one branch when the kind bit is clear. `staged` is the
/// batch so far, whose `ShieldUse` rows lower a shield's amount left;
/// `ch` is the current `chars` view the filters read (D12).
pub fn probe<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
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
    // Engine point (CR 616.1g): the loss contained in damage to a player is
    // offered beside the damage, before the damage effect has been chosen.
    if kind == K::DamageDealt
        && ev.b < crate::exec::SEAT_LIMIT
        && gx_state::mutant::on("contained-loss-offered")
    {
        let l = idx.bucket(gx_state::event::bucket::id(K::LoseLife, q));
        c.iter_mut().zip(l.iter()).for_each(|(w, x)| *w |= *x);
    }
    for (w, a) in c.iter_mut().zip(applied.iter()) {
        *w &= !*a;
    }
    let mut out = EMPTY;
    let mut m = c;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = idx.entry(i);
        let shield_ok = shield_serves(g, &e, staged, ev);
        if shield_ok
            && qual_ok(g, &e, ev)
            && zone_redirect::affected_ok(g, prog, ch, &e, (ev, staged))
                .unwrap_or_else(|| affected_ok(g, ch, &e, (ev, staged)))
            && source_ok(g, prog, ch, &e, ev)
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

/// Runs routine `id` on row `at`; returns the result bit. A row that ends
/// dropped is removed.
pub fn rewrite<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    id: u16,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let arg = routine::arg(id);
    let set = |rows: &mut Rows<'_>, e: Event| {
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
            // Engine point (CR 615.10): a fixed amount prevents the whole event.
            let left = if arg == routine::ALL || gx_state::mutant::on("prevent-amount-whole") {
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
                with_amount(&ev, damage_amount::scaled(amount(&ev), arg as u32)),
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
        routine::EXILE_RIDER | routine::MADNESS => {
            if let Some(to) = redirect_zone(g, &ev, u16::from(crate::exec::zone_code::EXILE)) {
                set(rows, ev.with_c(pack_dest(to, Pos::Top)));
            }
            result::MODIFIED
        }
        routine::REPEAT => {
            if ev.event_kind() == Some(K::ZoneMove) && ev.cause == Cause::Create as u8 {
                return Err(ReplError::RepeatCreate);
            }
            for _ in 1..arg.max(1) {
                rows.insert_child(at, ev)?;
            }
            result::INSTEAD
        }
        routine::COUNTER_INSTEAD => counters::remove_instead(rows, at, arg)?,
        routine::ZONE_REPL => zone_redirect::rewrite(g, rows, at, arg)?,
        routine::GAIN_INSTEAD => {
            let seat = match affected(&ev) {
                Affected::Seat(s) => s,
                _ => decider(g, ch, &ev),
            };
            if crate::exec::each::left(g, seat) {
                rows.remove(at);
                result::SKIPPED
            } else {
                set(rows, Event::gain_life(ev.batch, seat, arg as u32, 0));
                result::INSTEAD
            }
        }
        _ => 0,
    })
}

/// Applies entry `i` of `idx` to row `at`: records it in the applied set,
/// then runs its routine (and its shield's use with `amount`, CR 615.7;
/// `0` means as much as the shield can). The applied set bounds applications
/// (CR 614.5); no routine proposes events through `act` yet, so there is no
/// nesting to count (07 "Invariants").
pub fn apply_entry<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    i: usize,
    amount: u8,
) -> Result<(), ReplError> {
    let e = idx.entry(i);
    if let Some(a) = rows.applied.get_mut(at) {
        repl_index::insert(a, i);
    }
    let prevent = e.flags() & flags::PREVENTION != 0;
    let unprev = prevent && shield::unpreventable(rows.ev.get(at)); // CR 615.12
    let bit = match routine::form(e.routine) {
        routine::SHIELD | routine::SHIELD_GAIN => use_shield(g, rows, at, &e, amount)?,
        _ if unprev => 0,
        routine::REGENERATE => regen::apply(g, rows, at, &e)?,
        _ => rewrite(g, ch, rows, at, e.routine)?,
    };
    let prevented = prevent && !unprev;
    rows.result |= if prevented { result::PREVENTED } else { bit };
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
    rows: &mut Rows<'_>,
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

/// The cursor past final row `cursor`. A final `DamageDealt` row first
/// stages its results right after it, with empty applied sets, so they are
/// probed next; one that deals nothing is dropped (07 "Damage", CR 120.3,
/// 120.8). The cursor passes a row once, so no result is staged twice.
fn advance<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    cursor: usize,
) -> Result<usize, ReplError>
where
    G::Derived: Buffer,
{
    let ev = *rows.ev.get(cursor).ok_or(ReplError::Staging)?;
    // An `Attach`, object `AddCounters`, or entering `TurnFaceDown` row
    // names the object a move makes; one whose move was dropped or went
    // elsewhere is dropped (CR 614.12, 122.6, 701.40f, and the chosen-type
    // and chosen-colour marks of `act::entering::chosen`, CR 614.1c).
    let names_made = crate::act::entering::names_moved(&ev);
    if names_made && !entering::attach_holds(g, rows, cursor, &ev) {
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
    lifelink::stage_results(rows, cursor, out.get(..n).ok_or(ReplError::Staging)?)?;
    Ok(cursor + 1)
}
