//! `gx-core::control::choose::miracle`: the question a miracle card asks as it is drawn
//! ([`super::kind::MIRACLE`], CR 702.94a, 702.94b).
//!
//! `act` pushes the frame right after the draw (`trigger::miracle`), above the instruction or the
//! step that drew: a yes or no of the player who drew. Its kind is past the `ckind` nibble, so
//! the frame is routed as a [`super::kind::FLOW`] question and named in `kindx`; the card is kept
//! behind the two answer bytes, in the pick set's bytes, which a question does not use. A yes
//! shows the card to every seat and pends its trigger; a no, and a seat that left before
//! answering (CR 800.4a), does nothing.
//!
//! A permanent whose rule lets the player reveal that card (CR 121.2, 701.20a) asks in the same frame, which
//! names it behind the card. The answer to one question makes the frame the next one's
//! (`trigger::miracle::asks`), so that however many permanents ask, there is one frame. So do the miracles that
//! a card was given (CR 113.10): the frame names each by its giver and its static ability.

use gx_state::event::emit::act_kind;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{
    CKIND, DEST, H, KINDX, MAX, MIN, PICKED, SEAT, SET, START, byte, has, kind, pull_chars, round,
    size,
};
use crate::act::acts_on;
use crate::control::env::{Push, push_frame};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, step};

/// Where the frame keeps the drawn card: behind the asked and the yes masks.
const CARD: usize = SET + 4;

/// Where it keeps the permanent whose rule asks, or that gave the card the miracle that does; 0 for the card's own. No other kind of question
/// reads the pick set's bytes by this place.
const BY: usize = CARD + 4;

/// Where it keeps which miracle of the card asks: the static ability that gave it by its routine, 0 for the
/// card's own (CR 702.94a, 113.10).
const VIA: usize = BY + 4;

/// The pick set has room for them at every slot count.
const _: () = assert!(VIA + 2 <= size(gx_state::store::n2::S));

/// Asks `seat` whether to reveal `card`, which it just drew, for the permanent `by` or its miracle
/// `via` that `by` gave it (`trigger::miracle::asks`). Returns the frame.
pub(crate) fn pose<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
    (card, (by, via)): (u32, (u32, u16)),
) -> Result<u16, StepError> {
    let (dest, slots) = {
        let r = g.regions();
        (r.control.top, r.slots.len())
    };
    let mut body = [0u8; VIA + 2 - H];
    let mut put = |at: usize, v: &[u8]| {
        if let Some(b) = body.get_mut(at - H..at - H + v.len()) {
            b.copy_from_slice(v);
        }
    };
    let fields = [
        (CKIND, kind::host(kind::MIRACLE)),
        (KINDX, kind::MIRACLE),
        (SEAT, seat),
        (MIN, 1),
        (MAX, 1),
        (START, seat),
    ];
    for (at, v) in fields {
        put(at, &[v]);
    }
    put(DEST, &dest.to_le_bytes());
    put(CARD, &card.to_le_bytes());
    put(BY, &by.to_le_bytes());
    put(VIA, &via.to_le_bytes());
    let p = Push {
        kind: FrameKind::Choose,
        size: size(slots),
        pc: 0,
        flags: 0,
    };
    let mut words = [0u16; size(gx_state::store::n8::S) / 2];
    push_frame::<J, L, G>(g, d, log, &mut words, p, &body)
}

/// Whether the `Choose` frame at `at` is this question.
pub(super) fn is<G: EmitStore>(g: &mut G, at: usize) -> bool {
    byte(g, at + KINDX) == kind::MIRACLE
}

/// Carries the answer out. On a yes the card is revealed, and what triggers on that waits to be put on the
/// stack (CR 702.94a, 603.3).
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let seat = byte(cx.g, at + SEAT);
    if !has(byte(cx.g, at + SET + 1), seat) || !has(round::round_mask(cx, at), seat) {
        return Ok(());
    }
    let card = cx.read(at + CARD, 4) as u32;
    let by = (cx.read(at + BY, 4) as u32, cx.read(at + VIA, 2) as u16);
    reveal(cx, f.at, seat, (card, by))
}

/// Makes the answered frame the next question about the card (`trigger::miracle::asks`); false
/// when none is left, or the player is not in the game any more (CR 800.4a).
#[cold]
pub(super) fn again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    let at = f.at as usize;
    let seat = byte(cx.g, at + SEAT);
    if !has(round::round_mask(cx, at), seat) {
        return Ok(false);
    }
    let card = cx.read(at + CARD, 4) as u32;
    let last = (cx.read(at + BY, 4) as u32, cx.read(at + VIA, 2) as u16);
    pull_chars(cx)?;
    let env = &mut *cx.env;
    let with = (env.derive.prog, &mut env.derive.work);
    let next =
        crate::trigger::miracle::asks(&mut *cx.g, &mut *cx.d, with, (seat, card), Some(last));
    let Some((by, via)) = next else {
        return Ok(false);
    };
    cx.set(at + BY, 4, by.into())?;
    cx.set(at + VIA, 2, via.into())?;
    // The asked and the yes masks, as a new question has them.
    cx.set(at + SET, 4, 0)?;
    cx.set(at + PICKED, 1, 0)?;
    Ok(true)
}

/// `seat` reveals `card`, for its miracle `via` or, for 0, for the permanent `by`, whose act on it that is (CR 701.20a).
fn reveal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    seat: u8,
    (card, (by, via)): (u32, (u32, u16)),
) -> Result<(), StepError> {
    let all = (1u32 << cx.seats()) - 1;
    step::propose_one(cx, at, Event::new(K::Reveal, 0).with_a(card).with_b(all))?;
    if by != 0 && via == 0 {
        if acts_on::heard(cx.env.derive.prog) {
            let ev = acts_on::event(act_kind::REVEALS_DRAWN, seat, (by, card));
            step::propose_one(cx, at, ev)?;
        }
        return Ok(());
    }
    if gx_state::mutant::on("miracle-reveal-without-trigger") {
        return Ok(());
    }
    crate::trigger::miracle::pend::<J, L, G>(cx.g, cx.d, cx.log, seat, (card, via))
        .map_err(crate::trigger::step_error)
}
