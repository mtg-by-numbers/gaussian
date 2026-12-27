//! `gx-core::control::cast::origin::given`: casting a card from its owner's
//! graveyard with a flashback it was given, at the card's own mana cost (CR
//! 702.34a, 113.10, 118.9).
//!
//! A spell or a static gives the card the ability (CR 613.1f), so it is read
//! from the card's own characteristics as the cast begins
//! (`GrantedStatic::casting`) and never again: on the stack the card is a new
//! object without the ability (CR 400.7), and the cast-as mode [`CAST_AS`] says
//! what it was cast for. A card that prints flashback as well has both offers.
//!
//! Listed as `operand(slot, FACE + face, YARD)`, rewritten by [`begin`]: face 0,
//! or a half of a split card at that half's cost and timing (CR 709.3a).
//! `leave_to_slot` exiles the spell however it leaves the stack.
//!
//! Cost: a program that gives no such ability answers from one bit.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::layout;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::super::{Listing, UNCASTABLE, Way, operand};
use super::{YARD, printed_testable};
use crate::control::{Ctx, GameStore, player_rules};
use crate::legal::{Sink, class, code};

/// The first face nibble under [`YARD`] of such a cast: the face is added to it.
pub(super) const FACE: u8 = 4;

/// The cast-as mode of a spell cast with a given flashback for its mana cost.
pub const CAST_AS: u8 = 27;

/// Rewrites `(FACE + face, YARD)` into `face` with mode [`CAST_AS`]; leaves
/// every other pair unchanged.
pub(in crate::control) const fn begin(face: u8, cast_as: u8) -> (u8, u8) {
    if cast_as == YARD && face >= FACE {
        (face - FACE, CAST_AS)
    } else {
        (face, cast_as)
    }
}

/// Whether some object may be given a flashback now; `chars` is pulled when the
/// program can give one.
pub(super) fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let prog = cx.env.derive.prog;
    player_rules::can_give(prog)
        && cx.pull(ViewId::Chars).is_ok()
        && player_rules::given(prog, &cx.d.view())
}

/// Whether the card in `slot` has a flashback it was given. `chars` is pulled.
pub(super) fn has(prog: &dyn Program, v: &View<'_>, slot: u16) -> bool {
    let (head, n) = chars::grants_at(v.chars, usize::from(slot));
    n != 0
        && chars::granted_routines(v.chars_spill, head, n).any(|r| {
            prog.granted_static(r)
                .and_then(|g| g.casting)
                .is_some_and(gx_prog::casting::Casting::flashback)
        })
}

/// Pushes the casts of `(slot, card)`, in `seat`'s graveyard, with the flashback
/// it was given; `false` when the sink is full.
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
    if !any(cx) || !has(cx.env.derive.prog, &cx.d.view(), slot) {
        return true;
    }
    let prog = cx.env.derive.prog;
    // CR 709.3: a split card is cast as one of its halves.
    let faces = if prog.layout(card) == layout::SPLIT {
        1..=2
    } else {
        0..=0
    };
    for face in faces {
        let printed = prog.face(card, face);
        // CR 118.6: a card with no mana cost has none to pay.
        if printed.no_cost || printed.types & UNCASTABLE != 0 {
            continue;
        }
        let Some(spell) = prog.spell(card, face) else {
            continue;
        };
        memo.way = Some(Way::Yard(FACE + face, YARD));
        let ok = printed_testable(cx, seat, (slot, card), &spell, memo, true, face);
        memo.way = None;
        if ok.unwrap_or(false) && !sink.push(code(class::CAST, operand(slot, FACE + face, YARD))) {
            return false;
        }
    }
    true
}
