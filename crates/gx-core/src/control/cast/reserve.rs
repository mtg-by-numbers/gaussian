//! `gx-core::control::cast::reserve`: the bits of the `Cast` frame's one
//! reserve byte (05-cast-frame.toml) in the MANA stage. Design:
//! [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Payment order (601.2h)".
//!
//! The byte is shared by stage. COSTS holds `costs::PENDING` (the tap slot
//! plus one, read whole: the byte is clear when that stage runs). In the MANA
//! stage bit 0 is convoke's suspended tap batch, bit 1 says a tap-pay batch
//! was delivered (the window then reads the permanents it tapped,
//! `convoke::spent`), and [`STUCK`] (0x80) is the payment window's stuck
//! answer, set by `pay::open` and read by the window's list and its `ABANDON`
//! answer. Every read and write of the byte in the
//! MANA stage masks its own bit: never a whole-byte compare or store.

use core::mem::offset_of;

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d05_cast_resolve::CastFrame;

use super::super::{Ctx, FrameRef, GameStore, StepError};

/// The reserve byte's offset in the frame.
const RESERVE: usize = offset_of!(CastFrame, reserve);
/// Bit 0: a convoke tap batch is suspended (8-byte delta at `PLAN + 24`).
const TAP: u64 = 1;
/// Bit 1: a convoke or improvise tap batch was delivered in this window.
const PAID: u64 = 2;
/// Bit 7: the payment window, as `pay::open` posed it, can never pay.
pub(crate) const STUCK: u64 = 0x80;

fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    bit: u64,
) -> bool {
    cx.read(f.at as usize + RESERVE, 1) & bit != 0
}

/// Sets or clears `bit`, leaving the others; writes nothing when unchanged.
fn write<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    bit: u64,
    on: bool,
) -> Result<(), StepError> {
    let at = f.at as usize + RESERVE;
    let b = cx.read(at, 1);
    let n = if on { b | bit } else { b & !bit };
    if n != b {
        cx.set(at, 1, n)?;
    }
    Ok(())
}

/// Whether a convoke tap batch is suspended.
pub(crate) fn tap_pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    read(cx, f, TAP)
}

/// Sets or clears the suspended-tap bit.
pub(crate) fn set_tap_pending<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    on: bool,
) -> Result<(), StepError> {
    write(cx, f, TAP, on)
}

/// Whether a convoke or improvise tap batch was delivered in this window.
pub(crate) fn tap_paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    read(cx, f, PAID)
}

/// Sets the delivered-tap bit; nothing clears it but the cast's undo mark.
pub(crate) fn set_tap_paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    write(cx, f, PAID, true)
}

/// Whether `pay::open` found the window stuck.
pub(crate) fn stuck_bit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    read(cx, f, STUCK)
}

/// Sets or clears the stuck bit.
pub(crate) fn set_stuck<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    on: bool,
) -> Result<(), StepError> {
    write(cx, f, STUCK, on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::cast::stage;
    use crate::control::{Env, FrameKind, StoreRng};
    use gx_state::journal::Undo;
    use gx_state::scratch::n2::Scratch;
    use gx_state::store::n2;
    use gx_view::ce::part::NoProgram;

    type Cx<'a, 'b> = Ctx<'a, 'b, Undo, (), n2::Store, StoreRng>;

    /// Convoke's bit and the window's `STUCK` each write only their own bit,
    /// with both set, in either order.
    #[test]
    fn the_stuck_bit_and_the_convoke_bit_do_not_disturb_each_other() {
        let (mut g, mut d, mut x) = (n2::Store::EMPTY, n2::Derived::ZERO, Scratch::ZERO);
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &NoProgram, &mut x);
        let mut cx = Cx::new(&mut g, &mut d, &mut log, &mut env);
        let at = cx.push(FrameKind::Cast, stage::MANA, &[]).unwrap();
        let f = cx.frame(at).unwrap();
        let byte = |cx: &mut Cx<'_, '_>| cx.read(f.at as usize + RESERVE, 1);
        assert_eq!(byte(&mut cx), 0);

        set_stuck(&mut cx, f, true).unwrap();
        assert_eq!(byte(&mut cx), STUCK);
        set_tap_pending(&mut cx, f, true).unwrap();
        assert_eq!(byte(&mut cx), STUCK | TAP, "both set");
        assert!(stuck_bit(&mut cx, f) && tap_pending(&mut cx, f));

        set_tap_pending(&mut cx, f, false).unwrap();
        assert_eq!(byte(&mut cx), STUCK, "convoke clears only its bit");
        assert!(stuck_bit(&mut cx, f) && !tap_pending(&mut cx, f));

        set_tap_pending(&mut cx, f, true).unwrap();
        set_stuck(&mut cx, f, false).unwrap();
        assert_eq!(byte(&mut cx), TAP, "the window clears only its bit");
        assert!(!stuck_bit(&mut cx, f) && tap_pending(&mut cx, f));
    }
}
