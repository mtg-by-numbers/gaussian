//! The cast restrictions "only from the caster's `n`-th turn on" (CR 601.3,
//! 117.1a) and "only during the declare attackers step and only if you've been
//! attacked this step" (CR 601.3, 508.1), as a face's casting records name
//! them, read by `castable_card` in the parent module.

use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;

use super::super::{Ctx, GameStore, StepError};
use super::Listing;
use crate::control::step::id;

/// The first turn this face may be cast from (the largest turn bound among its
/// casting records, 0 for none) and whether one holds the cast to the step in
/// which the caster was attacked. Cold: only a program with a
/// casting record reaches it, and a program without one never pays for it.
#[cold]
#[inline(never)]
fn bounds(prog: &dyn gx_view::derive::Program, card: u16, face: u8) -> (u8, bool) {
    chars::casting_active(prog, card, face).fold((0, false), |(n, at), c| {
        (n.max(c.after_turn()), at || c.when_attacked())
    })
}

/// Whether a creature was declared as an attacker against `seat` in the
/// declare attackers step that runs now (CR 508.1, 508.6): read from the
/// declaration's memory ([`crate::marks::link::ATTACKED_SEATS`]), which does
/// not ask the attacker, so one that left the battlefield or the combat still
/// counts (CR 400.7, 506.4); one put onto the battlefield attacking (CR 508.4)
/// and an attack on a planeswalker or a battle write none.
#[cold]
#[inline(never)]
fn attacked_now<G: GameStore>(g: &mut G, seat: u8) -> bool {
    let r = g.regions();
    let any_step = gx_state::mutant::on("cast-when-attacked-any-step");
    if r.turn_plan.cursor != id::ATTACKERS && !any_step {
        return false;
    }
    if gx_state::mutant::on("cast-when-attacked-any-seat") {
        return true;
    }
    // Wrong on purpose under a mutant: only the attackers still on the
    // battlefield are asked.
    if gx_state::mutant::on("cast-when-attacked-permanents-only") {
        return r
            .facts
            .iter()
            .any(|&w| facts::get(w, facts::ATTACKED_SEAT) == u64::from(seat) + 1);
    }
    // Wrong on purpose under a mutant: the step of the declaration is not asked.
    let step = (!any_step).then_some(r.turn_plan.step_no);
    crate::marks::attacked_in_step(g, seat, step)
}

/// Whether `seat` may cast the card in `slot` now, by the face's cast
/// restrictions (CR 601.3, 117.1a, 508.1): true for a face with none, else
/// only once the seat's own turns begun reach the bound, and only in the step
/// in which the seat was attacked if a record asks for it.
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
    let (n, when_attacked) = bounds(cx.env.derive.prog, card, face);
    if when_attacked && !attacked_now(cx.g, seat) {
        return Ok(false);
    }
    if n == 0 {
        return Ok(true);
    }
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
    gx_view::derive::fresh_or_answered(&*cx.d, gx_view::derive::ViewId::Chars)
}
