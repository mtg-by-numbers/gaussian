//! `gx-core::control::leave::batch`: departure batch execution, split
//! departures and `SeatLeaves` row staging (13 "Leave", "Split departure";
//! CR 104.2a, 104.3a, 104.4a, 800.4a).
//!
//! Design: [13-multiplayer.md](../../../../../docs/hld/13-multiplayer.md)
//! "Leave"; module map row in
//! [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use core::mem::offset_of;

use gx_state::event::emit::{DECISION_PENDING, leave_cause};
use gx_state::event::{Event, EventKind, verify::TAIL_OWED};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, FrameKind, GAME_OVER_FLAG, GameStore, StepError, game};
use super::{Leavers, Rows, full, game_over_row, stage_steps, tail_owed};

/// Pushes one `SeatLeaves` row per set bit of `mask`, ascending, with `cause`
/// (`leave_cause::LOSE` or `leave_cause::CONCEDE`).
pub(super) fn push_leaves(rows: &mut Rows<'_>, mask: u8, cause: u8) -> Result<(), StepError> {
    let mut m = mask;
    while m != 0 {
        let seat = m.trailing_zeros();
        m &= m - 1;
        rows.push(
            Event::new(EventKind::SeatLeaves, 0)
                .with_b(1u32 << seat)
                .with_cause(cause),
        )?;
    }
    Ok(())
}

/// The header's tail-owed bit and left mask (13-seat-header.toml).
pub(super) fn tail_state<G: GameStore>(g: &mut G) -> (bool, u8) {
    use gx_state::store::d13_multiplayer::SeatHeader;
    let r = g.regions();
    let byte = |at: usize| r.header.seat_fields.get(at).copied().unwrap_or(0);
    (
        byte(offset_of!(SeatHeader, flags)) & TAIL_OWED != 0,
        byte(offset_of!(SeatHeader, left)),
    )
}

/// The header's `flags` byte.
pub(super) fn header_flags<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> u8 {
    let r = cx.g.regions();
    r.header
        .seat_fields
        .get(offset_of!(
            gx_state::store::d13_multiplayer::SeatHeader,
            flags
        ))
        .copied()
        .unwrap_or(0)
}

/// What [`batch`] did.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Batch {
    /// Nothing was left to stage: no batch.
    Empty,
    /// The batch finished; whether it held the departure's last rows.
    Done(bool),
    /// The batch waits on a replacement choice its `Replace` frame poses.
    Waits,
}

/// Stages the first batch of a concession or of the lose-the-game op into
/// `out` (13 "Split departure"; CR 104.3a, 800.4a; #423): one `SeatLeaves`
/// per seat of `mask` with `cause`, and `TailOwed` 1 when `mark` (the bit
/// is clear and no row before sets it). The 800.4a steps follow in the next
/// batches ([`rest`]) for the seats whose left flag is then set, as the
/// `Sba` pass stages them: a `SeatLeaves` a replacement drops ceases
/// nothing, and the next batch only clears the bit. Returns the rows.
pub(super) fn stage_leaves(
    out: &mut [Event],
    mask: u8,
    cause: u8,
    mark: bool,
) -> Result<usize, StepError> {
    let mut rows = Rows {
        out,
        n: 0,
        count_only: false,
        soft: false,
    };
    push_leaves(&mut rows, mask, cause)?;
    if mark {
        rows.push(tail_owed(true))?;
    }
    Ok(rows.n)
}

/// A concession's first batch ([`stage_leaves`], cause `CONCEDE`) through
/// `act`.
pub(super) fn first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
) -> Result<Batch, StepError> {
    // Engine point (CR 800.4a): wrong, a concession is a bare `SeatLeaves`:
    // no rest is owed, so the leaver's objects stay.
    let mark = !tail_state(cx.g).0 && !gx_state::mutant::on("leaver-keeps-objects");
    let n = stage_leaves(cx.env.staged, mask, leave_cause::CONCEDE, mark)?;
    propose(cx, n, false, true)
}

/// Proposes one departure batch of seats `lv` through `act`: [`stage_steps`]'
/// rows and, when they are the departure's last, `GameOver` once seats
/// `rest` are all that remain (CR 104.2a, 104.4a). A
/// departure that ends the game (its `SeatLeaves` already in; the one
/// predicate is [`game_over_row`]) is `GameOver` alone, with `TailOwed` 0
/// when the bit is set: the 800.4a steps would make a state nothing reads
/// again, so the final store keeps the leavers' objects, and an earlier
/// departure's owed rest is dropped with them (13 "Lifetimes of a
/// departure"; #468).
pub(super) fn batch<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut lv: Leavers,
    rest: u8,
    check_lent: bool,
) -> Result<Batch, StepError> {
    let over = over_row(lv.mask, rest).map(|ev| (ev, tail_state(cx.g).0));
    if over.is_none() {
        // CR 608.2m: a resolving spell or ability that goes with its controller resolves fully.
        lv.held = super::super::resolve::later::departing(cx, lv.mask)?;
    }
    let env = &mut *cx.env;
    let mut rows = Rows {
        out: env.staged,
        n: 0,
        count_only: false,
        soft: false,
    };
    if let Some((ev, owed)) = over {
        // The tail-owed bit never stays set (#584).
        if owed {
            rows.push(tail_owed(false))?;
        }
        rows.push(ev)?;
        let n = rows.n;
        return propose(cx, n, true, check_lent);
    }
    let all = stage_steps(cx.g, cx.d, &mut env.derive, lv, &mut rows, true)?;
    let n = rows.n;
    if n == 0 {
        // CR 800.4a: nothing staged. `stage_steps` raises its own capacity
        // stall when a row does not fit, so an empty stage is a departure
        // with nothing left to do (`all`) or one beside another seat's owed
        // tail, which `rest` proposes; never a stall.
        return Ok(Batch::Empty);
    }
    propose(cx, n, all, check_lent)
}

/// The `GameOver` row once seats `rest` remain after seats `lv` left
/// ([`game_over_row`]; CR 104.1, 104.2a, 104.3, 104.4a).
fn over_row(lv: u8, rest: u8) -> Option<Event> {
    // Engine point (CR 104.1): wrong, the game goes on while one seat is left.
    if gx_state::mutant::on("game-goes-on") && rest.count_ones() == 1 {
        return None;
    }
    // Engine point (CR 104.3): wrong, a loss that leaves two seats ends the
    // game as a draw.
    if gx_state::mutant::on("two-left-ends-game") && rest.count_ones() == 2 {
        return Some(Event::new(EventKind::GameOver, 0).with_b(0));
    }
    let ev = game_over_row(rest)?;
    // Engine point (CR 104.2a): wrong, the last seat left does not win.
    if gx_state::mutant::on("last-seat-draws") {
        return Some(ev.with_b(0));
    }
    // Engine point (CR 104.4a): wrong, seats that all leave at once win together.
    if gx_state::mutant::on("all-leavers-win") && rest == 0 {
        return Some(ev.with_b(u32::from(lv)));
    }
    Some(ev)
}

/// The first `n` staged rows as one batch through `act`; `all` says they
/// end the departure. Every departure path (`leave`, `during_payment`,
/// `settle`, `leave_rest`/`land`, `tail_batch`) passes through here, so
/// [`super::lent`] runs once around each committed batch.
fn propose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
    all: bool,
    check_lent: bool,
) -> Result<Batch, StepError> {
    let lent = if check_lent {
        super::lent::before(cx)?
    } else {
        None
    };
    let env = &mut *cx.env;
    let rows = env.staged.get(..n).ok_or(StepError::Derive)?;
    match crate::act::act::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[]) {
        Ok(crate::act::Acted::Done { .. }) => {
            if let Some(l) = lent {
                l.after(cx)?;
            }
            Ok(Batch::Done(all))
        }
        Ok(_) => Ok(Batch::Waits),
        Err(e) => Err(game::act_error(e)),
    }
}

/// The rest of a departure, proposed at once (module doc): while the
/// tail-owed bit is set ([`owed`]), one more batch of every left seat (for
/// a seat whose departure was whole it finds nothing), the last clearing
/// the bit and, when at most one seat remains, with `GameOver`. Nothing of
/// the rest depends on what a leaver owns (#499). Returns whether a batch
/// waits on a choice: its `Replace` frame poses it, and [`leave_rest`]
/// finds the rest once it is answered.
pub(in crate::control) fn rest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    rest_with(cx, true)
}

fn rest_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    check_lent: bool,
) -> Result<bool, StepError> {
    for _ in 0..=u8::MAX {
        if !owed(cx) {
            return Ok(false);
        }
        let live = cx.live_mask();
        let mask = ((1u16 << cx.seats()) - 1) as u8 & !live;
        match batch(cx, Leavers::of(mask), live, check_lent)? {
            Batch::Done(_) => {}
            Batch::Empty => return Ok(false),
            Batch::Waits => return Ok(true),
        }
    }
    Err(StepError::Stall(full(0)))
}

/// Whether a split departure's rest is owed: the seat header's tail-owed
/// bit, set by the departure's first batch and cleared by its last (module
/// doc; #584), while the game is not over. One header byte, no scan.
pub fn owed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let flags = header_flags(cx);
    flags & TAIL_OWED != 0 && flags & GAME_OVER_FLAG == 0
}

/// The departure tail of seats `mask`, whose `SeatLeaves` the `Sba` pass's
/// batch already emitted (09 "Pass"; CR 704.5a to 704.5c with 800.4a): the
/// 800.4a steps after `SeatLeaves` for those seats, with `GameOver` after
/// the last of them when at most one seat remains (104.2a, 104.4a), as one
/// batch through `act`, then the rest of a split departure at once
/// ([`rest`]). Nothing when `mask` is none or the game is over. Returns
/// whether a batch waits in a `Replace` frame. `stamp` is a frame byte and
/// the value to write there: written once the first batch is in or waits, so
/// a stall before it leaves the caller's stage unchanged and the next step
/// stages the tail again (#429).
pub fn tail_batch<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mask: u8,
    stamp: (usize, u8),
) -> Result<bool, StepError> {
    if mask == 0 || header_flags(cx) & GAME_OVER_FLAG != 0 {
        return Ok(false);
    }
    let live = cx.live_mask();
    let waits = match batch(cx, Leavers::of(mask), live, true)? {
        Batch::Empty => return Ok(false),
        Batch::Done(_) => {
            cx.set(stamp.0, 1, u64::from(stamp.1))?;
            rest(cx)?
        }
        Batch::Waits => {
            cx.set(stamp.0, 1, u64::from(stamp.1))?;
            true
        }
    };
    Ok(waits)
}

/// The rest of a split departure still owed (module doc): after the
/// lose-the-game op's first batch, or after a batch that waited on a
/// choice. `control::step`'s loop calls it before its game-over check, and
/// the `Priority` frame's SBA hook before priority: when [`owed`] finds the
/// bit, no decision is pending and no `Replace` frame (a batch waiting on
/// its choice) is on top, [`rest`] proposes the next batches at once.
/// Returns whether a batch was proposed. Costs one header byte while
/// nothing is owed.
pub fn leave_rest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    if !owed(cx) || cx.g.regions().control.flags & DECISION_PENDING != 0 {
        return Ok(false);
    }
    land(cx)
}

/// [`leave_rest`] while a rest is owed. Out of line: the step loop tests [`owed`] at every step, and a
/// departure's batches inside that loop would take its registers.
#[cold]
#[inline(never)]
fn land<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    if cx.top().is_none_or(|t| t.kind == FrameKind::Replace) {
        return Ok(false);
    }
    // Engine point (CR 118.12, 701.21a, 800.4a): wrong, an owed departure (after a payment
    // rollback, a lose-the-game op, or a replacement) leaves lent picks in the sacrifice set.
    let check_lent = !gx_state::mutant::on("owed-departure-keeps-lent-pick");
    rest_with(cx, check_lent)?;
    // In the middle of a cast or a payment nothing else does this before the next question.
    let casting = cx.top().is_some_and(|t| {
        matches!(t.kind, FrameKind::Cast | FrameKind::Activate)
            || super::super::choose::several::activation(cx, t).is_some()
    });
    if casting && !owed(cx) {
        super::give_back(cx)?;
    }
    Ok(true)
}
