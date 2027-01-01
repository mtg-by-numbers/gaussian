//! `gx-core::control::activate::question::yard`: the mana abilities of a question that count the
//! cards of a graveyard (CR 106.4, 601.2a, 608.2h).
//!
//! They only add ways to pay, and more to try on the same allowance. So the question is read
//! without them, and they are put behind it as rows of their own ([`turn::YARD`]): it is first
//! asked without them, whoever asks, and once more with them ([`Asked::after`]). No answer that is
//! found without them is lost, by the search or for want of room.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use super::*;

/// Whether `ab` is one of these: one `{T}`, no other cost but mana, and an amount that counts cards
/// of a graveyard and nothing else.
pub(super) fn is(ab: &Ability<'_>) -> bool {
    ab.mana && ab.tap && ab.costs.is_empty() && counted::of_yard_alone(ab)
}

/// Puts them behind the question `a` of `seat`, which is read otherwise: what is played is on the
/// stack, and no longer counted (CR 601.2a). Each adds the least that its count can become while
/// paying. `mana` as in `question::closed`.
#[cold]
#[inline(never)]
fn put<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: Option<(u16, &Ability<'_>)>,
    a: &mut Asked,
) -> Result<(), Skip> {
    if unread() {
        return Ok(());
    }
    let Some(gone) = gone(cx, seat, a)? else {
        return Ok(());
    };
    let mut b = *a;
    let mut reads = counted::Reads::new(true, gone, false);
    reads.yard = true;
    if !a.blind {
        b.left &= !left::AMOUNT;
    }
    b.turn = turn::YARD;
    // All with what one payment could take left out of the count: each filter is counted once.
    cx.env.judge.count(true);
    let read = rows(cx, seat, &mut b, &reads);
    cx.env.judge.count(false);
    // That they are too many to hold, say, is no reason to leave out the question without them.
    if read.is_err() {
        return Ok(());
    }
    b.turn = turn::BOTH;
    if gives_up(a) {
        b.left |= left::AMOUNT;
    }
    if let Some((slot, ab)) = mana {
        apart(&mut b, slot, ab);
    }
    b.more = b.facts().uses.len() > a.facts().uses.len();
    b.sort();
    *a = b;
    Ok(())
}

/// [`put`], where there is one.
#[inline(always)]
pub(in crate::control) fn behind<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mana: Option<(u16, &Ability<'_>)>,
    a: &mut Asked,
) -> Result<(), Skip> {
    if a.yards().is_empty() {
        return Ok(());
    }
    put(cx, seat, mana, a)
}

/// What `seat` could take away as it pays `a`, by slot; `None` where a condition or an effect could change
/// with it, or the cost in hand moves something.
pub(super) fn gone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &Asked,
) -> Result<Option<[u32; SLOT_WORDS]>, Skip> {
    if a.moves || a.gives() || steady::turns(cx, seat, a) {
        return Ok(None);
    }
    let gone = leaving(a);
    let held = gone != [0; SLOT_WORDS]
        && holding(
            cx,
            seat,
            super::super::super::question::given::Told::default(),
        )?
        .iter()
        .zip(&gone)
        .any(|(h, g)| h & g != 0);
    Ok((!held).then_some(gone))
}

/// Adds the rows of the abilities to `b`.
pub(super) fn rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    b: &mut Asked,
    reads: &counted::Reads,
) -> Result<(), Skip> {
    let of = *b;
    for &slot in of.yards() {
        let mut want = mana_mask(cx, slot)?;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let ab = ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
            if let Some(ab) = ab.filter(is) {
                source_of(cx, (seat, slot, i), &ab, b, Some(reads))?;
            }
        }
    }
    Ok(())
}
