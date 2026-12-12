//! `gx-core::control::cast::origin::top_permit::any_type`: a permission to spend
//! mana of any type on a spell (CR 609.4b).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::player_rule::{kind, permit};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Program;

use super::{Permits, gather, generic, listed, passes};
use crate::control::cast::Listing;
use crate::control::{Ctx, GameStore, StepError};

/// Whether `seat` may spend mana of any type on the spell `card` (CR 609.4b):
/// a `SPEND_ANY_TYPE` rule over it, or the any-type bit of a top permission
/// over it, from any zone: the front lowers a permanent's one static that both
/// lets creature spells be cast from the top and lets mana of any type pay for
/// creature spells to that permission, and the second half is not limited to
/// the top card.
pub(in crate::control::cast) fn spends_any<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
) -> Result<bool, StepError> {
    let p = gather(cx, seat)?;
    Ok(any_type(cx.env.derive.prog, cx.g, seat, card, &p))
}

/// [`spends_any`] under the permissions `p`.
fn any_type<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    card: u16,
    p: &Permits,
) -> bool {
    p.of_kind(kind::SPEND_ANY_TYPE)
        .any(|s| passes(prog, g, seat, card, None, s))
        || p.of_kind(kind::PLAY_FROM_TOP)
            .any(|s| s.n & permit::ANY_MANA != 0 && passes(prog, g, seat, card, None, s))
}

/// `spell` priced as the printed listing tests it: with every coloured pip
/// made generic when `seat` may spend mana of any type on `card` (CR 609.4b),
/// else `None`. One flag read for a program with no play permission.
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
    if !cx.env.derive.prog.has_play_permits() || !listed_spends_any(cx, memo, seat, card)? {
        return Ok(None);
    }
    let mut out = *spell;
    out.cost = generic(out.cost);
    Ok(Some(out))
}

/// [`spends_any`] under the permissions the listing holds. Out of line, so the
/// listing of a program with no play permission keeps no room for them.
#[inline(never)]
fn listed_spends_any<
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
) -> Result<bool, StepError> {
    let p = listed(cx, memo, seat)?;
    Ok(any_type(cx.env.derive.prog, cx.g, seat, card, &p))
}
