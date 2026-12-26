//! `gx-core::control::question::offered`: whether a play that is not begun can be paid for, which
//! decides whether the list of plays has it at all (CR 601.2f to 601.2h, 602.2b, 118.3).
//!
//! The list counts the mana of the board first, and where nothing can be wanted twice that count is
//! the answer. Everywhere else it asks here: the packed search ([`steps::ask`]) is asked for each way
//! to pay the play's cost and its symbols. One yes lists the play, a no to all of them hides it. Only
//! where a question ends at a limit, or cannot be put, there is no answer ([`says`] is `None`) and what
//! the caller had before stands.
//!
//! Each question has all that one question may cost, however many the list asks, and nothing is kept
//! between two of them: what it says of a play does not depend on which is asked about first.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use core::ops::Range;

use super::packed::{self, Left, OTHER, Of, steps};
use super::*;
use crate::control::real;
use crate::legal::{class, code};
use crate::payment::search::Answer as Told;

/// The ways to pay the printed cost of a cast: a cost choice has two.
const PRINTED: Range<u8> = 0..2;

/// The ways to pay the cost of an ability: one that can take objects from two zones has one for each
/// number of them from the battlefield (CR 702.167a).
const DIVIDED: Range<u8> = 0..9;

/// The most ways to pay its symbols a play is asked about with, each a question.
const SYMBOLS: usize = 16;

/// Whether the cast of face `face` of the card in `slot` as `mode` can be paid for. Mode 0 is the
/// printed cast, its cost paid either way.
pub(in crate::control) fn cast<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
) -> Option<bool> {
    let ways = if mode == 0 { PRINTED } else { 0..1 };
    let play = code(class::CAST, cast::operand(slot, face, mode));
    says(cx, seat, play, ways)
}

/// Whether the cast of face `face` of the card in `slot` by its alternative cost can be paid for (CR
/// 118.9).
pub(in crate::control) fn alternative<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Option<bool> {
    let play = code(class::CAST, cast::operand(slot, face, 0));
    says(cx, seat, play, OTHER..OTHER + 1)
}

/// Whether the cast of `spell`, face `face` of the card in `slot`, can be paid for though its own cost asks
/// for more life than there is: a mana ability would have to give some first, which takes a total with
/// mana in it (CR 601.2g, 119.4). `spell` has the cost of the way it is cast; `None`: not known. No other
/// answer stands in for this one, so it is asked while a wrong engine is on too.
#[cold]
#[inline(never)]
pub(in crate::control) fn spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &gx_prog::spell::Spell<'_>,
) -> Option<bool> {
    let id = (slot, card, face);
    let (prices, more) = cast::question::prices(cx, seat, id).ok()??;
    let mut sure = true;
    for price in prices {
        let mut a = Asked::new();
        a.spares = true;
        let grants = cast::question::spell(cx, seat, id, (spell, price), &mut a).ok()?;
        if a.q.total == [0; 8] {
            // A target that adds to the cost puts mana into it.
            sure &= !more;
            continue;
        }
        let of = Of::Life {
            total: a.q.total,
            admit: a.q.admit,
            life: u16::try_from(a.owed).unwrap_or(u16::MAX),
            spell: (slot, card, face, grants),
        };
        // The card is there before a mana ability is used (CR 601.2a, 601.2g), wherever it comes from.
        let said = cast::on_stack::with(cx, (slot, seat, face), |cx| steps::ask(cx, seat, of));
        match said {
            Ok(Some(Ok((said, _)))) => match said.told.answer {
                Told::Yes => return Some(true),
                Told::No => {}
                Told::Limit(_) => sure = false,
            },
            _ => sure = false,
        }
    }
    sure.then_some(false)
}

/// Whether ability `i` of the object in `slot` can be paid for.
pub(in crate::control) fn activation<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
) -> Option<bool> {
    let play = code(class::ACTIVATE, activate::operand(slot, i));
    says(cx, seat, play, DIVIDED)
}

/// What the search says of the play `code` with its cost paid one of the `ways`; `None` where it does
/// not know.
#[cold]
#[inline(never)]
fn says<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    code: u32,
    ways: Range<u8>,
) -> Option<bool> {
    // While a wrong engine is on, the count and the judge answer alone: their scenarios test them.
    if gx_state::mutant::any() {
        return None;
    }
    gx_state::mutant::trial::asked(code);
    let said = real::within(cx, |cx| Ok(each(cx, seat, code, ways)));
    said.ok().flatten()
}

fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    code: u32,
    ways: Range<u8>,
) -> Option<bool> {
    let mut sure = true;
    for way in ways {
        let mut nth = 0;
        while let Some(symbols) = packed::symbols(cx, code, nth) {
            if nth == SYMBOLS {
                sure = false;
                break;
            }
            nth += 1;
            match steps::ask(cx, seat, Of::Play { code, way, symbols }) {
                Ok((said, _)) => match said.told.answer {
                    Told::Yes => return Some(true),
                    Told::No => {}
                    Told::Limit(_) => sure = false,
                },
                // Past the last way; a cost with no choice is paid one way.
                Err(Left::Skip(Skip::NoPlay)) if way != 0 && way != OTHER => {
                    return sure.then_some(false);
                }
                Err(_) => sure = false,
            }
        }
    }
    sure.then_some(false)
}
