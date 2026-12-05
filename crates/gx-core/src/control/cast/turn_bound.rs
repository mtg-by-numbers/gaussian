//! The cast restriction "only from the caster's `n`-th turn on" (CR 601.3,
//! 117.1a): the turn bound a face's casting records name, read by
//! `castable_card` in the parent module.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;

use super::super::{Ctx, GameStore, StepError};
use super::Listing;

/// The first turn this face may be cast from: the largest turn bound among its
/// casting records, `None` when none names one. Cold: only a program with a
/// casting record reaches it, and a program without one never pays for it.
#[cold]
#[inline(never)]
pub(super) fn after_turn(prog: &dyn gx_view::derive::Program, card: u16, face: u8) -> Option<u8> {
    chars::casting_active(prog, card, face)
        .map(|c| c.after_turn())
        .filter(|&n| n != 0)
        .max()
}

/// Whether `seat` may cast the card in `slot` now, by the face's turn bound
/// (CR 601.3, 117.1a): true for a face with no bound, else only once the
/// seat's own turns begun reach it.
pub(super) fn allows<J, L, G, C>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
    face: u8,
) -> Result<bool, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    let Some(n) = after_turn(cx.env.derive.prog, card, face) else {
        return Ok(true);
    };
    Ok(cx
        .g
        .regions()
        .seat_facts
        .get(usize::from(seat))
        .is_some_and(|f| f.turns_taken >= u16::from(n)))
}

/// Whether [`allows`] refuses face `face` of `card` to `seat`, keeping the
/// refusal in `memo.paid` for a later copy of the same card and face.
#[inline]
pub(super) fn refuses<J, L, G, C, const MODS: bool, const FLEX: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (card, face): (u16, u8),
) -> Result<bool, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    if allows(cx, seat, card, face)? {
        return Ok(false);
    }
    memo.paid = Some((card, face, false));
    Ok(true)
}

/// Whether `castable_card` may ask the turn bound after its printed and
/// timing tests rather than before (most cards a listing sees stop at the
/// timing test, and then never read the casting records). Exact when `chars`
/// is fresh: [`allows`] only reads (never an error) and the tests it moves
/// past are pure but for their `Chars` pulls (`legend`'s, and
/// `player_rules::active`'s under `flash::ok`), each a no-op that cannot fail
/// on the fresh view, so every refusal is the same and none can turn into an
/// error. A card the timing test refuses first keeps no `memo.paid`; a later
/// copy is then judged in full (or by the entry an earlier card left, which
/// the memo serves only for its own card and face), to the same answer.
#[inline]
pub(super) fn late<J, L, G, C>(cx: &mut Ctx<'_, '_, J, L, G, C>) -> bool
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    gx_view::derive::fresh_by_mask(&*cx.d, gx_view::derive::ViewId::Chars)
}
