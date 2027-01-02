//! `gx-core::control::cast::origin::top_permit::any_type`: a permission to spend
//! mana of any type or colour on a spell (CR 609.4b).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use core::ops::ControlFlow;

use gx_prog::player_rule::{PlayerRule, kind, permit};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone;
use gx_view::derive::{Buffer, Program, ViewId};

use super::super::exile_permit;
use super::{Src, each_listed, each_walk, passes_face};
use crate::control::cast::origin::spend::Spend;
use crate::control::cast::{Listing, costmods};
use crate::control::{Ctx, GameStore, StepError};

/// A spell as a rule about mana asks for it: the card, the face it is cast with (one half of a card
/// is asked for alone, CR 601.3e, 715.3a), and what it is where the printed face does not say it (CR 613.1).
type Asked = (u16, u8, Option<ChEntry>);

/// How `seat` may spend mana on what lies in `slot`, cast as its face `face`, or on the spell there (CR
/// 609.4b): as a rule over it says, and as the permission that it is held under, or was cast by, does.
/// Every price of a cast asks here, or in [`listed`], and says it with the total in `admit`
/// ([`Spend::admit`]): the cost and what lowers it stay as they are (CR 601.2f).
pub(in crate::control::cast) fn how<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Result<Spend, StepError> {
    let r = cx.g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return Ok(Spend::No);
    };
    let (card, cast) = (s.card, s.zone == zone::stack(r.n));
    let by = if cast {
        exile_permit::paid_any(cx.g, slot)
    } else {
        exile_permit::held_any(cx, seat, (slot, face)).max(let_by_effect(cx))
    };
    let prog = cx.env.derive.prog;
    if by == Spend::Type || !prog.has_play_permits() {
        return Ok(by);
    }
    let of = asked(cx, seat, (slot, card, face));
    cx.pull(ViewId::Chars)?;
    let mut out = by;
    let _ = each_walk(prog, cx.g, &cx.d.view(), seat, is_spend, |g, s| {
        fold_spend(prog, g, seat, of, s, &mut out)
    });
    Ok(out)
}

/// Marks the permanents of `seat` with a rule about how mana may be spent on spells: one that leaves takes
/// it with it (CR 609.4b, 611.3b).
pub(in crate::control) fn sources<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mut mark: impl FnMut(u16),
) {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return;
    }
    let _ = each_walk(prog, cx.g, &cx.d.view(), seat, is_spend, |_, s| {
        mark(s.obj.slot);
        ControlFlow::<()>::Continue(())
    });
}

/// How the effect that lets a card be cast as it resolves lets mana be spent on it, while that cast is asked about (CR
/// 608.2g, 609.4b).
pub(in crate::control::cast) fn let_by_effect<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &Ctx<'_, '_, J, L, G, C>,
) -> Spend {
    // Engine point (CR 609.4b): wrong, an effect that lets a card be cast so leaves its mana as it is.
    if gx_state::mutant::on("effect-leave-to-spend-forgotten") {
        return Spend::No;
    }
    cx.env.spend_for
}

/// The spell `(slot, card, face)` of `seat` as a rule about mana asks for it.
fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
) -> Asked {
    // Engine point (CR 716.3): wrong, the rule is asked of the front, whatever face is cast.
    let front = gx_state::mutant::on("any-mana-asks-the-front");
    let face = if front { 0 } else { face };
    (card, face, costmods::as_spell(cx, seat, (slot, face), None))
}

/// [`how`] of the caster of spell `o`.
pub(in crate::control::cast) fn on_stack<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<Spend, StepError> {
    let r = cx.g.regions();
    let s = r.slots.get(usize::from(o.slot));
    match s.map(|s| (s.controller(), s.face)) {
        Some((seat, face)) => how(cx, seat, (o.slot, face)),
        None => Ok(Spend::No),
    }
}

/// A `SPEND_ANY_TYPE` rule, or a top permission with the any-type or any-colour bit, over a spell from any
/// zone: the front lowers a permanent's one static that both
/// lets creature spells be cast from the top and lets mana of any type pay for
/// creature spells to that permission, and the second half is not limited to
/// the top card.
fn is_spend(r: &PlayerRule) -> bool {
    r.kind == kind::SPEND_ANY_TYPE
        || (r.kind == kind::PLAY_FROM_TOP && r.n & (permit::ANY_MANA | permit::ANY_COLOUR) != 0)
}

fn fold_spend<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    (card, face, entry): Asked,
    s: &Src,
    out: &mut Spend,
) -> ControlFlow<()> {
    let how = if s.kind == kind::SPEND_ANY_TYPE {
        Spend::Type
    } else {
        Spend::of(s.n & permit::ANY_MANA != 0, s.n & permit::ANY_COLOUR != 0)
    };
    if how > *out && passes_face(prog, g, seat, (card, face), entry, s) {
        *out = how;
        if *out == Spend::Type {
            return ControlFlow::Break(());
        }
    }
    ControlFlow::Continue(())
}

/// [`how`] for the card `(slot, card, face)` as a listing asks it: the rules it keeps, and the permission of the
/// cast that it tests (`Listing::held`). One flag read for a program with no play permission.
#[inline]
pub(in crate::control::cast) fn listed<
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
    at: (u16, u16, u8),
) -> Result<Spend, StepError> {
    if !cx.env.derive.prog.has_play_permits() {
        return Ok(memo.held);
    }
    Ok(memo.held.max(listed_spends(cx, memo, seat, at)?))
}

/// What the rules say in [`listed`]. Out of line, so the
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
    at: (u16, u16, u8),
) -> Result<Spend, StepError> {
    if memo.sources(cx, seat)?.is_empty() {
        return Ok(Spend::No);
    }
    let prog = cx.env.derive.prog;
    let mut out = Spend::No;
    let of = asked(cx, seat, at);
    let _ = each_listed(cx, memo, seat, is_spend, |g, s| {
        fold_spend(prog, g, seat, of, s, &mut out)
    });
    Ok(out)
}
