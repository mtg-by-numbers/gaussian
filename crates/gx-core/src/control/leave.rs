//! `gx-core::control::leave`: a seat leaving the game (13 "Leave", CR
//! 800.4a), the departure part of the `Game` frame's module
//! (`control::game` re-exports [`stage_leave`], [`leave`] and
//! [`game_over_row`]).
//!
//! Design: [13-multiplayer.md](../../../../docs/hld/13-multiplayer.md) "Leave";
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//! Rules: [800](../../../../docs/rules/800-multiplayer.md).
//!
//! A departure is CR 800.4a's steps in rule order: owned objects cease to
//! exist, control effects giving a leaver control end, what a leaver still
//! controls is exiled, its pending triggers are dropped. It is one event
//! batch when it fits the staged rows (S/2). A late four-seat departure can
//! need more (a leaver's 100-card deck and its tokens, about 400 rows
//! against 320), so it is split across batches in that same fixed order
//! (13 "Split departure"):
//!
//! 1. The first batch holds `SeatLeaves`, every owned object outside the
//!    leavers' own libraries, hands and graveyards, and as many of their
//!    own-zone cards as fit with a row kept for `GameOver`.
//! 2. Each next batch ([`rest`]) holds more of those cards; the batch
//!    that ceases the last of them also holds the rest of the steps (control
//!    ends, controlled objects exiled, pending triggers dropped).
//!
//! CR 800.4a's "then" is a batch boundary when it matters (B-F1): when a
//! batch ends a leaver's control effects (`CeEnd`) or ceases a leaver's
//! object (an Aura's static) while a leaver controls (layer 2) a permanent
//! it does not own, that batch stops after the `CeEnd` rows; the next reads
//! `chars` again and exiles only what a leaver still controls, then drops
//! its triggers (its shields ended in the first batch, #427). [`leave`],
//! the `Sba` pass and the SBA hook propose that next batch as soon as the
//! first finishes, whatever the leaver owns (#499). A departure with no
//! such permanent is one batch, as before. `GameOver` follows the departure's last batch (CR 104.2a;
//! REVIEW-485 F2, #500).
//!
//! The first batch of a split departure sets the seat header's tail-owed
//! bit (`TailOwed` 1) and its last clears it (`TailOwed` 0), so the owed
//! rest is one header read ([`owed`]), whoever staged the first batch: a
//! concession, the `Sba` pass or the lose-the-game op (#584).
//!
//! A loss the `Sba` pass finds (CR 704.5a to 704.5c, 704.6c) puts only
//! `SeatLeaves` in the pass's batch; the departure is staged on the frame's
//! next entry, from the seats whose left flag is then set ([`tail_batch`]),
//! so a `SeatLeaves` a replacement drops ceases nothing and ends nothing.
//!
//! Each batch is atomic. [`leave`] and the `Sba` pass run the next batches
//! at once; `control::step`'s loop runs any still owed ([`leave_rest`])
//! before its game-over check and before any decision, so the whole
//! departure lands in one transition, under the caller's one undo mark, and
//! a game-ending one finishes before `GameOver`. The owed rest is found from
//! the store, never a scan: the header's flags byte.

use gx_state::event::{Event, EventKind, emit::leave_cause};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Ctx, GameStore, StepError};

mod batch;
mod designations;
mod grantees;
mod shields;
mod withdraw;

use batch::{Batch, batch, header_flags, push_leaves, rest, tail_state};
pub use batch::{leave_rest, owed, tail_batch};
use grantees::grantees;
pub use shields::{shield_ends, stage_shield_ends};
pub use withdraw::WITHDRAWN;
use withdraw::{abandon_casts, drop_mana_abilities, withdraw};

/// The rows of one departure batch, staged into a caller's buffer: the
/// caller proposes them as one event batch through `act`, alone or after
/// rows of its own (the `Sba` pass, `LOSE_GAME`). A counting `Rows` writes
/// nothing and only counts (the split's sizing pass).
struct Rows<'o> {
    out: &'o mut [Event],
    n: usize,
    count_only: bool,
}

impl Rows<'_> {
    fn push(&mut self, ev: Event) -> Result<(), StepError> {
        let n = self.n;
        if !self.count_only {
            let row = self.out.get_mut(n).ok_or(StepError::Stall(full(n)))?;
            *row = ev;
        }
        self.n += 1;
        Ok(())
    }

    /// Rows left before the buffer is full.
    fn room(&self) -> usize {
        self.out.len().saturating_sub(self.n)
    }
}

fn full(n: usize) -> gx_state::journal::CapacityExceeded {
    gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::Record,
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

/// Whether zone `z` is one of seat `s`'s own zones (library, hand, graveyard).
fn own_zone(z: u8, s: u8) -> bool {
    let s = usize::from(s);
    z == zone::library(s) || z == zone::hand(s) || z == zone::graveyard(s)
}

/// Stages the rows of seats `mask` leaving the game (13 "Leave", CR
/// 800.4a's steps in rule order): `SeatLeaves`; every object a leaver owns
/// ceases to exist, from any zone, the stack included (`ZoneMove` cause
/// `Cease`); every `ce` record that gives a leaver control ends (`CeEnd`);
/// every object a leaver still controls but does not own is exiled (cause
/// `Leave`), or ceases to exist when it is not a card (a token or a copy on
/// the stack); every pending trigger a leaver controls is dropped
/// (`TriggerPut` drop, 800.4d). Slots in `skip` (moved by rows the caller
/// staged before) are left alone. Returns the rows written into `out`.
///
/// When the whole departure does not fit `out` (one row kept for the
/// caller's `GameOver`), this is the first batch of a split departure
/// (module doc): the rows after the leavers' own-zone cards wait for
/// [`leave_rest`].
///
/// An object counts as still controlled when its layer-2 controller is a
/// leaver once the leavers' control effects have ended (800.4a's "then"):
/// a departure that ends any, or ceases a leaver's object, while a leaver
/// controls another's permanent is two batches (module doc), the second
/// read after a `chars` pull. This form splits there only when a leaver
/// owns an own-zone card: with none the departure stays one batch, and a
/// `ce` record scoped to the object stands in ([`Leavers::returns`], the
/// known approximation; no engine path takes it: the lose-the-game op
/// stages through [`stage_first`]).
pub fn stage_leave<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    mask: u8,
    skip: &[u8],
    out: &mut [Event],
) -> Result<usize, StepError> {
    stage(
        g,
        d,
        pcx,
        Leavers { mask, skip },
        out,
        false,
        leave_cause::CONCEDE,
    )
    .map(|(n, _)| n)
}

/// [`stage_leave`] for the lose-the-game op (CR 104.3, 800.4a; #584): the
/// first batch of the departure, split at 800.4a's "then" whatever the
/// leaver owns, as a concession's. Returns the rows written and whether
/// they hold the whole departure: the caller stages `GameOver` only then;
/// otherwise the batch sets the tail-owed bit and `control::step` runs the
/// rest ([`leave_rest`]) once the op's batch is done.
pub fn stage_first<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    mask: u8,
    out: &mut [Event],
) -> Result<(usize, bool), StepError> {
    stage(
        g,
        d,
        pcx,
        Leavers { mask, skip: &[] },
        out,
        true,
        leave_cause::LOSE,
    )
}

/// `SeatLeaves` (one row per seat, ascending, with `cause`) and [`stage_steps`]
/// for `lv` into `out`: the rows written and whether they hold the whole
/// departure.
fn stage<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    lv: Leavers<'_>,
    out: &mut [Event],
    next: bool,
    cause: u8,
) -> Result<(usize, bool), StepError> {
    let mut rows = Rows {
        out,
        n: 0,
        count_only: false,
    };
    push_leaves(&mut rows, lv.mask, cause)?;
    let all = stage_steps(g, d, pcx, lv, &mut rows, next)?;
    Ok((rows.n, all))
}

/// The 800.4a steps after `SeatLeaves` for `lv`: owned objects outside the
/// leavers' own zones, then own-zone cards while they fit, then (only when
/// every one fitted and no "then" boundary is owed) the rest of the steps.
/// Returns whether it staged all, of every departure: a batch that leaves a
/// rest stages `TailOwed` 1 when the bit is clear, and the batch that ends
/// the last owed departure stages `TailOwed` 0. `next` says the "then"
/// splits whatever the leavers own; without it a leaver must own an
/// own-zone card ([`stage_leave`]).
fn stage_steps<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    lv: Leavers<'_>,
    rows: &mut Rows<'_>,
    next: bool,
) -> Result<bool, StepError> {
    pcx.pull(&*g, d, gx_view::derive::ViewId::Chars)
        .map_err(super::derive_error)?;
    designations::handover(g, &lv, rows)?;
    // 800.4a, 615.1, 400.7: shields on a leaver or its objects end in the
    // first batch, before they cease (07 "Shield lifetime", #427).
    shield_ends(g, Some(lv.mask), |ev| rows.push(ev))?;
    let before = rows.n;
    lv.owned(g, rows, Place::Shared, usize::MAX)?;
    let shared = rows.n - before;
    let mut count = Rows {
        out: &mut [],
        n: 0,
        count_only: true,
    };
    lv.owned(g, &mut count, Place::Own, usize::MAX)?;
    let own = count.n;
    lv.control_ends(g, pcx.prog, &mut count)?;
    let ends = count.n - own;
    lv.tail(g, d, pcx.prog, &mut count)?;
    let tail = count.n - own - ends;
    // 800.4a's "then": when this batch ends a leaver's control effects or
    // ceases its objects (an Aura's static among them) while a leaver
    // controls another's permanent, what it still controls is read after
    // they ended, in the next batch (B-F1, #499).
    let split = (own > 0 || next) && (ends > 0 || shared > 0) && lv.holds(g, d);
    // The tail-owed bit, and the left mask: a seat outside `lv` that left
    // may owe a tail this batch does not end.
    let (owed, left) = tail_state(g);
    let last = owed && left & !lv.mask == 0;
    // One row stays free for the caller's `GameOver` (104.2a).
    let room = rows.room().saturating_sub(1);
    if !split && own + tail + usize::from(last) <= room {
        lv.owned(g, rows, Place::Own, usize::MAX)?;
        lv.tail(g, d, pcx.prog, rows)?;
        if last {
            rows.push(tail_owed(false))?;
        }
        return Ok(!owed || last);
    }
    // The rest is found from the bit, so nothing is held back (#584). A
    // tail that never fits one batch beside its `TailOwed` and `GameOver`,
    // or a first batch with no room for its control ends and its bit, is a
    // counted capacity stall, never a dropped step.
    let ends = if split { ends } else { 0 };
    let mark = usize::from(!owed);
    if tail + 2 > rows.out.len() || ends + mark > room {
        return Err(StepError::Stall(full(rows.n + own + tail)));
    }
    lv.owned(g, rows, Place::Own, (room - ends - mark).min(own))?;
    if split {
        lv.control_ends(g, pcx.prog, rows)?;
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

/// The leaving seats and the slots the caller's rows already move.
#[derive(Clone, Copy)]
struct Leavers<'s> {
    mask: u8,
    skip: &'s [u8],
}

fn obj_u32(i: usize, incarnation: u16) -> u32 {
    ObjRef {
        slot: i as u16,
        incarnation,
    }
    .to_u32()
}

/// Whether slot `s` is an ability on the stack (`PushAbility` gave it a
/// source; a spell has none).
fn ability(s: &gx_state::store::d01_store_identity_zones::Slot) -> bool {
    s.stack_source != 0
}

fn word_used(free: &[u32], i: usize) -> bool {
    free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0)
}

impl Leavers<'_> {
    fn here(&self, s: &gx_state::store::d01_store_identity_zones::Slot, i: usize) -> bool {
        s.zone != zone::NONE && !in_set(self.skip, i)
    }

    /// 800.4a, first step: every object a leaver owns ceases to exist; at
    /// most `limit` rows, in `place`.
    fn owned<G: GameStore>(
        &self,
        g: &G,
        rows: &mut Rows<'_>,
        place: Place,
        limit: usize,
    ) -> Result<(), StepError> {
        let f = g.facts();
        let gone = pack_dest(zone::NONE, Pos::Top);
        let mut left = limit;
        for (i, s) in f.slots.iter().enumerate() {
            if left == 0 {
                break;
            }
            let at = if own_zone(s.zone, s.owner()) {
                Place::Own
            } else {
                Place::Shared
            };
            // An ability on the stack has no owner (CR 113.8): it is not
            // here; [`Leavers::controlled`] takes the leavers' (F3).
            if self.here(s, i) && !ability(s) && seat_in(self.mask, s.owner()) && at == place {
                rows.push(Event::zone_move(
                    0,
                    obj_u32(i, s.incarnation),
                    gone,
                    Cause::Cease,
                ))?;
                left -= 1;
            }
        }
        Ok(())
    }

    /// Whether a leaver controls (layer 2) a permanent or spell it does not
    /// own: the only departure that can need 800.4a's second batch. One
    /// pass over the slots, on a departure only.
    fn holds<G: GameStore>(&self, g: &G, d: &G::Derived) -> bool {
        use gx_view::derive::Buffer;
        let v = d.view();
        g.facts().slots.iter().enumerate().any(|(i, s)| {
            self.here(s, i)
                && !ability(s)
                && !seat_in(self.mask, s.owner())
                && seat_in(
                    self.mask,
                    gx_view::chars::get(&v, i).map_or(s.controller(), |e| e.controller()),
                )
        })
    }

    /// The steps after the owned objects: control ends, controlled objects
    /// leave, pending triggers drop (shields ended in the first batch).
    fn tail<G: GameStore>(
        &self,
        g: &mut G,
        d: &G::Derived,
        prog: &dyn gx_view::ce::part::Program,
        rows: &mut Rows<'_>,
    ) -> Result<(), StepError> {
        self.control_ends(g, prog, rows)?;
        self.controlled(g, d, prog, rows)?;
        self.pending(g, rows)
    }

    /// 800.4a, second step: every `ce` record giving a leaver control ends.
    fn control_ends<G: GameStore>(
        &self,
        g: &G,
        prog: &dyn gx_view::ce::part::Program,
        rows: &mut Rows<'_>,
    ) -> Result<(), StepError> {
        let f = g.facts();
        for (k, rec) in f.ce.iter().enumerate() {
            if word_used(f.ce_free, k)
                && grantees(prog, rec.routine, rec.part, rec.controller(), rec.regs) & self.mask
                    != 0
            {
                rows.push(Event::new(EventKind::CeEnd, 0).with_c(k as u32))?;
            }
        }
        Ok(())
    }

    /// 800.4a, third step: what a leaver still controls is exiled, or
    /// ceases to exist when it is a token or copy on the stack. "Still
    /// controls" is the layer-2 controller, read (`chars`) after the
    /// leaver's control effects ended in an earlier batch when there were
    /// any ([`stage_steps`]). A leaver's ability leaves by `PopStack`
    /// (cause `Cease`), which releases its LKI rows and its state-trigger
    /// mark (D17, CR 603.8; B-F13).
    fn controlled<G: GameStore>(
        &self,
        g: &G,
        d: &G::Derived,
        prog: &dyn gx_view::ce::part::Program,
        rows: &mut Rows<'_>,
    ) -> Result<(), StepError> {
        use gx_view::derive::Buffer;
        let f = g.facts();
        let v = d.view();
        let exile = pack_dest(zone::exile(f.n), Pos::Top);
        let gone = pack_dest(zone::NONE, Pos::Top);
        for (i, s) in f.slots.iter().enumerate() {
            if !self.here(s, i) {
                continue;
            }
            // An ability a leaver controls ceases to exist (800.4a; no
            // owner, CR 113.8); another seat's stays (F3).
            if ability(s) {
                if seat_in(self.mask, s.controller()) {
                    rows.push(
                        Event::new(EventKind::PopStack, 0)
                            .with_a(obj_u32(i, s.incarnation))
                            .with_cause(Cause::Cease as u8),
                    )?;
                }
                continue;
            }
            if seat_in(self.mask, s.owner()) {
                continue;
            }
            let ctl = gx_view::chars::get(&v, i).map_or(s.controller(), |e| e.controller());
            let obj = obj_u32(i, s.incarnation);
            if !seat_in(self.mask, ctl) || self.returns(g, prog, obj) {
                continue;
            }
            let not_card = s.zone == zone::stack(f.n)
                && s.status & (zone::status::TOKEN | zone::status::COPY) != 0;
            let (to, cause) = if not_card {
                (gone, Cause::Cease)
            } else {
                (exile, Cause::Leave)
            };
            rows.push(Event::zone_move(0, obj, to, cause))?;
        }
        Ok(())
    }

    /// Whether object `obj` goes back to a seat still in the game when the
    /// `ce` records giving a leaver control end ([`Leavers::control_ends`])
    /// in this same batch: one of them is scoped to it. Only
    /// [`stage_leave`] for a leaver with no own-zone card keeps them in one
    /// batch (the known approximation: a static such as an Aura's is not
    /// walked); otherwise those records ended in the batch before, and this
    /// finds none. One pass over the records, for an object a leaver
    /// controls.
    fn returns<G: GameStore>(
        &self,
        g: &G,
        prog: &dyn gx_view::ce::part::Program,
        obj: u32,
    ) -> bool {
        let f = g.facts();
        f.ce.iter().enumerate().any(|(k, rec)| {
            word_used(f.ce_free, k)
                && rec.scope == obj
                && grantees(prog, rec.routine, rec.part, rec.controller(), rec.regs) & self.mask
                    != 0
        })
    }

    /// 800.4a, last step (800.4d): pending triggers a leaver controls are
    /// dropped, and its delayed records end (`DelayedEnd`; 08 "Lifetimes",
    /// REVIEW-main-c078104 F27 (b)).
    fn pending<G: GameStore>(&self, g: &mut G, rows: &mut Rows<'_>) -> Result<(), StepError> {
        let r = g.regions();
        for (i, p) in r.pending.iter().enumerate() {
            if word_used(r.pending_free, i) && seat_in(self.mask, p.controller & 15) {
                rows.push(
                    Event::new(EventKind::TriggerPut, 0)
                        .with_c(i as u32)
                        .with_cause(gx_state::event::emit::trig_put::DROP),
                )?;
            }
        }
        for (i, d) in r.delayed.iter().enumerate() {
            if word_used(r.delayed_free, i) && seat_in(self.mask, d.controller) {
                rows.push(Event::new(EventKind::DelayedEnd, 0).with_c(i as u32))?;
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
/// any loss outside the `Sba` pass): `SeatLeaves` and the 800.4a steps,
/// with `GameOver` after the last of them when at most one seat remains
/// (104.2a, 104.4a), as one event batch through `act`, then the rest of a
/// split departure at once ([`rest`]). Seats already gone are ignored; a
/// game already over or a mask of none writes nothing. A cleanup's open
/// 514.3a pass is told, so the cleanup checks again after it
/// ([`super::step::departed`], #503). Returns whether a batch was proposed.
pub fn leave<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<bool, StepError> {
    let live = cx.live_mask();
    let mask = mask & live;
    if mask == 0 || header_flags(cx) & super::GAME_OVER_FLAG != 0 {
        return Ok(false);
    }
    abandon_casts(cx)?;
    let mut keys = super::replace::Keys::before(cx)?;
    if let Batch::Done(_) = batch(
        cx,
        Leavers { mask, skip: &[] },
        Some((mask, leave_cause::CONCEDE)),
        live & !mask,
    )? {
        rest(cx)?;
        withdraw(cx, keys.as_mut())?;
        super::step::departed(cx)?;
        return drop_mana_abilities(cx).map(|()| true);
    }
    withdraw(cx, keys.as_mut())?;
    // A cleanup's open 514.3a pass checks again after it (#503).
    super::step::departed(cx).map(|()| true)
}
