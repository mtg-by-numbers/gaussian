//! `gx-core::control::cast::price`: what a permission makes of the cost of the spell being cast as a
//! half, an inset, prototyped or as an aftermath half (CR 601.3e, 609.4b, 701.65a).
//!
//! A face like these has a cast-as mode of its own, so the mode cannot say how the cost is paid, as
//! it does for a card's printed face (`origin::exile_permit::HELD_CAST_AS`). The cast frame says it:
//! its word `ability` names an activated ability's routine and is 0 for a spell cast any other way.
//! Its bit [`GAINS_HASTE`] says that the permission gives the spell haste (CR 611.2c). Only this file
//! reads or writes that word of a spell's frame.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md#algorithms).

use core::mem::offset_of;

use gx_prog::player_rule::enters;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;

use super::origin::given::costed::How;
use super::{H, OBJ};
use crate::control::kind::FrameKind;
use crate::control::{Ctx, GameStore, StepError, frame_at};
use crate::marks::link;

/// No permission changes the cost, or the mode says how.
pub(super) const OWN: u16 = 0;
/// Mana of any type pays it (CR 609.4b).
pub(super) const ANY_TYPE: u16 = 1;
/// Mana of any colour pays it.
pub(super) const ANY_COLOUR: u16 = 2;
/// {2} is paid in its place (CR 701.65a).
pub(super) const TWO: u16 = 3;
/// The cost of the miracle its card was given is paid in its place (CR 702.94a, 118.9).
pub(super) const MIRACLE: u16 = 4;
/// The cost that the permission names is paid in its place (CR 118.9): the plan of the frame says which
/// (`origin::ruled`).
pub(super) const COST: u16 = 5;

/// Beside the price: the permanent the spell becomes gains haste until end of turn (CR 611.2c).
pub(super) const GAINS_HASTE: u16 = 0x100;
/// Beside the price: what the permission has the permanent enter with, the bits of
/// `gx_prog::player_rule::enters` from here up (CR 614.1c, 614.1d).
const ENTERS: u16 = 9;
/// Beside the price: the creature spell enters with an additional +1/+1 counter (CR 614.1c).
const PLUS: u16 = 0x40;
/// Beside the price: the spell is cast with retrace, so a land card is discarded for it (CR 702.81a). The
/// face cast keeps its own cast-as mode, which the spell has on the stack.
pub(super) const RETRACED: u16 = 0x8000;
/// Beside the price: what the spell is cast for by an ability its card was given and has no more
/// (`given::costed::How`), a number: its low three bits from here up, the fourth in [`HOW_HIGH`]. [`how_bits`]
/// writes it, [`how_number`] reads it.
const HOW_LOW: u16 = 12;
/// The low bits of the number.
const HOW_LOWS: u16 = 7 << HOW_LOW;
/// The fourth bit of the number.
const HOW_HIGH: u16 = 0x80;

/// The number `n` of a way, as it stands in the word.
pub(super) const fn how_bits(n: u16) -> u16 {
    (n & 7) << HOW_LOW | if n & 8 != 0 { HOW_HIGH } else { 0 }
}

/// The number of a way that `word` holds, 0 for none.
const fn how_number(word: u16) -> u16 {
    (word & HOW_LOWS) >> HOW_LOW | if word & HOW_HIGH != 0 { 8 } else { 0 }
}
/// The bits of the price itself.
const PRICE: u16 = 0x3F;

/// The price in `word`, without what stands beside it.
pub(super) const fn alone(word: u16) -> u16 {
    word & PRICE
}
// No two of them share a bit, and each way has a number that is read as it was written.
const _: () =
    assert!((HOW_LOWS | HOW_HIGH) & (RETRACED | GAINS_HASTE | PLUS | PRICE | 7 << ENTERS) == 0);
const _: () =
    assert!(PLUS & (RETRACED | GAINS_HASTE | PRICE | 7 << ENTERS | HOW_LOWS | HOW_HIGH) == 0);
const _: () = {
    let mut n = 0;
    while n <= How::LAST {
        assert!(how_number(how_bits(n)) == n && how_bits(n) & (PRICE | PLUS) == 0);
        n += 1;
    }
};
const _: () = assert!(
    enters::TAPPED | enters::FINALITY | enters::INTO_EXILE == 7
        && How::LAST <= PRICE
        && How::LAST < 16
);

const AT: usize = offset_of!(CastFrame, ability);

/// Writes `price` in the body of a spell's new cast frame.
pub(super) fn put(body: &mut [u8; CastFrame::SIZE - H], price: u16) {
    if let Some(b) = body.get_mut(AT - H..AT - H + 2) {
        b.copy_from_slice(&price.to_le_bytes());
    }
}

/// Adds to the new frame at the top what its permission has the permanent enter with.
pub(super) fn give_enters<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    enters: u8,
) -> Result<(), StepError> {
    let at = usize::from(cx.g.regions().control.top) + AT;
    let mut w = cx.read(at, 2) as u16
        | u16::from(enters & (enters::TAPPED | enters::FINALITY | enters::INTO_EXILE)) << ENTERS;
    if enters & enters::CREATURE_PLUS != 0 {
        w |= PLUS;
    }
    cx.set(at, 2, u64::from(w))
}

/// Marks `spell`, now on the stack, with what the frame at `at` says its permanent enters with: the
/// rows the entering path reads (CR 614.1c). The marks are the spell's own (CR 400.7, 707.10).
pub(super) fn mark_enters<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    spell: ObjRef,
) -> Result<(), StepError> {
    let word = cx.read(at + AT, 2) as u16;
    let w = ((word >> ENTERS) as u8 & (enters::TAPPED | enters::FINALITY | enters::INTO_EXILE))
        | if word & PLUS != 0 {
            enters::CREATURE_PLUS
        } else {
            0
        };
    if w == 0 {
        return Ok(());
    }
    // Engine point (CR 614.1a): wrong, the spell goes to the graveyard.
    if w & enters::INTO_EXILE != 0 && !gx_state::mutant::on("limited-permit-exiles-nothing") {
        super::origin::rebound::designate(cx, spell, gx_state::facts::id::INTO_EXILE)?;
    }
    for (bit, id) in [
        (enters::TAPPED, link::ENTERS_TAPPED),
        (enters::FINALITY, link::ENTERS_WITH_FINALITY),
        (enters::CREATURE_PLUS, link::ENTERS_WITH_PLUS),
    ] {
        // Engine point (CR 614.1c): wrong, the permission's rider is forgotten.
        if w & bit == 0 || gx_state::mutant::on("permit-enters-forgotten") {
            continue;
        }
        let b = cx.batch()?;
        let ev = Event::new(K::LinkSet, b)
            .with_a(spell.to_u32())
            .with_b(u32::from(id) | 1 << 16);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// The price of the spell being cast in `slot`: [`OWN`] when no cast frame is open for it.
pub(super) fn of<G: GameStore>(g: &mut G, slot: u16) -> u16 {
    // Engine point (CR 609.4b, 701.65a): the way it is paid is forgotten once the cast begins.
    if gx_state::mutant::on("cast-price-forgotten") {
        return OWN;
    }
    word(g, slot).map_or(OWN, alone)
}

/// Whether a cast at `price` is for the cost that its permission names ([`COST`]).
#[inline]
pub(super) const fn for_cost(price: u16) -> bool {
    alone(price) == COST
}

/// The word of the open cast frame of the spell in `slot`.
fn word<G: GameStore>(g: &mut G, slot: u16) -> Option<u16> {
    let r = g.regions();
    let mut at = r.control.top;
    while let Some(f) = frame_at(r.frames, r.control.used, at) {
        let word = |i: usize| {
            let b = r.frames.get(usize::from(at) + i..)?.first_chunk::<4>()?;
            Some(u32::from_le_bytes(*b))
        };
        // Only a spell's frame: an ability's word is its routine.
        if f.kind == FrameKind::Cast && word(OBJ).is_some_and(|o| ObjRef::from_u32(o).slot == slot)
        {
            return word(AT).map(|w| w as u16);
        }
        at = f.below;
    }
    None
}

/// Whether the spell of the frame at `at` is cast with retrace.
pub(super) fn retraced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    cx.read(at + AT, 2) as u16 & RETRACED != 0
}

/// Whether the way that the spell of the frame at `at` is cast asks for something ([`retraced`], [`how`]).
pub(super) fn asks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    cx.read(at + AT, 2) as u16 & (RETRACED | HOW_LOWS | HOW_HIGH) != 0
}

/// What the spell of the frame at `at` is cast for by an escape, harmonize or mayhem its card was given.
pub(super) fn how<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<How> {
    How::of(how_number(cx.read(at + AT, 2) as u16))
}

/// [`how`] of the spell being cast in `slot`, if a frame is open for it.
pub(super) fn how_in<G: GameStore>(g: &mut G, slot: u16) -> Option<How> {
    How::of(how_number(word(g, slot)?))
}

/// Whether the permission the spell of the frame at `at` is cast by gives it haste.
pub(super) fn gains_haste<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    // Engine point (CR 611.2c): wrong, every spell cast from the top gains it.
    let any = gx_state::mutant::on("top-grant-ignores-mode")
        && cx.read(at + offset_of!(CastFrame, cast_as), 1) as u8 == super::origin::TOP;
    any || cx.read(at + AT, 2) as u16 & GAINS_HASTE != 0
}
