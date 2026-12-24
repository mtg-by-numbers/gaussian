//! `gx-core::control::cast::origin::top_permit::down`: the face-down cast of
//! the library's top card under a permission to cast from there (CR 708.4,
//! 702.37c, 702.168b).
//!
//! A card with morph or disguise may be cast face down from any zone it may be
//! cast from. What the permission is asked about is the face-down spell, a 2/2
//! creature with no name, subtypes, colour or mana cost, not the card's printed
//! face (CR 601.3e, 708.4): a permission for creature spells covers a land card
//! with disguise, one for colourless spells covers every such card, and one for
//! a creature type or for power 4 or greater covers none.
//!
//! The cast is the one a hand offers (mode `FACE_DOWN`), so it costs {3}. Mana
//! of any type changes nothing in it: a generic cost takes any mana already
//! (CR 609.4b, 107.4b).
//!
//! Cost: one program read for a top card with no face-down cast.

use gx_prog::player_rule::{kind, permit};
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Permits, passes, passes_as};
use crate::control::cast::{Listing, costmods, facedown, operand};
use crate::control::{Ctx, GameStore};
use crate::legal::{Sink, class, code};

/// Pushes the face-down cast of the library's top card `(slot, card)` when a
/// permission of `p` covers the face-down spell and its cost is payable now;
/// `false` when the sink is full. It sorts before the cast of the printed face
/// (mode `FACE_DOWN` under [`super::TOP`]'s).
///
/// A permission that grants a keyword to what is cast by it is not read: the
/// grant is the cast's mode ([`super::grant`]), which here is `FACE_DOWN`. Its
/// one card asks for power 4 or greater, which no face-down spell has.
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
    p: &Permits,
) -> bool {
    let prog = cx.env.derive.prog;
    // Engine point (CR 708.4, wrong): the top card is offered no face-down cast.
    if !prog.has_face_down_cast(card) || gx_state::mutant::on("top-permit-face-down-unoffered") {
        return true;
    }
    let profile = prog.face_down_profile(card);
    let spell = costmods::face_candidate(prog, seat, (card, 0), Some(profile), None, false, false);
    // Engine point (CR 601.3e, wrong): the permission is asked about the
    // printed face, not the face-down spell.
    let printed = gx_state::mutant::on("top-permit-face-down-reads-printed");
    let covered = p
        .of_kind(kind::PLAY_FROM_TOP)
        .filter(|s| s.n & permit::GRANT_HASTE == 0)
        .any(|s| {
            if printed {
                passes(prog, cx.g, seat, card, None, s)
            } else {
                passes_as(prog, cx.g, seat, spell, s)
            }
        });
    !covered
        || !facedown::castable(cx, seat, (slot, card), memo)
        || sink.push(code(class::CAST, operand(slot, 0, cast_as::FACE_DOWN)))
}
