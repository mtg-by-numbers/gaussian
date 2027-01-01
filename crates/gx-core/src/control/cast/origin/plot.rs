//! `gx-core::control::cast::origin::plot`: casting a plotted card
//! (CR 702.170d): its owner "may cast it from exile without paying its mana
//! cost during their main phase while the stack is empty during any turn
//! after the turn in which it became plotted", following the rules for
//! alternative costs (CR 601.2b, 601.2f-601.2h).
//!
//! The special action (`control::special::plot`, `exec` `PLOT`) marks the
//! card it exiles face up with `marks::link::PLOTTED`, valued as a foretold
//! card's (`foretell::value`): the seat that may cast it and the low 13 bits
//! of the turn it was plotted in. A mark names one object, so it dies with it
//! (CR 400.7); the impulse turn sweep frees a mark whose card has left exile
//! (`exile_permit::sweep`).
//!
//! **The listing** ([`slots`], [`push`]): the impulse listing's walk
//! (`exile_permit::slots`) takes in the seat's plotted cards whose turn is
//! not this one; each is offered only in the seat's own main phase with the
//! stack empty, whatever the card's own timing (a plotted instant or a card
//! with flash too), and is tested as the printed cast is
//! (`origin::printed_testable`: targets, the total payable) with no mana
//! cost (CR 118.9). The cast operand is the impulse permission's mode with
//! face nibble [`FACE`]; [`begin`] turns it into the cast-as mode
//! [`CAST_AS`] with the frame's `FREE` flag, so stage `TOTAL` locks no mana
//! cost, X is 0 (CR 107.3b) and no other alternative cost is offered
//! (CR 118.9a), while additional costs stay (CR 118.9d).
//!
//! Cost: nothing when the links pool holds no `PLOTTED` row (one bitmap test
//! per listing); else one pass over the pool's used rows.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d13_multiplayer::SeatHeader;

use super::super::{Listing, SlotWalk, operand};
use super::super::{header_byte, main_phase, stack_empty};
use crate::control::{Ctx, GameStore};
use crate::legal::{Sink, class, code};
use crate::marks::link::PLOTTED;

/// The cast-as mode of a plotted card's cast (CR 702.170d): past the
/// operand's nibble (foretell has 18), written by [`begin`] only.
pub const CAST_AS: u8 = 19;

/// The face nibble that marks the impulse mode's cast as a plotted one
/// (foretell's is 1).
pub const FACE: u8 = 2;

/// Whether a row's value `v` lets `seat` cast the card in turn `turn`: its
/// seat, and a later turn than the one it was plotted in (CR 702.170d).
pub(super) fn later(v: u16, seat: u8, turn: u32) -> bool {
    // The wrong engine (scoped point `PlottedCastSameTurn`) allows the turn
    // it was plotted in.
    (v & 7) as u8 == seat
        && ((v >> 3) as u32 != turn & 0x1FFF || gx_state::mutant::on("plotted-cast-same-turn"))
}

/// Adds to `walk` the slots of `seat`'s plotted cards in exile it may cast
/// this turn, each a live row naming the card in its current incarnation.
pub(super) fn slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut SlotWalk,
) {
    super::foretell::marked(cx, seat, (PLOTTED, later), walk);
}

/// Whether `seat` may cast the plotted card in `slot` this turn.
pub(super) fn plotted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    let mut w = SlotWalk::empty();
    slots(cx, seat, &mut w);
    super::foretell::holds(w, slot)
}

/// Pushes the cast of the plotted card `(slot, card)` for `seat` when it is
/// castable now without paying its mana cost (CR 702.170d, 118.9, 601.2f,
/// 601.2g); `false` when the sink is full.
pub(super) fn push<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    !own_main(cx, seat) || free(cx, seat, (slot, card), sink, memo)
}

/// Whether it is `seat`'s main phase and the stack is empty, when a plotted card is cast whatever
/// its own timing (CR 702.170d).
fn own_main<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    header_byte(cx.g, core::mem::offset_of!(SeatHeader, active)) == seat
        && stack_empty(cx.g)
        && main_phase(cx.g)
}

/// Whether `seat` may cast the card in `slot` as a plotted one now.
pub(super) fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    crate::marks::any_mark(cx.g, PLOTTED) && own_main(cx, seat) && plotted(cx, seat, slot)
}

/// Pushes the cast of face 0 of `(slot, card)` without paying its mana cost, by a plotted card's
/// own right or by a permission that says so ([`super::permit`]), when it is castable now: at its
/// own timing, its additional costs paid, X 0 (CR 118.9, 118.9d, 107.3b); `false` when the sink
/// is full.
pub(super) fn free<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    let Some(mut spell) = cx.env.derive.prog.spell(card, 0) else {
        return true;
    };
    spell.cost = [0; 8];
    spell.x = 0;
    if !super::printed_testable(cx, seat, (slot, card), &spell, memo, false, 0).unwrap_or(false) {
        return true;
    }
    sink.push(code(class::CAST, operand(slot, FACE, super::EXILE_PERMIT)))
}

/// The face, cast-as mode and frame flags a cast operand's `(face, cast_as)`
/// opens a frame with: a plotted cast's (face nibble [`FACE`] under the
/// impulse mode) is face 0 cast as [`CAST_AS`] without paying its mana cost
/// (the frame's `FREE` flag, CR 702.170d, 118.9); any other is unchanged
/// with no flag.
pub(in crate::control::cast) fn begin(face: u8, cast_as: u8) -> (u8, u8, u8) {
    if cast_as != super::EXILE_PERMIT || face != FACE {
        return (face, cast_as, 0);
    }
    // The wrong engine (scoped point `PlottedPaysManaCost`) pays the card's
    // mana cost.
    if gx_state::mutant::on("plotted-pays-mana-cost") {
        return (0, CAST_AS, 0);
    }
    (0, CAST_AS, super::super::flag::FREE)
}
