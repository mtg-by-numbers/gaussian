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

use gx_prog::spell::FlexPip;

use super::packed::loss::Terms;
use super::packed::{self, Left, OTHER, Of, Price, steps};
use super::*;
use crate::control::real;
use crate::legal::{class, code};
use crate::payment::search::Answer as Told;

/// What is known of a cast that is not begun, besides its code.
#[derive(Clone, Copy, Default)]
pub(in crate::control) struct With {
    /// The least X that its targets and the rules leave (CR 107.3a, 601.2c).
    pub x: u8,
    /// Its total, where that is not the one it has as it stands: a target makes it cheaper, or a mode is in it.
    pub total: Option<Pips>,
}

/// The ways to pay the printed cost of a cast: a cost choice has one for each of its records.
const PRINTED: Range<u8> = 0..OTHER;

/// The most ways to pay its symbols a play is asked about with, each a question.
const SYMBOLS: usize = 16;

/// Whether the cast of face `face` of the card in `slot` as `mode` can be paid for. Mode 0 is the
/// printed cast. A cost choice is paid any way. `with`: what else is known of it.
pub(in crate::control) fn cast<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, mode): (u16, u8, u8),
    with: With,
) -> Option<bool> {
    let play = code(class::CAST, cast::operand(slot, face, mode));
    says(cx, seat, (play, with), PRINTED)
}

/// Whether the cast of face `face` of the card in `slot` by its alternative cost can be paid for, or for the `nth`
/// cost that a rule gives, counted from 1 (CR 118.9).
pub(in crate::control) fn alternative<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    nth: u8,
    with: With,
) -> Option<bool> {
    let play = code(class::CAST, cast::operand(slot, face, 0));
    if nth > packed::MOST {
        return None;
    }
    says(
        cx,
        seat,
        (play, with),
        PRINTED.map(|choice| packed::other(nth, choice)),
    )
}

/// Whether the cast of `spell`, face `face` of the card in `slot`, can be paid for. `spell` has the cost of
/// the way it is cast, `symbols` what of it is still to be announced (CR 107.4e, 107.4f, 601.2b), `way` as
/// `required_cost::leg_of` has it. `there`: its own cost can be paid with what is
/// there now. Else it asks for more life, or for more cards of the graveyard, than there are, and a mana
/// ability would have to give some first, which takes a total with mana in it (CR 601.2g, 119.4). `None`:
/// not known. No other answer stands in for this one, so it is asked while a wrong engine is on too, but for one of the
/// count.
#[cold]
#[inline(never)]
pub(in crate::control) fn spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    (spell, symbols, way, there): (&gx_prog::spell::Spell<'_>, &[FlexPip], u8, bool),
) -> Option<bool> {
    if twice::count_alone() {
        return None;
    }
    let id = (slot, card, face);
    let (prices, more) = cast::question::prices(cx, seat, id).ok()??;
    let ways = twice::ways(symbols);
    let mut sure = ways <= SYMBOLS;
    for price in prices {
        for nth in 0..ways.min(SYMBOLS) {
            let mut a = Asked::new();
            (a.spares, a.packed) = (true, true);
            a.symbols = Some(twice::choices(symbols, nth));
            let mut spell = *spell;
            a.add_symbols(symbols.iter().copied(), &mut spell.cost)
                .ok()?;
            let life = u16::try_from(a.owed).unwrap_or(u16::MAX);
            let grants = cast::question::spell(cx, seat, id, (&spell, price, way), &mut a).ok()?;
            let total = a.q.total;
            if total == [0; 8] && life == 0 {
                if there {
                    return Some(true);
                }
                // A target that adds to the cost puts mana into it.
                sure &= !more;
                continue;
            }
            let of = Of::Spell {
                price: Price { total, life },
                admit: a.q.admit,
                way,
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
    }
    sure.then_some(false)
}

/// Whether the cast of face `face` of the card in `slot` can be paid for the `other` way than its printed cost, with a cost
/// choice paid the `choice`-th way (CR 118.9d). As [`spell`]: asked while a wrong engine is on too, but for one of the count.
#[cold]
#[inline(never)]
pub(in crate::control) fn other<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    (other, choice): (cast::Way, u8),
) -> Option<bool> {
    if twice::count_alone() {
        return None;
    }
    let (face, mode, way) = match other {
        cast::Way::Yard(face, mode) => (face, mode, choice),
        cast::Way::Alternative => (face, 0, packed::other(0, choice)),
        cast::Way::Given(_, nth) if nth <= packed::MOST => (face, 0, packed::other(nth, choice)),
        cast::Way::Given(..) => return None,
    };
    let play = code(class::CAST, cast::operand(slot, face, mode));
    each(cx, seat, (play, With::default()), core::iter::once(way))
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
    says(cx, seat, (play, With::default()), 0..1)
}

/// Whether what helps pays for the rest of the cost of ability `i` of the object in `slot`, some of whose generic mana
/// artifacts and creatures can be tapped for (CR 701.67a, 602.2b). No other answer stands in for this one or the
/// next, so they are asked while a wrong engine is on too; one that ends at a limit is a yes, as the payment can be
/// given up and a play that can be paid for never is refused.
#[cold]
#[inline(never)]
pub(in crate::control) fn helped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, i): (u16, u8),
) -> bool {
    let play = code(class::ACTIVATE, activate::operand(slot, i));
    each(cx, seat, (play, With::default()), 0..1) != Some(false)
}

/// Whether `seat` can pay the mana `total` that something asks for as it resolves (CR 118.12), where `admit` says which
/// restricted mana it admits and `help` of its generic mana can be paid by tapping artifacts and creatures (CR
/// 701.67a).
#[cold]
#[inline(never)]
pub(in crate::control) fn asked_for<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (total, admit, help): (Pips, u128, u8),
) -> bool {
    let of = Of::Mana { total, admit, help };
    !steps::ask(cx, seat, of).is_ok_and(|(said, _)| said.told.answer == Told::No)
}

/// Whether the search surely says that `seat` can pay the cost `ab` that an instruction makes, its source in `slot`:
/// asked where a part of it takes cards that are not in the graveyard yet, or a mana ability can give more than was
/// counted (CR 118.12, 601.2g, 601.2h). Its symbols are paid any way (CR 107.4e, 107.4f).
#[cold]
#[inline(never)]
pub(in crate::control) fn made<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
    admit: u128,
) -> bool {
    let (symbols, n) = activate::flex::own_symbols(ab);
    let symbols = symbols.get(..n).unwrap_or(&[]);
    (0..twice::ways(symbols).min(SYMBOLS)).any(|nth| {
        let of = (ab, admit, twice::choices(symbols, nth));
        steps::ask_made(cx, at, of).is_ok_and(|(said, _)| said.told.answer == Told::Yes)
    })
}

/// What the search says of the play `code` with its cost paid one of the `ways`; `None` where it does
/// not know.
#[cold]
#[inline(never)]
fn says<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (code, with): (u32, With),
    ways: impl Iterator<Item = u8>,
) -> Option<bool> {
    // While a wrong engine is on, the count and the judge answer alone: their scenarios test them.
    if packed::window::stands_down() {
        return None;
    }
    gx_state::mutant::trial::asked(code);
    let said = real::within(cx, |cx| Ok(each(cx, seat, (code, with), ways)));
    said.ok().flatten()
}

fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (code, with): (u32, With),
    ways: impl Iterator<Item = u8>,
) -> Option<bool> {
    let mut sure = true;
    for way in ways {
        let mut nth = 0;
        while let Some(symbols) = packed::symbols(cx, seat, (code, way), nth) {
            if nth == SYMBOLS {
                sure = false;
                break;
            }
            nth += 1;
            // The symbols are not in a total that is told.
            if with.total.is_some() && symbols.is_some() {
                sure = false;
                break;
            }
            let of = Of::Play {
                code,
                way,
                symbols,
                x: with.x,
            };
            let terms = Terms {
                price: with.total.map(|total| Price { total, life: 0 }),
                ..Terms::ANY
            };
            match steps::ask_as(cx, seat, of, terms) {
                Ok((said, _)) => match said.told.answer {
                    Told::Yes => return Some(true),
                    Told::No => {}
                    Told::Limit(_) => sure = false,
                },
                // Past the last way; a cost with no choice is paid one way.
                Err(Left::Skip(Skip::NoPlay))
                    if way != 0 && !matches!(packed::of_other(way), Some((_, 0))) =>
                {
                    return sure.then_some(false);
                }
                Err(_) => sure = false,
            }
        }
    }
    sure.then_some(false)
}
