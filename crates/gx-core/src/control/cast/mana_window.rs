//! The mana window of a cast (CR 601.2g, 601.2h): what it lists and how it is answered.

use super::*;

/// The mana window's list (CR 601.2g, 605.3a): the caster's mana
/// abilities, then `DONE` (pay now) when the pool pays the locked total,
/// or [`ABANDON`] when neither the pool nor the abilities it could still
/// activate can pay it: a window always has a way out (601.2h, 734.1;
/// REVIEW-main-c078104 F24).
pub(super) fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    super::super::activate::list_paying(cx, seat, sink);
    if pool_pays(cx, f, seat) {
        sink.push(code(class::DONE, 0));
    } else if stuck(cx, f, seat) {
        sink.push(code(class::DONE, ABANDON));
    }
}

/// The `DONE` operand that abandons a cast the window can never pay: the
/// payment fails and the cast rolls back to its mark (601.2h, 734.1).
pub const ABANDON: u32 = 1;

/// Whether neither `seat`'s pool nor the mana abilities it could still
/// activate pay the frame's locked total (the listing's potential, 601.2g).
/// Run only when the pool alone cannot pay, so a window that pays costs
/// nothing more.
pub(super) fn stuck<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> bool {
    let t = cx.read(f.at as usize + PLAN, 8).to_le_bytes();
    let cells = super::super::activate::potential(cx, seat);
    mana::plan(&cells, &t, 0).is_none()
}

/// Whether `seat`'s pool pays the frame's locked total now (601.2h).
pub(super) fn pool_pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> bool {
    let t = cx.read(f.at as usize + PLAN, 8).to_le_bytes();
    let cells = mana::pool(cx.g, seat);
    mana::plan(&cells, &t, 0).is_some()
}

/// Answers the mana window: a mana ability pushes its `Activate` frame
/// above this one (CR 605.3b; the window is posed again when it pops);
/// `DONE` moves on to payment (601.2h); [`ABANDON`] to one that fails.
pub(super) fn answer_window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    match class_of(action) {
        class::MANA => {
            let (slot, i) = super::super::activate::split(arg_of(action));
            if !super::super::activate::activatable(cx, seat, slot, i, true) {
                return Err(StepError::OutOfRange);
            }
            super::super::activate::begin(cx, seat, slot, i)
        }
        // `DONE` only as `window` lists it: once the pool pays (F23), or
        // as [`ABANDON`] once nothing can (payment fails, the cast rolls
        // back; F24).
        class::DONE => {
            let ok = match arg_of(action) {
                0 => pool_pays(cx, f, seat),
                ABANDON => !pool_pays(cx, f, seat) && stuck(cx, f, seat),
                _ => false,
            };
            if !ok {
                return Err(StepError::OutOfRange);
            }
            cx.set_pc(f.at, stage::PAY)
        }
        _ => Err(StepError::OutOfRange),
    }
}
