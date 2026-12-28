//! `gx-core::control::cast::origin::top_permit::any_type`: a permission to spend
//! mana of any type or colour on a spell (CR 609.4b).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::player_rule::{kind, permit};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::{Permits, gather, generic, listed, passes};
use crate::control::cast::Listing;
use crate::control::cast::origin::spend::Spend;
use crate::control::{Ctx, GameStore, StepError};

/// How `seat` may spend mana on the spell `card` (CR 609.4b): a
/// `SPEND_ANY_TYPE` rule over it, or the any-type or any-colour bit of a top
/// permission over it, from any zone: the front lowers a permanent's one static that both
/// lets creature spells be cast from the top and lets mana of any type pay for
/// creature spells to that permission, and the second half is not limited to
/// the top card.
pub(in crate::control::cast) fn spends<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
) -> Result<Spend, StepError> {
    let p = gather(cx, seat)?;
    Ok(spend_of(cx.env.derive.prog, cx.g, seat, card, &p))
}

/// [`spends`] under the permissions `p`.
pub(super) fn spend_of<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    card: u16,
    p: &Permits,
) -> Spend {
    let mut out = Spend::No;
    for s in p.of_kind(kind::SPEND_ANY_TYPE) {
        if passes(prog, g, seat, card, None, s) {
            out = Spend::Type;
        }
    }
    for s in p.of_kind(kind::PLAY_FROM_TOP) {
        let how = Spend::of(s.n & permit::ANY_MANA != 0, s.n & permit::ANY_COLOUR != 0);
        if how > out && passes(prog, g, seat, card, None, s) {
            out = how;
        }
    }
    out
}

/// `spell` priced as the printed listing tests it: with the pips made generic
/// that `seat`'s permission to spend mana as another reaches on `card` (CR
/// 609.4b), else `None`. One flag read for a program with no play permission.
pub(in crate::control::cast) fn listed_any<
    'a,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    card: u16,
    spell: &gx_prog::spell::Spell<'a>,
) -> Result<Option<gx_prog::spell::Spell<'a>>, StepError> {
    if !cx.env.derive.prog.has_play_permits() {
        return Ok(None);
    }
    let how = listed_spends(cx, memo, seat, card)?;
    if !how.any() {
        return Ok(None);
    }
    let mut out = *spell;
    out.cost = generic(out.cost, how);
    Ok(Some(out))
}

/// [`spends`] under the permissions the listing holds. Out of line, so the
/// listing of a program with no play permission keeps no room for them.
#[inline(never)]
fn listed_spends<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    card: u16,
) -> Result<Spend, StepError> {
    let p = listed(cx, memo, seat)?;
    Ok(spend_of(cx.env.derive.prog, cx.g, seat, card, &p))
}
