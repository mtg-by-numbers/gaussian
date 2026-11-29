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
//! 2. Each next batch ([`leave_rest`]) holds more of those cards; the batch
//!    that ceases the last of them also holds the rest of the steps (control
//!    ends, controlled objects exiled, pending triggers dropped).
//!
//! CR 800.4a's "then" is a batch boundary when it matters (B-F1): when a
//! batch ends a leaver's control effects (`CeEnd`) or ceases a leaver's
//! object (an Aura's static) while a leaver controls (layer 2) a permanent
//! it does not own, that batch holds one own-zone card back and stops after
//! the `CeEnd` rows; the next ([`leave_rest`], found from that card) reads
//! `chars` again and exiles only what a leaver still controls, then drops
//! its triggers and ends its shields. A departure with no such permanent is
//! one batch, as before.
//!
//! A loss the `Sba` pass finds (CR 704.5a to 704.5c, 704.6c) puts only
//! `SeatLeaves` in the pass's batch; the departure is staged on the frame's
//! next entry, from the seats whose left flag is then set ([`tail_batch`]),
//! so a `SeatLeaves` a replacement drops ceases nothing and ends nothing.
//!
//! Each batch is atomic. [`leave`] and the `Sba` pass run the next batches
//! at once, and the `Priority` frame's SBA hook runs any still owed before a
//! seat gets priority, so the whole departure lands in one transition, under
//! the caller's one undo mark. The owed rest is found from the store, never
//! a scan: a left seat with a card in its own library, hand or graveyard
//! (three zone-header lengths per left seat; none while no seat has left).

use core::mem::offset_of;

use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Ctx, FrameKind, GameStore, StepError};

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

/// The seats a `ce` record's layer-2 parts give control to (CR 613.1b):
/// a part's seat operand, its `regs` seat, or the effect's controller. The
/// record's parts run from its first part to the routine's last (06).
fn grantees(
    prog: &dyn gx_view::ce::part::Program,
    routine: u16,
    part: u8,
    ctl: u8,
    regs: [i16; 3],
) -> u8 {
    use gx_view::ce::part::{Op, Part};
    (0..8u8)
        .map_while(|i| prog.part(routine, part.wrapping_add(i)))
        .filter(|p| p.op == Op::Control)
        .fold(0u8, |m, p| {
            let seat = match (p.from_regs, p.arg) {
                (true, _) => regs[0] as u8,
                (false, Part::EFFECT_CONTROLLER) => ctl,
                (false, a) => a as u8,
            };
            m | 1u8.checked_shl(u32::from(seat)).unwrap_or(0)
        })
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
/// read after a `chars` pull. With no own-zone card to hold back it stays
/// one batch, and a `ce` record scoped to the object stands in
/// ([`Leavers::returns`], the known approximation).
pub fn stage_leave<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    mask: u8,
    skip: &[u8],
    out: &mut [Event],
) -> Result<usize, StepError> {
    let mut rows = Rows {
        out,
        n: 0,
        count_only: false,
    };
    rows.push(Event::new(EventKind::SeatLeaves, 0).with_b(u32::from(mask)))?;
    stage_steps(g, d, pcx, Leavers { mask, skip }, &mut rows)?;
    Ok(rows.n)
}

/// The 800.4a steps after `SeatLeaves` for `lv`: owned objects outside the
/// leavers' own zones, then own-zone cards while they fit, then (only when
/// every one fitted) the rest of the steps. Returns whether it staged all.
fn stage_steps<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    lv: Leavers<'_>,
    rows: &mut Rows<'_>,
) -> Result<bool, StepError> {
    pcx.pull(&*g, d, gx_view::derive::ViewId::Chars)
        .map_err(super::derive_error)?;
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
    // they ended, in the next batch (B-F1).
    let split = own > 0 && (ends > 0 || shared > 0) && lv.holds(g, d);
    // One row stays free for the caller's `GameOver` (104.2a).
    let room = rows.room().saturating_sub(1);
    if !split && own + tail <= room {
        lv.owned(g, rows, Place::Own, usize::MAX)?;
        lv.tail(g, d, pcx.prog, rows)?;
        return Ok(true);
    }
    // The owed rest is read from the own zones ([`owed`]), so one own-zone
    // card always waits for the batch that holds the tail: ceasing them all
    // here would leave nothing that says the tail is owed (REVIEW F4). With
    // no own-zone card to hold back, or a tail that never fits one batch,
    // the departure is a counted capacity stall, never a dropped step.
    if own == 0 || tail >= rows.out.len().saturating_sub(1) || (split && ends > room) {
        return Err(StepError::Stall(full(rows.n + own + tail)));
    }
    let ends = if split { ends } else { 0 };
    lv.owned(g, rows, Place::Own, (room - ends).min(own - 1))?;
    if split {
        lv.control_ends(g, pcx.prog, rows)?;
    }
    Ok(false)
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
    /// leave, pending triggers drop.
    fn tail<G: GameStore>(
        &self,
        g: &mut G,
        d: &G::Derived,
        prog: &dyn gx_view::ce::part::Program,
        rows: &mut Rows<'_>,
    ) -> Result<(), StepError> {
        self.control_ends(g, prog, rows)?;
        self.controlled(g, d, prog, rows)?;
        self.pending(g, rows)?;
        // 800.4a, 615.1: a shield whose source or recipient a leaver owns,
        // or whose recipient is a leaver, ends (07 "Shield lifetime").
        shield_ends(g, Some(self.mask), |ev| rows.push(ev))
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
    /// in this same batch: one of them is scoped to it. Only a departure
    /// with no own-zone card to hold back keeps them in one batch (the
    /// known approximation: a static such as an Aura's is not walked);
    /// otherwise those records ended in the batch before, and this finds
    /// none. One pass over the records, for an object a leaver controls.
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

/// Calls `push` with one `ShieldEnd` per prevention shield in use (CR 514.2,
/// 615.1; 07 "Shield lifetime"): every one at cleanup (`leavers` none; a
/// shield made by a resolving effect lasts until end of turn, and nothing
/// makes a static one yet), or, for seats `leavers` leaving (800.4a), those
/// whose recipient is a leaver or whose source or recipient a leaver owns.
/// Cost: the free mask's words while the pool is empty (one compare each),
/// else one pass over the S/16 rows.
pub fn shield_ends<G: GameStore>(
    g: &G,
    leavers: Option<u8>,
    mut push: impl FnMut(Event) -> Result<(), StepError>,
) -> Result<(), StepError> {
    let f = g.facts();
    if super::step::none_used(f.shields_free, f.shields.len()) {
        return Ok(());
    }
    let owner = |v: u32| {
        gx_state::store::resolve(f.slots, ObjRef::from_u32(v))
            .and_then(|si| f.slots.get(usize::from(si)))
            .map(|s| s.owner())
    };
    for (k, sh) in f.shields.iter().enumerate() {
        if !word_used(f.shields_free, k) {
            continue;
        }
        let ends = leavers.is_none_or(|m| {
            let seat = (sh.recipient < crate::exec::SEAT_LIMIT).then_some(sh.recipient as u8);
            [seat, owner(sh.recipient), owner(sh.source)]
                .into_iter()
                .flatten()
                .any(|s| seat_in(m, s))
        });
        if ends {
            push(Event::new(EventKind::ShieldEnd, 0).with_c(k as u32))?;
        }
    }
    Ok(())
}

/// [`shield_ends`] at cleanup (CR 514.2), staged into `env.staged` from row
/// `from`; returns the next free row.
pub fn stage_shield_ends<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
) -> Result<usize, StepError> {
    let mut rows = Rows {
        out: cx.env.staged.get_mut(from..).unwrap_or(&mut []),
        n: 0,
        count_only: false,
    };
    shield_ends(&*cx.g, None, |ev| rows.push(ev))?;
    Ok(from + rows.n)
}

/// The `GameOver` row once seats `rest` are all that remain (CR 104.2a: the
/// last seat wins; 104.4a: none left is a draw), else none.
pub fn game_over_row(rest: u8) -> Option<Event> {
    (rest.count_ones() <= 1).then(|| Event::new(EventKind::GameOver, 0).with_b(u32::from(rest)))
}

/// The header's `flags` byte.
fn header_flags<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> u8 {
    let r = cx.g.regions();
    r.seat_fields
        .get(offset_of!(
            gx_state::store::d13_multiplayer::SeatHeader,
            flags
        ))
        .copied()
        .unwrap_or(0)
}

/// Seats `mask` leave the game on their own (a concession, CR 104.3a, or
/// any loss outside the `Sba` pass): [`stage_leave`]'s rows, then
/// `GameOver` when at most one seat remains (104.2a, 104.4a), as one event
/// batch through `act`, then the rest of a split departure ([`leave_rest`]).
/// Seats already gone are ignored; a game already over or a mask of none
/// writes nothing. Returns whether a batch was proposed.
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
    let keys = super::replace::Keys::before(cx)?;
    let env = &mut *cx.env;
    let mut n = stage_leave(cx.g, cx.d, &mut env.derive, mask, &[], env.staged)?;
    if let Some(ev) = game_over_row(live & !mask) {
        *env.staged.get_mut(n).ok_or(StepError::Stall(full(n)))? = ev;
        n += 1;
    }
    let rows = env.staged.get(..n).ok_or(StepError::Derive)?;
    match crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[]) {
        Ok(crate::act::Acted::Done { .. }) => {
            while leave_rest(cx)? {}
            withdraw(cx, &keys)?;
            drop_mana_abilities(cx)?;
            Ok(true)
        }
        Ok(_) => withdraw(cx, &keys).map(|()| true),
        Err(e) => Err(super::game::act_error(e)),
    }
}

/// CR 605.3b, 800.4a (#375): a mana ability with no cost part past mana and
/// `{T}` pays under no undo mark, so [`abandon_casts`] cannot roll it back.
/// Once the departure and the withdrawal ran (a `Replace` frame its effect
/// waited in was rebuilt without the left seat's rows and finished), each
/// such `Activate` frame of a left seat on top is popped, so its effect never
/// runs for a seat that left. One top-frame read on a departure only; an
/// activation still under another seat's open choice is not reached (Not
/// done in the w9-step-leave handoff).
fn drop_mana_abilities<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    use gx_state::store::d05_cast_resolve::CastFrame;
    let (flags_at, seat_at) = (offset_of!(CastFrame, flags), offset_of!(CastFrame, seat));
    for _ in 0..=u8::MAX {
        let Some(f) = cx.top().filter(|f| f.kind == FrameKind::Activate) else {
            break;
        };
        let fl = cx.read(f.at as usize + flags_at, 1) as u8;
        let seat = cx.read(f.at as usize + seat_at, 1) as u8;
        if super::activate::flag::marked(fl) || seat_in(cx.live_mask(), seat) {
            break;
        }
        cx.pop()?;
    }
    Ok(())
}

/// `ChoiceMade`'s code for a decision withdrawn because its answerer left
/// the game: no action of any legal list.
pub const WITHDRAWN: u32 = u32::MAX;

/// CR 104.3a, 800.4a, 117.5: after a departure every pending decision is
/// withdrawn, whoever its answerer (one `ChoiceMade` with [`WITHDRAWN`],
/// the frame unchanged, and the cached legal list retired), so its posing
/// frame runs again and re-reads the store (13 "Leave", one row per
/// decision kind): `Priority` clears its loop-done flag and runs CR 117.5's
/// loop before priority is given (to the same holder, when it is still in
/// the game); `Choose` skips a left seat (its APNAP turn passes); the `Sba`
/// pass re-finds its legend and commander choices without the left seats'
/// objects; the top `Replace` frame is rebuilt ([`super::replace::rebuilt`]:
/// the rows that cannot happen any more drop, the rest keep their applied
/// sets in the new entry numbers through `keys`, and the next choice goes
/// to its decider now); `TriggerOrder` drops a left seat's rows (800.4d)
/// and, at a target stage, goes back to ordering, since the ability ceased
/// with its controller; the declarations find nothing of a left seat's to
/// declare; `Mulligan` passes to the next live seat. One header read when
/// no decision is pending. A cast's or activation's decisions never reach
/// here: the frame was rolled back first ([`abandon_casts`]). A `Replace`
/// frame that is not the top one (a departure batch that waits on a choice
/// of its own) is left for its turn, never popped from under another.
fn withdraw<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    keys: &super::replace::Keys,
) -> Result<(), StepError> {
    let Some(d) = cx.decision()? else {
        return Ok(());
    };
    let left = !seat_in(cx.live_mask(), d.answerer);
    cx.answer(d.frame, WITHDRAWN)?;
    crate::legal::clear_tag(cx.env.legal_tag);
    let top = cx.top().is_some_and(|t| t.at == d.frame);
    match cx.frame(d.frame) {
        Some(f) if f.kind == FrameKind::TriggerOrder && left => super::trigger::withdrawn(cx, f),
        Some(f) if f.kind == FrameKind::Replace && top => super::replace::rebuilt(cx, f, keys),
        _ => Ok(()),
    }
}

/// CR 104.3a, 800.4a, 601.2, 602.2, 734.1: a cast or a stack ability's
/// activation that any seat is still making is rolled back to its mark
/// before the departure (the card back where it was, every payment undone;
/// the caster keeps priority), so the departure is never inside a mark a
/// later rollback would undo: not the leaver's own, nor another seat's
/// whose payment or target check the departure makes fail. A leaver's card
/// then ceases from its zone. The outermost such frame's mark is taken.
/// Nothing is read while no mark is open; otherwise one walk of the control
/// stack, on a departure only.
fn abandon_casts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    use gx_state::journal::MarkOps;
    use gx_state::store::d05_cast_resolve::CastFrame;
    if !cx.g.regions().mb.is_open() {
        return Ok(());
    }
    let (flags_at, mark_at) = (offset_of!(CastFrame, flags), offset_of!(CastFrame, mark));
    let mut at = cx.top();
    let mut mark = None;
    for _ in 0..=u8::MAX {
        let Some(f) = at else {
            break;
        };
        let base = f.at as usize;
        let marked = match f.kind {
            FrameKind::Cast => true,
            FrameKind::Activate => super::activate::flag::marked(cx.read(base + flags_at, 1) as u8),
            _ => false,
        };
        if marked {
            mark = Some(cx.read(base + mark_at, 4) as u32);
        }
        if f.below == gx_state::event::emit::frame::NONE_BELOW {
            break;
        }
        at = cx.frame(f.below);
    }
    if let Some(h) = mark {
        gx_state::event::rollback::<J, L, G>(
            cx.g,
            cx.d,
            cx.log,
            gx_state::journal::MarkHandle(h),
            &mut [],
            &[],
        )?;
    }
    Ok(())
}

/// The left seats that still own a card in their own library, hand or
/// graveyard: a split departure's owed rest (module doc). One store view:
/// the header's left mask and flags, then three zone-header lengths per left
/// seat; nothing while no seat has left or the game is over (#378).
pub fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> u8 {
    use gx_state::store::d13_multiplayer::SeatHeader;
    let n = cx.seats();
    let r = cx.g.regions();
    let byte = |at: usize| r.seat_fields.get(at).copied().unwrap_or(0);
    let left = ((1u16 << n) - 1) as u8 & byte(offset_of!(SeatHeader, left));
    if left == 0 || byte(offset_of!(SeatHeader, flags)) & super::GAME_OVER_FLAG != 0 {
        return 0;
    }
    (0..n as u8)
        .filter(|&s| seat_in(left, s))
        .filter(|&s| {
            let s = usize::from(s);
            [zone::library(s), zone::hand(s), zone::graveyard(s)]
                .iter()
                .any(|&z| !zone::segment(r.order, r.zones, r.index, z).is_empty())
        })
        .fold(0, |m, s| m | 1 << s)
}

/// The departure tail of seats `mask`, whose `SeatLeaves` the `Sba` pass's
/// batch already emitted (09 "Pass"; CR 704.5a to 704.5c with 800.4a): the
/// 800.4a steps after `SeatLeaves` for those seats, then `GameOver` when at
/// most one seat remains (104.2a, 104.4a), as one batch through `act`, then
/// the rest of a split departure. Nothing when `mask` is none or the game
/// is over. A pending decision whose answerer left is then withdrawn, as
/// after [`leave`]. Returns whether the batch waits in a `Replace` frame.
pub fn tail_batch<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<bool, StepError> {
    if mask == 0 || header_flags(cx) & super::GAME_OVER_FLAG != 0 {
        return Ok(false);
    }
    let live = cx.live_mask();
    let env = &mut *cx.env;
    let mut rows = Rows {
        out: env.staged,
        n: 0,
        count_only: false,
    };
    let lv = Leavers { mask, skip: &[] };
    stage_steps(cx.g, cx.d, &mut env.derive, lv, &mut rows)?;
    if let Some(ev) = game_over_row(live) {
        rows.push(ev)?;
    }
    let n = rows.n;
    let rows = env.staged.get(..n).ok_or(StepError::Derive)?;
    if n == 0 {
        return Ok(false);
    }
    match crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[]) {
        // No `Replace` choice was open before this batch: the `Sba` pass
        // that staged it runs with nothing pending, so no keys are read.
        Ok(crate::act::Acted::Done { .. }) => {
            while leave_rest(cx)? {}
            withdraw(cx, &super::replace::Keys::NONE)?;
            Ok(false)
        }
        // A choice the batch poses to a seat that just left is withdrawn
        // (800.4h), as after a concession ([`leave`]).
        Ok(_) => withdraw(cx, &super::replace::Keys::NONE).map(|()| true),
        Err(e) => Err(super::game::act_error(e)),
    }
}

/// The next batch of a split departure (module doc): more of the left
/// seats' own-zone cards cease to exist and, in the batch that ceases the
/// last of them, the rest of 800.4a's steps run for every left seat (for a
/// seat whose departure was whole they find nothing). Returns whether a
/// batch was proposed; none is owed when [`owed`] is 0.
pub fn leave_rest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    if owed(cx) == 0 {
        return Ok(false);
    }
    let left = ((1u16 << cx.seats()) - 1) as u8 & !cx.live_mask();
    let env = &mut *cx.env;
    let mut rows = Rows {
        out: env.staged,
        n: 0,
        count_only: false,
    };
    let lv = Leavers {
        mask: left,
        skip: &[],
    };
    stage_steps(cx.g, cx.d, &mut env.derive, lv, &mut rows)?;
    let n = rows.n;
    if n == 0 {
        // Owed but nothing fits: a stall, never an empty batch in a loop.
        return Err(StepError::Stall(full(0)));
    }
    let rows = env.staged.get(..n).ok_or(StepError::Derive)?;
    // A batch that waits on a replacement choice ends the loop: its
    // `Replace` frame poses the choice, and the SBA hook finds the rest.
    match crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[]) {
        Ok(crate::act::Acted::Done { .. }) => Ok(true),
        Ok(_) => Ok(false),
        Err(e) => Err(super::game::act_error(e)),
    }
}
