//! `gx-core::control::leave`: a seat leaving the game (13 "Leave", CR
//! 800.4a), the departure part of the `Game` frame's module
//! (`control::game` re-exports [`stage_leave`], [`stage_whole`], [`leave`]
//! and [`game_over_row`]).
//!
//! Design: [13-multiplayer.md](../../../../docs/hld/13-multiplayer.md) "Leave";
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [800](../../../../docs/rules/800-multiplayer.md).
//!
//! Every departure is `SeatLeaves` first, then the steps (#423): a
//! concession ([`leave`]), the lose-the-game op ([`stage_first`]) and a
//! loss the `Sba` pass finds (CR 704.5a to 704.5c, 704.6c) put only the
//! leavers' `SeatLeaves` (and the tail-owed bit) in their batch; the
//! departure is staged in the next batches from the seats whose left flag
//! is then set ([`rest`], [`tail_batch`]), so a `SeatLeaves` a replacement
//! drops ceases nothing and ends nothing.
//!
//! The departure is CR 800.4a's steps in rule order: owned objects cease to
//! exist, control effects giving a leaver control end, what a leaver still
//! controls is exiled, its pending triggers are dropped. It is one event
//! batch when it fits the staged rows (S/2). A late four-seat departure can
//! need more (a leaver's 100-card deck and its tokens, about 400 rows
//! against 320), so it is split across batches in that same fixed order
//! (13 "Split departure"):
//!
//! 1. The first batch holds the shields' ends (#427), every owned object
//!    outside the leavers' own libraries, hands and graveyards, and as many
//!    of their own-zone cards as fit with a row kept for `GameOver`.
//! 2. Each next batch ([`rest`]) holds more of those cards; the batch
//!    that ceases the last of them also holds the rest of the steps (control
//!    ends, controlled objects exiled, pending triggers dropped).
//!
//! CR 800.4a's "then" is a batch boundary when it matters (B-F1): when a
//! batch ends a leaver's control effects (`CeEnd`) or ceases a leaver's
//! object (an Aura's static) while a leaver controls (layer 2) a permanent
//! it does not own, that batch stops after the `CeEnd` rows; the next reads
//! `chars` again and exiles only what a leaver still controls, then drops
//! its triggers. [`leave`], the `Sba` pass and the SBA hook propose that
//! next batch as soon as the first finishes, whatever the leaver owns
//! (#499). A departure with no such permanent is one batch, as before.
//! `GameOver` follows the departure's last batch (CR 104.2a; #500),
//! and a departure that ends the game is `GameOver` alone: none
//! of the steps is staged and the leavers' objects are kept (#468).
//!
//! A batch that leaves a rest sets the seat header's tail-owed bit
//! (`TailOwed` 1; a concession's and the op's `SeatLeaves` batch always
//! does) and the departure's last batch clears it (`TailOwed` 0), so the
//! owed rest is one header read ([`owed`]), whoever staged the first
//! batch (#584).
//!
//! Each batch is atomic. [`leave`] and the `Sba` pass run the next batches
//! at once; `control::step`'s loop runs any still owed ([`leave_rest`])
//! before its game-over check and before any decision, so the whole
//! departure lands in one transition, under the caller's one undo mark. The
//! owed rest is found from the store, never a scan: the header's flags
//! byte.

use gx_state::event::{Event, EventKind, RegionsRef, emit::leave_cause};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::resolve::later::Held;
use super::{Ctx, GameStore, StepError};

mod batch;
mod designations;
mod grantees;
mod lent;
mod shields;
mod walk;
mod withdraw;
mod would_begin;

pub(super) use batch::rest;
use batch::{Batch, header_flags, push_leaves, tail_state};
pub use batch::{leave_rest, owed, tail_batch};
use grantees::grantees;
pub use shields::{Ends, shield_ends, stage_shield_ends};
pub(crate) use withdraw::owe_rest;
pub use withdraw::{Abandon, WITHDRAWN, abandon_casts, blocked};
pub(super) use withdraw::{back_to, gone_since};
use withdraw::{beside_payment, drop_mana_abilities, keep_gone, passes_on, withdraw};
pub use would_begin::end_skipped_turns;

/// The rows of one departure batch, staged into a caller's buffer: the
/// caller proposes them as one event batch through `act`, alone or after
/// rows of its own (the `Sba` pass, `LOSE_GAME`). A counting `Rows` writes
/// nothing and only counts (the split's sizing pass).
struct Rows<'o> {
    out: &'o mut [Event],
    n: usize,
    count_only: bool,
    /// Rows past the buffer are counted, not an error: the caller reads
    /// `n` against the buffer's length and truncates back when too many.
    soft: bool,
}

impl Rows<'_> {
    fn push(&mut self, ev: Event) -> Result<(), StepError> {
        let n = self.n;
        if !self.count_only {
            match self.out.get_mut(n) {
                Some(row) => *row = ev,
                None if self.soft => {}
                None => return Err(StepError::Stall(full(n))),
            }
        }
        self.n += 1;
        Ok(())
    }
}

fn full(n: usize) -> gx_state::journal::CapacityExceeded {
    gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::LeaveRows,
        need: n as u32 + 1,
        free: n as u32,
    }
}

/// Whether bit `i` of slot bitset `set` is set (a short set has none).
fn in_set(set: &[u8], i: usize) -> bool {
    set.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0)
}

/// Whether seat `s` is in seat mask `mask`.
fn seat_in(mask: u8, s: u8) -> bool {
    s < 8 && mask & (1 << s) != 0
}

/// The first batch of seats `mask` conceding (13 "Leave", "Split
/// departure"; CR 104.3a, 800.4a; #423), for a host that proposes it
/// itself: one `SeatLeaves` per seat, ascending, with cause `CONCEDE`, and
/// `TailOwed` 1 when the tail-owed bit is clear. The 800.4a steps (owned
/// objects cease, control effects giving a leaver control end, what a
/// leaver still controls is exiled, its pending triggers drop) are
/// proposed after it by [`leave_rest`] for the seats whose left flag is
/// then set, so a `SeatLeaves` a replacement drops ceases nothing.
/// `d`, `pcx` and `skip` are kept for the callers; nothing reads them.
/// Returns the rows written into `out`.
pub fn stage_leave<G: GameStore>(
    g: &mut G,
    _d: &mut G::Derived,
    _pcx: &mut gx_view::derive::PullCx<'_>,
    mask: u8,
    _skip: &[u8],
    out: &mut [Event],
) -> Result<usize, StepError> {
    let mark = !tail_state(g).0;
    batch::stage_leaves(out, mask, leave_cause::CONCEDE, mark)
}

/// The whole departure of seats `mask` as one batch with no `GameOver`:
/// `SeatLeaves` and 800.4a's steps read before the leavers' control effects
/// end (no "then" split unless a leaver owns an own-zone card). No engine
/// path takes it: the shape before #423, kept for the scenario runner's
/// wrong engines (CR 104.2a's `NoGameOver`, 800.4a's `ThenIgnored`). A
/// `ce` record scoped to an object stands in for the "then"
/// ([`Leavers::returns`]). Returns the rows written into `out`.
pub fn stage_whole<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    mask: u8,
    out: &mut [Event],
) -> Result<usize, StepError> {
    let mut rows = Rows {
        out,
        n: 0,
        count_only: false,
        soft: false,
    };
    push_leaves(&mut rows, mask, leave_cause::CONCEDE)?;
    stage_steps(g, d, pcx, Leavers::of(mask), &mut rows, false)?;
    Ok(rows.n)
}

/// The lose-the-game op's rows (CR 104.3, 800.4a; #423, #584): seat
/// `mask`'s `SeatLeaves` with cause `LOSE`, and `TailOwed` 1 when `mark`
/// (the bit is clear and the op's batch sets it nowhere else). The
/// departure and, when at most one seat remains, `GameOver` follow once the
/// op's batch is done: `control::step` runs [`leave_rest`] while the bit is
/// set. Returns the rows written into `out`.
pub fn stage_first(mask: u8, mark: bool, out: &mut [Event]) -> Result<usize, StepError> {
    batch::stage_leaves(out, mask, leave_cause::LOSE, mark)
}

/// The 800.4a steps after `SeatLeaves` for `lv`: owned objects outside the
/// leavers' own zones (over several batches when one can't hold them), then
/// own-zone cards while they fit, then (only when every one fitted and no
/// "then" boundary is owed) the rest of the steps.
/// Returns whether it staged all, of every departure: a batch that leaves a
/// rest stages `TailOwed` 1 when the bit is clear, and the batch that ends
/// the last owed departure stages `TailOwed` 0. `next` says the "then"
/// splits whatever the leavers own; without it a leaver must own an
/// own-zone card ([`stage_whole`]).
fn stage_steps<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    lv: Leavers,
    rows: &mut Rows<'_>,
    next: bool,
) -> Result<bool, StepError> {
    use gx_view::derive::Buffer;
    pcx.pull(&*g, d, gx_view::derive::ViewId::Chars)
        .map_err(super::derive_error)?;
    let crownless = designations::cant_be_monarch(pcx.prog, g, &d.view());
    designations::handover(g, &lv, crownless, rows)?;
    // 800.4a, 615.1, 400.7: shields on a leaver or its objects end in the
    // first batch, before they cease (07 "Shield lifetime", #427).
    shield_ends(g, Ends::Leavers(lv.mask), |ev| rows.push(ev))?;
    let before = rows.n;
    // Engine point (CR 800.4a): wrong, more owned objects than one batch holds stop the departure.
    rows.soft = !gx_state::mutant::on("wide-departure-in-one-batch");
    let staged = lv.owned(g, rows, Place::Shared, usize::MAX);
    rows.soft = false;
    staged?;
    let shared = rows.n - before;
    // Two rows stay free: `TailOwed` and the caller's `GameOver`.
    let fits = rows.out.len().saturating_sub(2);
    if rows.n > fits && !rows.count_only {
        // More than one batch holds: as many of them as fit, and the steps after them wait for the last.
        rows.n = before;
        lv.owned(g, rows, Place::Shared, fits.saturating_sub(before))?;
        if !tail_state(g).0 {
            rows.push(tail_owed(true))?;
        }
        if rows.n == 0 {
            // Not one fits: a stall, never a batch of nothing that the next step stages again (#429).
            return Err(StepError::Stall(full(0)));
        }
        return Ok(false);
    }
    // One pass over the `ce` records: the control ends counted and the
    // scopes they end set (#466).
    let ends = lv.ending(g, pcx.prog);
    let at = rows.n;
    // The own-zone rows go straight into `rows`; one past its end are
    // counted, and the fitting case keeps what was written.
    rows.soft = true;
    let staged = lv.owned(g, rows, Place::Own, usize::MAX);
    rows.soft = false;
    staged?;
    let own = rows.n - at;
    // 800.4a's "then": when this batch ends a leaver's control effects or
    // ceases its objects (an Aura's static among them) while a leaver
    // controls another's permanent, what it still controls is read after
    // they ended, in the next batch (B-F1, #499).
    let split = (own > 0 || next) && (ends.n > 0 || shared > 0) && lv.holds(g, d);
    // The tail-owed bit, and the left mask: a seat outside `lv` that left
    // may owe a tail this batch does not end.
    let (owed, left) = tail_state(g);
    let last = owed && left & !lv.mask == 0;
    // One row stays free for the caller's `GameOver` (104.2a).
    let cap = rows.out.len().saturating_sub(1);
    let tail = if split {
        // The rows the tail would hold before the control ends: counted.
        let mut count = Rows {
            out: &mut [],
            n: 0,
            count_only: true,
            soft: false,
        };
        lv.tail(g, d, pcx.prog, &mut count, &ends, false)?;
        count.n + ends.n
    } else {
        rows.soft = true;
        let staged = lv.tail(g, d, pcx.prog, rows, &ends, true);
        rows.soft = false;
        staged?;
        if rows.n + usize::from(last) <= cap {
            if last {
                rows.push(tail_owed(false))?;
            }
            return Ok(!owed || last);
        }
        rows.n - at - own
    };
    rows.n = at;
    // The rest is found from the bit, so nothing is held back (#584). A
    // tail that never fits one batch beside its `TailOwed` and `GameOver`,
    // or a first batch with no room for its control ends and its bit, is a
    // counted capacity stall, never a dropped step.
    let room = cap.saturating_sub(rows.n);
    let ends_n = if split { ends.n } else { 0 };
    let mark = usize::from(!owed);
    if tail + 2 > rows.out.len() || ends_n + mark > room {
        return Err(StepError::Stall(full(rows.n + own + tail)));
    }
    lv.owned(g, rows, Place::Own, (room - ends_n - mark).min(own))?;
    if split {
        lv.control_ends(g, pcx.prog, rows, &ends)?;
    }
    if !owed {
        rows.push(tail_owed(true))?;
    }
    Ok(false)
}

/// The `TailOwed` row: `owed` sets the tail-owed bit, else clears it.
fn tail_owed(owed: bool) -> Event {
    Event::new(EventKind::TailOwed, 0).with_b(u32::from(owed))
}

/// Which owned objects one [`Leavers::owned`] walk stages.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// Outside the owner's own library, hand and graveyard.
    Shared,
    /// In the owner's own library, hand or graveyard.
    Own,
}

/// The leaving seats, and the slots of what resolves that stay until its text has ended (CR 608.2m,
/// [`super::resolve::later::departing`]).
#[derive(Clone, Copy)]
struct Leavers {
    mask: u8,
    held: Held,
}

impl Leavers {
    /// The seats `mask`, of whom nothing is held.
    fn of(mask: u8) -> Leavers {
        let held = Held::NONE;
        Leavers { mask, held }
    }
}

/// The move that takes the resolving spell `o` out of the game once its text has ended (CR 608.2m), when the
/// player who owns or controls it left meanwhile (CR 800.4a); `None` for any other object. The departure
/// left its slot, so a card of another player that the leaver had cast is exiled here, not as they left: only
/// the rest of that same text could tell.
pub(crate) fn held_move(r: &RegionsRef<'_>, o: ObjRef) -> Option<Event> {
    let left = zone::left_seats(&r.header.seat_fields);
    let si = gx_state::store::resolve(r.slots, o).filter(|_| left != 0)?;
    let s = r.slots.get(usize::from(si))?;
    let gone = s.stack_source == 0 && zone::ceased(s, r.n, left);
    // Engine point (CR 800.4a): wrong, the spell goes where it would with its caster in the game.
    (gone && !gx_state::mutant::on("departed-spell-to-its-zone")).then(|| {
        let shown = walk::revealed(r.slots, usize::from(si), (r.links, r.links_free), r.n);
        walk::goes(s, o.to_u32(), r.n, (seat_in(left, s.owner()), shown))
    })
}

fn obj_u32(i: usize, incarnation: u16) -> u32 {
    ObjRef {
        slot: i as u16,
        incarnation,
    }
    .to_u32()
}

fn word_used(free: &[u32], i: usize) -> bool {
    free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0)
}

/// The slot bytes of an [`Ending`] bit set: eight seats' slots, one bit each.
const SCOPE_BYTES: usize = 160;
/// The record bytes of an [`Ending`] bit set (a quarter as many records as
/// slots).
const WHICH_BYTES: usize = 40;

/// The `ce` records giving a leaver control, found by one pass over the
/// records ([`Leavers::ending`], #466): how many, which, and the slots
/// they are scoped to, so [`Leavers::returns`] is one bit test and
/// [`Leavers::control_ends`] reads no part.
struct Ending {
    n: usize,
    /// Slot `i` is the scope of an ending record: bit `i % 8` of byte `i / 8`.
    scopes: [u8; SCOPE_BYTES],
    /// Record `k` ends: bit `k % 8` of byte `k / 8`.
    which: [u8; WHICH_BYTES],
    /// A record past `which`: `control_ends` walks the records again.
    over: bool,
}

impl Leavers {
    /// The steps after the owned objects: control ends (when `write`; the
    /// sizing counts them from `ending`), controlled objects leave,
    /// pending triggers drop (shields ended in the first batch).
    fn tail<G: GameStore>(
        &self,
        g: &mut G,
        d: &G::Derived,
        prog: &dyn gx_view::ce::part::Program,
        rows: &mut Rows<'_>,
        ending: &Ending,
        write: bool,
    ) -> Result<(), StepError> {
        if write {
            self.control_ends(g, prog, rows, ending)?;
        }
        self.controlled(g, d, prog, rows, ending)?;
        self.pending(g, rows)
    }

    /// 800.4a, second step, found: the one pass over the `ce` records that
    /// give a leaver control.
    fn ending<G: GameStore>(&self, g: &G, prog: &dyn gx_view::ce::part::Program) -> Ending {
        let f = g.facts();
        let mut e = Ending {
            n: 0,
            scopes: [0; SCOPE_BYTES],
            which: [0; WHICH_BYTES],
            over: false,
        };
        for (k, rec) in f.ce.iter().enumerate() {
            if !word_used(f.ce_free, k)
                || grantees(prog, rec.routine, rec.part, rec.controller(), rec.regs) & self.mask
                    == 0
            {
                continue;
            }
            e.n += 1;
            match e.which.get_mut(k / 8) {
                Some(b) => *b |= 1 << (k % 8),
                None => e.over = true,
            }
            // A scope past the slots is no object a leaver controls.
            let slot = usize::from(ObjRef::from_u32(rec.scope).slot);
            if let Some(b) = e.scopes.get_mut(slot / 8) {
                *b |= 1 << (slot % 8);
            }
        }
        e
    }

    /// 800.4a, second step: every `ce` record giving a leaver control ends.
    fn control_ends<G: GameStore>(
        &self,
        g: &G,
        prog: &dyn gx_view::ce::part::Program,
        rows: &mut Rows<'_>,
        ending: &Ending,
    ) -> Result<(), StepError> {
        let f = g.facts();
        if ending.over {
            for (k, rec) in f.ce.iter().enumerate() {
                if word_used(f.ce_free, k)
                    && grantees(prog, rec.routine, rec.part, rec.controller(), rec.regs) & self.mask
                        != 0
                {
                    rows.push(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
                }
            }
            return Ok(());
        }
        for k in 0..f.ce.len().min(WHICH_BYTES * 8) {
            if in_set(&ending.which, k) {
                rows.push(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
            }
        }
        Ok(())
    }

    /// Whether object `obj` goes back to a seat still in the game when the
    /// `ce` records giving a leaver control end ([`Leavers::control_ends`])
    /// in this same batch: one of them is scoped to it. Only
    /// [`stage_whole`] for a leaver with no own-zone card keeps them in one
    /// batch (the known approximation: a static such as an Aura's is not
    /// walked); otherwise those records ended in the batch before, and this
    /// finds none. One bit test of `ending`'s scopes; a record scoped to the
    /// slot is checked against the object itself.
    fn returns<G: GameStore>(
        &self,
        g: &G,
        prog: &dyn gx_view::ce::part::Program,
        obj: u32,
        ending: &Ending,
    ) -> bool {
        if !in_set(&ending.scopes, usize::from(ObjRef::from_u32(obj).slot)) {
            return false;
        }
        let f = g.facts();
        f.ce.iter().enumerate().any(|(k, rec)| {
            word_used(f.ce_free, k)
                && rec.scope == obj
                && grantees(prog, rec.routine, rec.part, rec.controller(), rec.regs) & self.mask
                    != 0
        })
    }

    /// 800.4a, last step (800.4d): pending triggers a leaver controls are
    /// dropped, and its delayed records end (`DelayedEnd`; 08 "Lifetimes").
    fn pending<G: GameStore>(&self, g: &mut G, rows: &mut Rows<'_>) -> Result<(), StepError> {
        let r = g.regions();
        for (i, p) in r.pending.iter().enumerate() {
            // An "until" return is a one-shot effect, not a trigger (CR 610.3):
            // it is still done after its controller left.
            if word_used(r.pending_free, i)
                && seat_in(self.mask, p.controller & 15)
                && p.flags & gx_state::event::emit::pflag::ONE_SHOT == 0
                && !super::trigger::departed_kept()
            {
                rows.push(
                    Event::new(EventKind::TriggerPut, 0)
                        .with_c(i as u32)
                        .with_cause(gx_state::event::emit::trig_put::DROP),
                )?;
            }
        }
        for (i, d) in r.delayed.iter().enumerate() {
            // An "until" record is not a trigger: its source leaving the
            // game is the event it waits for (CR 610.3, 800.4a), and it ends
            // when that return is done.
            if word_used(r.delayed_free, i)
                && seat_in(self.mask, d.controller)
                && (d.flags & crate::trigger::link::UNTIL == 0
                    // Engine point (CR 610.3): a departure ends the record.
                    || gx_state::mutant::on("leaver-until-record-ends"))
            {
                rows.push(Event::new(EventKind::DelayedEnd, 0).with_c(i as u32))?;
                if d.flags & crate::trigger::link::HELD != 0 {
                    crate::trigger::held::end_rows(r.links, r.links_free, i as u16, |ev| {
                        rows.push(ev)
                    })?;
                }
            }
        }
        Ok(())
    }
}

/// The `GameOver` row once seats `rest` are all that remain (CR 104.2a: the
/// last seat wins; 104.4a: none left is a draw), else none.
pub fn game_over_row(rest: u8) -> Option<Event> {
    (rest.count_ones() <= 1).then(|| Event::new(EventKind::GameOver, 0).with_b(u32::from(rest)))
}

/// Seats `mask` leave the game on their own (a concession, CR 104.3a, or
/// any loss outside the `Sba` pass): their `SeatLeaves` (and the tail-owed
/// bit) as a first event batch through `act`, then at once the 800.4a
/// steps of the seats whose left flag is then set ([`rest`]), with
/// `GameOver` after the last of them when at most one seat remains (104.2a,
/// 104.4a; #423). A `SeatLeaves` a replacement drops ceases nothing: the
/// next batch only clears the bit. Seats already gone are ignored; a game
/// already over or a mask of none writes nothing; and nothing is written
/// while another seat's cast or activation is open: the caller asks again
/// once it closed ([`blocked`] tells this apart, #433). A payment another seat
/// makes in a resolution holds nobody ([`during_payment`]). A leaver's own open
/// one is rolled back first ([`abandon_casts`]). A cleanup's open 514.3a
/// pass is told, so the cleanup checks again after it
/// ([`super::step::departed`], #503). Returns whether a batch was proposed.
pub fn leave<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<bool, StepError> {
    let live = cx.live_mask();
    let mut mask = leavers(mask, cx.seats()) & live;
    if mask == 0 || header_flags(cx) & super::GAME_OVER_FLAG != 0 {
        return Ok(false);
    }
    // Engine point (CR 800.4): wrong, a concession in a multiplayer game ends
    // it: every seat but the active one leaves.
    if cx.seats() > 2 && gx_state::mutant::on("leave-ends-game") {
        mask = live & !(1 << cx.g.regions().turn_plan.active);
    }
    if let Some(h) = passes_on(cx, mask)? {
        return beside(cx, mask, h).map(|()| true);
    }
    if let Some(h) = beside_payment(cx, mask)? {
        return during_payment(cx, mask, h);
    }
    if abandon_casts(cx, mask)? == Abandon::Blocked {
        return Ok(false);
    }
    let keys = super::replace::Keys::before(cx)?;
    super::choose::forget_leavers(cx, mask)?;
    let done = matches!(batch::first(cx, mask)?, Batch::Done(_));
    finish(cx, keys, done).map(|()| true)
}

/// The departure of seats `mask` in the middle of another player's cast or activation, under its
/// mark `h` (CR 800.4g, [`passes_on`]): the cast goes on and asks its controller for another
/// player. A departure the undo log has no room for beside the cast takes the cast back, and
/// the leavers go all the same.
#[cold]
fn beside<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
    h: gx_state::journal::MarkHandle,
) -> Result<(), StepError> {
    let done = matches!(batch::first(cx, mask)?, Batch::Done(_));
    keep_gone(cx, mask, h)?;
    let gone = finish(cx, None, done).and_then(|()| {
        if owed(cx) {
            return Ok(()); // It waits on a choice: `batch::land` does the rest.
        }
        give_back(cx)
    });
    match gone {
        Err(StepError::Stall(_)) => {
            back_to(cx, h)?;
            leave_rest(cx).map(|_| ())
        }
        r => r,
    }
}

/// The departure of seats `mask` while another player makes a payment in a resolution, under its mark `h` (CR 104.3a,
/// 118.12, [`beside_payment`]): the payment goes on, and the rest of the resolution finds them gone. False when the
/// undo log has no room for the departure beside the payment: nothing is written then, and the departure waits until
/// the payment is made, since a payment that must be made is not taken back for it.
#[cold]
fn during_payment<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
    h: gx_state::journal::MarkHandle,
) -> Result<bool, StepError> {
    use gx_state::event::emit::{close_mark_logged, open_mark_logged};
    let Ok(own) = open_mark_logged::<J, L, G>(cx.g, cx.log) else {
        return Ok(false);
    };
    let keys = super::replace::Keys::before(cx)?;
    let gone = batch::first(cx, mask).and_then(|b| {
        finish(cx, keys, matches!(b, Batch::Done(_)))?;
        if !owed(cx) {
            give_back(cx)?;
        }
        keep_gone(cx, mask, h)
    });
    match gone {
        Err(StepError::Stall(_)) => {
            crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, own)?;
            Ok(false)
        }
        r => {
            r?;
            close_mark_logged::<J, L, G>(cx.g, cx.log, own)
                .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
            Ok(true)
        }
    }
}

/// After a departure in the middle of a cast, before its next question: a permanent that a leaver had taken is
/// its player's again (CR 800.4a, 613.1b), and a card exiled until a leaver's permanent left is back (CR 610.3).
/// What was picked for a payment and left is picked no more.
/// Outside of a cast both are done before the next priority.
#[cold]
fn give_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    // Engine point (CR 800.4a): wrong, only once the cast is over.
    if !gx_state::mutant::on("departed-control-lasts-through-the-cast") {
        super::follow::sync(cx)?;
    }
    let _ = give_back_exiled(cx)?;
    super::activate::several::departed(cx)
}

/// The cards exiled until a leaver's permanent left are back (CR 610.3): a one-shot effect right
/// after the departure, so before the next question, which may be asked with nobody holding
/// priority (another player's choice as a spell resolves). Not while a replacement choice waits.
#[cold]
fn give_back_exiled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    // Engine point (CR 610.3): wrong, only before the next priority.
    if gx_state::mutant::on("departed-exile-lasts-through-the-cast") {
        return Ok(false);
    }
    let mut back = false;
    while cx.top().is_none_or(|t| t.kind != super::FrameKind::Replace)
        && super::trigger::until_returns(cx)?
    {
        back = true;
    }
    Ok(back)
}

/// The seats a departure of seats `mask` makes leave, of `n` (CR 104.3a).
fn leavers(mask: u8, n: usize) -> u8 {
    // Engine point (CR 104.3a): wrong, the seat after each conceding seat leaves.
    if gx_state::mutant::on("concession-next-seat-leaves") {
        let n = n.clamp(1, 8) as u32;
        return ((mask << 1) | (mask >> (n - 1))) & (((1u16 << n) - 1) as u8);
    }
    mask
}

/// The departure a host left owed by running the lose-the-game op outside
/// a frame while a decision is pending (the scenario runner's `op`; in a
/// game the op runs inside a resolution and `control::step` lands the rest,
/// [`leave_rest`]): the rest at once, then the pending decision withdrawn,
/// as after a concession. Returns whether anything was owed.
pub fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    if !owed(cx) {
        return Ok(false);
    }
    let keys = super::replace::Keys::before(cx)?;
    finish(cx, keys, true).map(|()| true)
}

/// After a departure's first batch (`done`: it did not wait on a choice):
/// the rest at once ([`rest`]), every pending decision withdrawn, a
/// cleanup's open 514.3a pass told (#503), a left seat's mana ability on
/// top popped.
fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    keys: Option<super::replace::Keys>,
    done: bool,
) -> Result<(), StepError> {
    if done {
        rest(cx)?;
        // Engine point (CR 800.4j): wrong, the active seat's departure ends
        // the turn (the mark an "end the turn" effect sets, CR 725.1).
        if gx_state::mutant::on("active-leave-ends-turn") {
            end_turn_if_active_left(cx)?;
        }
    }
    withdraw(cx, keys.as_ref())?;
    super::step::departed(cx)?;
    if done {
        drop_mana_abilities(cx)?;
    }
    // A state-based check that asks reads again what it was asking about; what came back with the
    // departure is here before that (CR 610.3, 800.4a).
    if done && !owed(cx) && header_flags(cx) & super::GAME_OVER_FLAG == 0 {
        let back = give_back_exiled(cx)?;
        // A choice already on the table reads its list again when something came back (CR 610.3,
        // 800.4a): picks already made stay on objects that are still there. A pick within a set
        // register holds its list, so it reads it again also when only control effects ended (CR
        // 800.4a). Engine point (CR 800.4a): wrong, only an exile that ended makes it do so.
        if let Some(t) = cx.top().filter(|t| t.kind == super::FrameKind::Choose)
            && (back
                || super::choose::set::is_open(cx, t)
                    && !gx_state::mutant::on("open-list-waits-for-an-exile-return"))
        {
            super::choose::mixed::again(cx, t)?;
        }
    }
    Ok(())
}

/// The wrong branch of `active-leave-ends-turn` (CR 800.4j): when the active
/// seat has left, the pending end-turn mark is set for it.
fn end_turn_if_active_left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let a = cx.g.regions().turn_plan.active;
    if cx.live_mask() & (1 << a) != 0 {
        return Ok(());
    }
    let b = cx.batch()?;
    let ev = Event::new(EventKind::SkipNext, b)
        .with_seat(a)
        .with_c(u32::from(super::turn_end::END_TURN));
    cx.emit_with(&ev, &[])?;
    Ok(())
}
