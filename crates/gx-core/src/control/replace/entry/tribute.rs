//! `gx-core::control::replace::entry::tribute`: tribute's two questions of an
//! entry-stage frame (CR 702.104a, 614.12a): its controller chooses an opponent
//! and that opponent says whether the permanent enters with the extra +1/+1
//! counters. Both are word-kind choices answered into one staged mark row,
//! asked before phase 1 runs so the counters it enters with are what the
//! counter replacements modify.
//!
//! The mark row holds [`MARK_PENDING`] until an opponent is chosen, then
//! [`TRIBUTE_ASKING`] plus that opponent's seat while they decide, then
//! [`TRIBUTE_PAID`] or [`TRIBUTE_UNPAID`], which stays on the permanent for
//! "if tribute wasn't paid" (CR 702.104b). One opponent left needs no choice;
//! none left, or a player who left the game before answering (CR 800.4a), is
//! an unpaid tribute and the staged counter goes away.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, Flow, FrameRef, GameStore, Off, StepError, choose};
use super::{frame_row, mark_seat, pending_mark, set_plus_one};
use crate::chosen::{
    MARK_PENDING, TRIBUTE_ASKING, TRIBUTE_LINK, TRIBUTE_PAID, TRIBUTE_UNPAID, WORD_COUNT,
};

/// The answer that pays: the opponent puts the counters on it. The other
/// answer declines.
const PAY: u16 = 0;

/// The value of the staged mark row `row` of `f`.
fn value_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> u16 {
    let o = Off::at(G::SLOTS);
    (frame_row(cx, f, &o, row).b >> 16) as u16
}

/// Writes `value` into the staged mark row `row` of `f`.
fn set_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    value: u16,
) -> Result<(), StepError> {
    let o = Off::at(G::SLOTS);
    let at = f.at as usize + o.rows() + 16 * row + 8;
    cx.set(at, 4, u64::from(TRIBUTE_LINK) | u64::from(value) << 16)
}

/// The `n`th (from 0) opponent of `ctl` still in the game, by seat.
fn opponent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ctl: u8,
    n: usize,
) -> Option<u8> {
    let live = cx.live_mask();
    (0..cx.seats() as u8)
        .filter(|&s| s != ctl && choose::has(live, s))
        .nth(n)
}

/// How many opponents of `ctl` are still in the game (CR 102.2).
fn opponents<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ctl: u8,
) -> usize {
    (0..)
        .take_while(|&n| opponent(cx, ctl, n).is_some())
        .count()
}

/// The number of answers the tribute question `f` asks now offers, `None` when
/// its first pending mark is no tribute: one for each opponent to choose from,
/// then two (pay or not).
pub(in crate::control) fn options<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u8> {
    let (row, link) = pending_mark(cx, f)?;
    if link != TRIBUTE_LINK {
        return None;
    }
    if value_of(cx, f, row) != MARK_PENDING {
        return Some(WORD_COUNT);
    }
    let ctl = mark_seat(cx, f, row)?;
    u8::try_from(opponents(cx, ctl)).ok()
}

/// Poses the question of the tribute mark at `row` of `f`, whose controller-to-be
/// is `ctl` (`None`: they left the game, CR 800.4a).
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, ctl): (usize, Option<u8>),
) -> Result<Flow, StepError> {
    let v = value_of(cx, f, row);
    let asked = if v == MARK_PENDING {
        let Some(c) = ctl else {
            return settle(cx, f, row, false).map(|()| Flow::Continue);
        };
        match opponents(cx, c) {
            0 => return settle(cx, f, row, false).map(|()| Flow::Continue),
            // One opponent is no choice to make.
            1 => {
                let o = opponent(cx, c, 0).unwrap_or(c);
                set_value(cx, f, row, TRIBUTE_ASKING | u16::from(o))?;
                o
            }
            _ => c,
        }
    } else {
        v as u8
    };
    // CR 702.104a: the opponent decides, not the permanent's controller.
    let who = if gx_state::mutant::on("tribute-controller-decides") {
        ctl.unwrap_or(asked)
    } else {
        asked
    };
    if !choose::has(cx.live_mask(), who) {
        return settle(cx, f, row, false).map(|()| Flow::Continue);
    }
    let spec = choose::Spec {
        kind: choose::kind::WORD,
        seat: who,
        min: 1,
        max: 1,
        apnap: false,
        dest: f.at,
        reg: 0,
    };
    choose::push(cx, &spec)?;
    Ok(Flow::Continue)
}

/// Takes the answer of the question just asked (`None`: the player left, CR 800.4a)
/// into the tribute mark at `row` of `f`.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    value: Option<u16>,
) -> Result<(), StepError> {
    let Some(value) = value else {
        return settle(cx, f, row, false);
    };
    if value_of(cx, f, row) != MARK_PENDING {
        return settle(cx, f, row, value == PAY);
    }
    let opp = mark_seat(cx, f, row).and_then(|c| opponent(cx, c, usize::from(value)));
    match opp {
        Some(o) => set_value(cx, f, row, TRIBUTE_ASKING | u16::from(o)),
        None => settle(cx, f, row, false),
    }
}

/// Settles the tribute mark at `row` of `f` as paid or not: the mark keeps
/// which (CR 702.104b) and the staged +1/+1 counter becomes the face's tribute
/// amount, or none (CR 702.104a).
fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    paid: bool,
) -> Result<(), StepError> {
    let o = Off::at(G::SLOTS);
    let me = frame_row(cx, f, &o, row).a;
    let slot = ObjRef::from_u32(me).slot;
    let mv = (0..row).rev().map(|i| frame_row(cx, f, &o, i)).find(|m| {
        m.event_kind() == Some(gx_state::event::EventKind::ZoneMove)
            && ObjRef::from_u32(m.a).slot == slot
    });
    let prog = cx.env.derive.prog;
    let n = mv
        .and_then(|m| crate::act::entering::chapter::move_face(cx.g, prog, &m))
        .map_or(0, |(card, face)| prog.entry(card, face).tribute);
    // Engine point (CR 702.104a): the counters come whether or not it was paid.
    let counters = paid || gx_state::mutant::on("tribute-counters-always");
    set_value(cx, f, row, if paid { TRIBUTE_PAID } else { TRIBUTE_UNPAID })?;
    set_plus_one(cx, f, (row, if counters { u32::from(n) } else { 0 }))
}
