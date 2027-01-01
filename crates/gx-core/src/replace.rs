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

use gx_prog::side;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone::{Cause, Pos, ZoneClass, pack_dest, unpack_dest};
use gx_view::derive::{Buffer, DeriveError, PullCx, ReplBuf, Source, View, ViewId, WorkParts};
use gx_view::repl_index::{self, Bits, EMPTY, NIL, ReplIndex, class, filter, flags, routine};

mod alike;
pub(crate) mod apnap;
mod body;
pub(crate) mod chance;
mod contest;
mod copy_host;
mod counters;
pub(crate) mod creation;
mod damage_amount;
mod damage_to;
pub(crate) mod drawn;
mod each_token;
mod entering;
pub(crate) mod excess;
mod filters;
mod floor;
mod has_dealt;
mod less;
pub(crate) mod lifelink;
pub mod matching;
pub(crate) mod milled;
mod noted;
mod numbering;
mod phase1;
mod program_filter;
pub(crate) mod protection;
mod put_counters;
mod qual;
mod regen;
pub(crate) mod rider;
mod shield;
mod source;
mod then;
mod then_from;
mod tokens;
pub(crate) mod unearth;
mod values;
mod zone_redirect;
pub use alike::{repeated, tapped_already};
pub use apnap::apnap_order;
pub(crate) use apnap::early_turn;
pub(crate) use contest::{Apply, Contest};
pub use filters::{Affected, affected, decider, decider_in, source};
use filters::{affected_ok, affected_ok_hot, controller_of, owner_of, slot_of, source_ok, you_of};
pub(crate) use filters::{source_controller, zone_class_of};
pub use numbering::numbering_ok;
pub(crate) use phase1::{Stop, TURN, phase1_to};
pub use phase1::{phase1, phase1_via};
use qual::qual_ok;
pub use shield::add_event;
pub(crate) use shield::{offered, shield_answer_ok, zero_damage_stays};
use shield::{shield_serves, use_shield};
use values::{amount, amount_after, redirect_zone, with_amount};

/// Staged rows a batch may hold in phase 1 (07 "Failure modes"): more than the undo record takes at four
/// seats, 288 tokens with a counter each (#6576). The control stack bounds a batch at a choice.
pub const MAX_ROWS: usize = 768;

const _: () = assert!(MAX_ROWS == gx_state::scratch::REPL_ROWS);
const _: () = assert!(
    core::mem::size_of::<Bits>() == gx_state::scratch::REPL_SET_WORDS * core::mem::size_of::<u64>()
);

/// A decider's answer that declines optional entry `i` instead of applying
/// it (`DECLINE | i`, CR 614.1 "you may ... instead"): the entry joins the
/// row's applied set without running its routine.
pub const DECLINE: u16 = 0x8000;

/// Virtual entry index for an entering permanent's own entry replacement
/// (`Program::entry`, CR 614.1c, 614.12, 616.1e). Above `0..MAX_E` and below [`DECLINE`].
pub const OWN_ENTRY: u16 = repl_index::MAX_E as u16;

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
    /// Internal flag, set in the frame of a question on a batch that creates tokens: how a token
    /// enters is staged after its creation is settled (CR 616.1g). A frame without it was saved by an
    /// engine that staged an entry that asks early with the batch ([`entering::late::older`]).
    pub(crate) const LATE: u8 = 0x10;
    /// Internal flag: staged batch contains a `PatchAdd` row (cleared on `Phase1::Done`).
    pub(crate) const HAS_PATCH: u8 = 0x80;
    /// Internal flag: own entering modifiers deferred to phase 1 (cleared on `Phase1::Done`).
    pub(crate) const OWN_DEFERRED: u8 = 0x40;
    /// Internal flag: `cursor` applied its deferred own entry (cleared on advance / `Phase1::Done`).
    pub(crate) const OWN_APPLIED: u8 = 0x20;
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
    /// The slot of the created token at the cursor when the rows of its entry are staged
    /// ([`entering::late`]); [`Rows::ALL`] when the batch was staged with every token's, else
    /// [`Rows::NONE`]. Not saved.
    pub(crate) entered: u32,
    /// Whether some card may hear a prevention ([`noted::listen`]). Not saved.
    hears: bool,
    /// Whether an effect staged with the batch takes the abilities of what enters (CR 613.1f), when
    /// some card may say what can't happen to it ([`Rows::read_effects`]). Read back with a frame.
    strips: bool,
}

impl<'a> Rows<'a> {
    /// No token's slot.
    pub(crate) const NONE: u32 = u32::MAX;
    /// Every token.
    pub(crate) const ALL: u32 = u32::MAX - 1;

    /// An empty batch over `Scratch`'s `buf` (resets `n` and `result` only:
    /// every reader is bounded by `n` and [`push`] writes both `ev[i]` and
    /// `applied[i]`).
    pub fn over(buf: ReplBuf<'a>) -> Self {
        Self {
            ev: buf.ev,
            applied: buf.applied,
            n: 0,
            result: 0,
            entered: Self::NONE,
            hears: false,
            strips: false,
        }
    }

    /// Returns the borrowed `Scratch` buffer.
    pub fn into_buf(self) -> ReplBuf<'a> {
        ReplBuf {
            ev: self.ev,
            applied: self.applied,
        }
    }

    /// Notes what the effects staged in `payload` with the rows take from what enters.
    #[inline]
    pub(crate) fn read_effects(&mut self, prog: &dyn gx_view::ce::part::Program, payload: &[u16]) {
        if prog.has_cant_move() {
            self.strips =
                crate::act::entering::own::staged_remove_all(prog, self.rows(), payload, None);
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

    /// Drops the first `n` rows, which are written.
    pub(crate) fn drop_first(&mut self, n: usize) {
        let n = n.min(self.n);
        self.ev.copy_within(n..self.n, 0);
        self.applied.copy_within(n..self.n, 0);
        self.n -= n;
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

    /// Takes row `from` out and puts it in front of row `to`, which stands before it.
    pub(crate) fn lift(&mut self, from: usize, to: usize) {
        if from < self.n && to <= from {
            if let Some(t) = self.ev.get_mut(to..=from) {
                t.rotate_right(1);
            }
            if let Some(t) = self.applied.get_mut(to..=from) {
                t.rotate_right(1);
            }
        }
    }

    /// Inserts `ev` after row `at`, inheriting its applied set (CR 614.5).
    fn insert_child(&mut self, at: usize, ev: Event) -> Result<(), ReplError> {
        // Engine point (CR 616.1f, 614.5): a child starts with nothing applied.
        let applied = if gx_state::mutant::on("replace-children-start-unapplied") {
            EMPTY
        } else {
            self.applied_of(at)
        };
        self.insert_row(at + 1, ev, applied)
    }

    /// Makes `ev` row `at`, in front of the row that is there now.
    fn insert_row(&mut self, at: usize, ev: Event, applied: Bits) -> Result<(), ReplError> {
        self.push(ev)?;
        let end = self.n;
        if let Some(t) = self.ev.get_mut(at..end) {
            t.rotate_right(1);
        }
        if let Some(t) = self.applied.get_mut(at..end) {
            t.rotate_right(1);
        }
        if let Some(a) = self.applied.get_mut(at) {
            *a = applied;
        }
        Ok(())
    }

    /// Inserts `ev` after row `at`, an event that no replacement effect applies to.
    pub(crate) fn insert_final(&mut self, at: usize, ev: Event) -> Result<(), ReplError> {
        self.insert_child(at, ev)?;
        self.set_applied(at + 1, EMPTY.map(|w: u64| !w))
    }

    /// Inserts `ev` after row `at` with nothing applied to it.
    pub(crate) fn insert_plain(&mut self, at: usize, ev: Event) -> Result<(), ReplError> {
        self.insert_child(at, ev)?;
        self.set_applied(at + 1, EMPTY)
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
    if kind == K::SetFace && ev.cause == gx_state::event::emit::face_change::MELD {
        return EMPTY;
    }
    // Engine point (CR 614.11): a draw that finds no card meets no replacement.
    if gx_state::mutant::on("cardless-draw-unreplaced") && kind == K::Draw && ev.a == 0 {
        return EMPTY;
    }
    // Engine point (CR 120.4b): wrong, damage meets no replacement or prevention.
    if gx_state::mutant::on("damage-skips-replacement") && kind == K::DamageDealt {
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
            && !point_drops(kind, ev, &e)
            && qual_ok(g, &e, ev)
            && zone_redirect::affected_ok(g, prog, ch, &e, (ev, staged))
                .unwrap_or_else(|| affected_ok_hot(g, prog, ch, &e, (ev, staged)))
            && source_ok(g, prog, ch, &e, ev)
            && damage_to::entry_ok(g, prog, ch, &e, ev)
            && milled::once_for_event(g, prog, ch, (&e, ev), staged)
        {
            repl_index::insert(&mut out, i);
        }
    }
    qual::settled(idx, kind, ev, out)
}

/// Whether a `class::CANT` replacement drops `ev` as things are now (CR 614.17c), so that nobody may choose it
/// and nothing else happens in its place. `staged` is the batch it is in, if it is in one.
pub(crate) fn barred<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (ev, staged): (&Event, &[Event]),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    for v in [ViewId::Chars, ViewId::ReplIndex] {
        pcx.pull(&*g, d, v).map_err(ReplError::Derive)?;
    }
    let idx = repl_index::read(&*d).map_err(ReplError::Derive)?;
    if ev.event_kind().is_some_and(|k| !idx.has_cant(k)) {
        return Ok(false);
    }
    let cand = probe(g, pcx.prog, &idx, &d.view(), ev, &EMPTY, staged);
    Ok(!repl_index::is_empty(&cand) && narrow(&idx, &cand).1)
}

/// Whether an effect has something else done in place of the keyword action `ev`, an `Act` that is about to be done
/// (CR 614.1a), but for the effects that were applied to the action in whose place this one is done (CR 614.5).
/// No such effect asks whether to apply, so it is replaced whichever of them is chosen.
#[cold]
#[inline(never)]
pub(crate) fn takes_place<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    ev: &Event,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    for v in [ViewId::Chars, ViewId::ReplIndex] {
        pcx.pull(&*g, d, v).map_err(ReplError::Derive)?;
    }
    let idx = repl_index::read(&*d).map_err(ReplError::Derive)?;
    // Engine point (CR 614.6): wrong, the action is done whatever takes its place.
    if idx.kinds() & K::Act.mask() == 0 || gx_state::mutant::on("keyword-action-not-replaced") {
        return Ok(false);
    }
    let had = match crate::control::replace::resolves(g) {
        true => crate::control::replace::already(g, &idx),
        false => EMPTY,
    };
    let cand = probe(g, pcx.prog, &idx, &d.view(), ev, &had, &[]);
    Ok(!repl_index::is_empty(&cand))
}

/// `seat` about to draw `n` cards by one instruction, where an effect has something else done in place of all of it
/// (CR 121.2a, 614.1a), unless that player can't draw even the first of them (CR 614.17c).
#[inline(always)]
pub(crate) fn whole_draw<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    of: (u8, u32),
) -> Result<Option<Event>, ReplError>
where
    G::Derived: Buffer,
{
    match pcx.prog.has_whole_draws() {
        true => whole_draw_taken(g, d, pcx, of),
        false => Ok(None),
    }
}

/// [`whole_draw`] in a program that has such an effect.
#[cold]
#[inline(never)]
fn whole_draw_taken<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (seat, n): (u8, u32),
) -> Result<Option<Event>, ReplError>
where
    G::Derived: Buffer,
{
    let ev = drawn::about_to_draw(seat, n);
    // Engine point (CR 614.7, wrong): an instruction of no card is one to draw.
    let taken = (n != 0 || gx_state::mutant::on("draw-of-no-card-replaced"))
        && takes_place(g, d, pcx, &ev)?
        // Engine point (CR 614.17c, wrong): a draw that can't happen is replaced.
        && (gx_state::mutant::on("barred-draw-replaced-whole")
            || !barred(g, d, pcx, (&Event::draw(0, seat, 0), &[]))?);
    Ok(taken.then_some(ev))
}

/// Whether an engine point drops candidate `e` for `ev` (never in release).
#[inline(always)]
fn point_drops(kind: K, ev: &Event, e: &ReplEntry) -> bool {
    // Engine point (CR 400.6): a move meets only the replacement effects
    // of the moving object, not those that come from elsewhere.
    let own_only = kind == K::ZoneMove
        && gx_state::mutant::on("zone-move-own-replacements-only")
        && !matches!(affected(ev), Affected::Obj(v) if v == e.source);
    // Engine point (CR 111.5): wrong, a prohibition on entering the
    // battlefield (class "can't") does not stop a token being created.
    let made = kind == K::ZoneMove
        && gx_state::mutant::on("token-made-past-cant-enter")
        && ev.cause == Cause::Create as u8
        && e.class() == class::CANT;
    own_only || made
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

/// Runs `e`'s rewrite routine, consuming a `ONCE` drop shield row when one
/// replaces the event (CR 614.10).
fn apply_rewrite<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    if routine::form(e.routine) == routine::DROP && shield::shield_once(g, e) {
        return shield::drop_once(g, rows, at, e);
    }
    if routine::form(e.routine) == routine::ZONE_REPL
        && routine::arg(e.routine) == routine::UNDER_YOU
    {
        return zone_redirect::under_you(g, ch, rows, at, e);
    }
    if routine::form(e.routine) == routine::REPEAT
        && routine::arg(e.routine) == routine::TOKEN_UNDER_YOU
    {
        return tokens::under_you(g, ch, rows, at, e);
    }
    if counters::is_rider(e.routine) {
        let by = filters::doer_of(g, ch, e);
        return counters::prevent_and_change(rows, at, routine::arg(e.routine), by);
    }
    rewrite(g, ch, rows, at, e.routine)
}

/// Drops row `at` and any staged children that belonged to it.
fn drop_row(rows: &mut Rows<'_>, at: usize, ev: &Event) -> u8 {
    rows.remove(at);
    if ev.kind == K::ZoneMove as u8 {
        crate::act::entering::changed::drop_after(rows, at);
    } else if crate::act::entering::turn::is_turn(ev) {
        crate::act::entering::turn::drop_staged(rows, at, ev.a);
    }
    result::SKIPPED
}

/// Redirects row `at` to zone `arg` (exile rider/madness when `exile`) and drops any entering
/// effect staged for a move that no longer goes to the battlefield.
fn redirect_row<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
    ev: &Event,
    arg: u16,
    exile: bool,
) -> u8 {
    // CR 111.1, 701.7a: a token that would enter goes nowhere else, there is none.
    if each_token::creates(ev) && arg != routine::ZONE_BATTLEFIELD {
        return drop_row(rows, at, ev);
    }
    if let Some(to) = redirect_zone(g, ev, arg) {
        let next = if exile {
            ev.with_c(pack_dest(to, Pos::Top))
        } else {
            values::redirected(g, ev, to)
        };
        if let Some(r) = rows.ev.get_mut(at) {
            *r = next;
        }
        if ev.kind == K::ZoneMove as u8 && to != gx_state::zone::battlefield(g.regions().n) {
            crate::act::entering::changed::drop_after(rows, at + 1);
        }
    }
    if exile {
        result::MODIFIED
    } else {
        values::redirect_result(ev)
    }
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
    if let Some(r) = less::apply(rows, at, &ev, id) {
        return Ok(r);
    }
    Ok(match routine::form(id) {
        routine::DROP => drop_row(rows, at, &ev),
        routine::NONE if arg == routine::NOT_PREVENTED => {
            set(rows, shield::made_unpreventable(&ev));
            0
        }
        routine::PREVENT if counters::is_rider(id) => {
            counters::prevent_and_change(rows, at, arg, None)?
        }
        routine::PREVENT if then::is_then(id) => then::apply(g, ch, rows, at, arg)?,
        // The rider is staged once the entry is applied (`rider::after`).
        routine::PREVENT if then_from::is_from(id) => result::PREVENTED,
        routine::PREVENT if body::is_body(id) && ev.kind == K::Draw as u8 => result::INSTEAD,
        routine::PREVENT if body::is_body(id) => result::MODIFIED,
        routine::PREVENT => {
            match ev
                .event_kind()
                .and_then(|k| amount_after(k, id, amount(&ev)))
            {
                Some(0) => rows.remove(at),
                Some(n) => set(rows, with_amount(&ev, n)),
                None => {}
            }
            result::PREVENTED
        }
        routine::MULTIPLY | routine::ADD if ev.event_kind() == Some(K::AddCounters) => {
            put_counters::apply(rows, at, id)
        }
        routine::MULTIPLY | routine::ADD if milled::mills(&ev) => milled::more(g, rows, at, id)?,
        routine::MULTIPLY | routine::ADD => {
            if let Some(n) = ev
                .event_kind()
                .and_then(|k| amount_after(k, id, amount(&ev)))
            {
                set(rows, with_amount(&ev, n));
            }
            result::MODIFIED
        }
        routine::REDIRECT => redirect_row(g, rows, at, &ev, arg, false),
        routine::EXILE_RIDER | routine::MADNESS => redirect_row(
            g,
            rows,
            at,
            &ev,
            u16::from(crate::exec::zone_code::EXILE),
            true,
        ),
        routine::REPEAT => tokens::repeat(g, rows, at, arg)?,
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
    let prevented = prevent && !unprev;
    let before = noted::before(rows, at, prevented, &e);
    let bit = match routine::damage_kind(e.routine) {
        routine::DamageKind::Shield => use_shield(g, rows, at, &e, amount)?,
        routine::DamageKind::ShieldRider => rider::use_for_life(g, rows, at, &e, amount)?,
        routine::DamageKind::PreventRider if unprev => then::unprevented(g, ch, rows, at, &e)?,
        _ if unprev => 0,
        routine::DamageKind::Redirect => {
            let bit = damage_to::apply(g, ch, rows, at, &e, amount);
            if gx_state::mutant::on("redirect-applies-twice")
                && routine::arg(e.routine) == repl_index::permanent::DAMAGE_TO_SOURCE
                && let Some(a) = rows.applied.get_mut(at)
            {
                repl_index::remove(a, i);
            }
            bit
        }
        _ => {
            let was = (e.shield != NIL)
                .then(|| rows.ev.get(at).copied())
                .flatten();
            let had = rows.n;
            let bit = apply_other(g, ch, rows, at, &e)?;
            // CR 609.7b: a prevention that prevented none of the damage is not used up.
            if !was.is_some_and(|ev| shield::prevents_none(&e, &ev)) {
                shield::end_once(g, rows, at, &e, was.filter(|_| rows.n < had))?;
            }
            bit
        }
    };
    // CR 614.6: a replacement matching destruction itself ("would be destroyed,
    // exile it instead", `qual::DESTROYED`) replaces destruction away, so a
    // `MOVE_SET` destroy collector does not count it.
    if !unprev
        && routine::form(e.routine) == routine::REDIRECT
        && e.qualifier == repl_index::qual::DESTROYED
        && let Some(r) = rows.ev.get_mut(at)
        && r.event_kind() == Some(K::ZoneMove)
        && r.cause == Cause::Destroy as u8
    {
        *r = r.with_flags(r.flags() | gx_state::event::emit::NO_COLLECT);
    }
    noted::note(idx, rows, before, (at, i))?;
    rows.result |= if prevented { result::PREVENTED } else { bit };
    Ok(())
}

fn apply_other<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    match routine::form(e.routine) {
        routine::REGENERATE => regen::apply(g, rows, at, e),
        routine::UMBRA_ARMOR => regen::apply_umbra(g, ch, rows, at, e),
        routine::ZONE_REPL if repl_index::everywhere::is_dredge(e.routine) => {
            zone_redirect::apply_dredge(g, rows, at, e)
        }
        _ => apply_rewrite(g, ch, rows, at, e),
    }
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
        /// Whether [`OWN_ENTRY`] is also a candidate (CR 614.1c, 616.1e).
        own_cand: bool,
        /// Who chooses.
        decider: u8,
    },
    /// How the token that creation row `cursor` makes enters is staged and asks something before
    /// the counters it enters with are replaced (CR 616.1g, 614.12, 702.136a). Or, with the bit
    /// `TURN`, the rows of a player whose permanents ask such a thing begin at that row (CR 101.4).
    Ahead {
        /// The row, and the bit.
        cursor: usize,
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

#[inline(always)]
fn advance_plain<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    read: (&dyn gx_view::ce::part::Program, &View<'_>),
    rows: &mut Rows<'_>,
    cursor: usize,
    ev: &Event,
) -> Result<usize, ReplError> {
    if crate::act::entering::names_moved(ev) && !entering::holds(g, read, rows, cursor, ev) {
        rows.remove(cursor);
        return Ok(cursor);
    }
    if drawn::expands(rows, cursor, ev)? {
        return Ok(cursor);
    }
    if ev.kind == K::GameOver as u8 {
        drawn::ends(rows, cursor);
    }
    Ok(cursor + 1)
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
    if names_made && !entering::holds(g, (pcx.prog, &d.view()), rows, cursor, &ev) {
        rows.remove(cursor);
        return Ok(cursor);
    }
    if ev.event_kind() != Some(K::DamageDealt) {
        if ev.kind == K::GameOver as u8 {
            drawn::ends(rows, cursor);
        }
        return Ok(cursor + 1);
    }
    let mut out = [Event::ZERO; crate::act::MAX_RESULTS];
    let n = crate::act::damage_results(g, d, pcx, &ev, &mut out)?;
    // Engine point `prevented-damage-triggers` (CR 120.8, 603.2g, wrong): a
    // row that deals nothing stays as a zero-damage occurrence.
    if n == 0 && !zero_damage_stays() {
        rows.remove(cursor);
        return Ok(cursor);
    }
    let done = rows.ev.get(..cursor).unwrap_or(&[]);
    let n = counters::only_what_is_there(g, done, &mut out, n);
    lifelink::stage_results(rows, cursor, out.get(..n).ok_or(ReplError::Staging)?)?;
    // CR 120.10: only a program that reads excess damage records it.
    if pcx.prog.rare() & gx_prog::rare::EXCESS != 0 {
        excess::stage(g, d, rows, cursor)?;
    }
    if pcx.prog.side_flags() & side::flag(side::HAS_DEALT) != 0 {
        has_dealt::stage(g, rows, cursor)?;
    }
    // Engine point (CR 120.4d): wrong, the results happen but the damage event
    // does not: the row goes and its results, now at `cursor`, are probed next.
    if gx_state::mutant::on("damage-event-not-recorded") {
        rows.remove(cursor);
        return Ok(cursor);
    }
    Ok(cursor + 1)
}
