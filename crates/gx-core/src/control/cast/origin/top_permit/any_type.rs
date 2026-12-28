//! `gx-core::control::cast::origin::top_permit::any_type`: a permission to spend
//! mana of any type or colour on a spell (CR 609.4b).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use core::ops::ControlFlow;

use gx_prog::player_rule::{PlayerRule, kind, permit};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, Program, ViewId};

use super::{Kinds, Src, each_listed, each_walk, generic, passes};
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
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return Ok(Spend::No);
    }
    cx.pull(ViewId::Chars)?;
    let mut out = Spend::No;
    let _ = each_walk(prog, cx.g, &cx.d.view(), seat, is_spend, |g, s| {
        fold_spend(prog, g, seat, card, s, &mut out)
    });
    Ok(out)
}

fn is_spend(r: &PlayerRule) -> bool {
    r.kind == kind::SPEND_ANY_TYPE
        || (r.kind == kind::PLAY_FROM_TOP && r.n & (permit::ANY_MANA | permit::ANY_COLOUR) != 0)
}

fn fold_spend<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    card: u16,
    s: &Src,
    out: &mut Spend,
) -> ControlFlow<()> {
    let how = if s.kind == kind::SPEND_ANY_TYPE {
        Spend::Type
    } else {
        Spend::of(s.n & permit::ANY_MANA != 0, s.n & permit::ANY_COLOUR != 0)
    };
    if how > *out && passes(prog, g, seat, card, None, s) {
        *out = how;
        if *out == Spend::Type {
            return ControlFlow::Break(());
        }
    }
    ControlFlow::Continue(())
}

/// [`spends`] under the permissions the listing holds, skipping when `kinds` has none.
pub(super) fn spend_listed_if<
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
    kinds: Kinds,
) -> Spend {
    if !kinds.has(Kinds::SPEND) {
        return Spend::No;
    }
    let prog = cx.env.derive.prog;
    let mut out = Spend::No;
    let _ = each_listed(cx, memo, seat, is_spend, |g, s| {
        fold_spend(prog, g, seat, card, s, &mut out)
    });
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
    if memo.sources(cx, seat)?.is_empty() {
        return Ok(Spend::No);
    }
    let prog = cx.env.derive.prog;
    let mut out = Spend::No;
    let _ = each_listed(cx, memo, seat, is_spend, |g, s| {
        fold_spend(prog, g, seat, card, s, &mut out)
    });
    Ok(out)
}
