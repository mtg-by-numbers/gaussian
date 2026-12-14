//! `gx-core::control::cast::origin::top_permit::lands`: the lands a static play
//! permission lets a seat play (CR 305.1, 305.2, 305.3, 401.5, 601.3).
//!
//! The library's top card, when a [`kind::PLAY_FROM_TOP`] rule's filter passes
//! it, and the graveyard: every land card of it under a
//! [`kind::PLAY_FROM_GRAVE_PER_TYPE`] rule, and each land card a
//! [`kind::PLAY_LANDS_FROM_GRAVE`] rule's filter passes. The play is the
//! turn's land play: `control::land` asks [`lands`] and [`land_ok`] after its
//! own checks (main phase, empty stack, priority, the turn's count), so a
//! second permission gives no second play.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::player_rule::{kind, permit};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::Buffer;

use super::{LAND_BIT, TYPES, gather, passes, spent};
use crate::control::cast::SlotWalk;
use crate::control::{Ctx, GameStore, StepError};

/// Adds to `walk` the lands `seat` may play by a static permission: the
/// library's top card when a rule's filter passes it, each land card of the
/// graveyard with the per-type permission, and each one a graveyard rule's
/// filter passes (CR 305.1, 305.2).
pub(in crate::control) fn lands<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    walk: &mut SlotWalk,
) -> Result<(), StepError> {
    let p = gather(cx, seat)?;
    if p.n == 0 {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let n = usize::from(seat);
    let land = |card: u16| prog.face(card, 0).types & ty::LAND != 0;
    let top_land = {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::library(n))
            .first()
            .copied()
            .and_then(|s| r.slots.get(usize::from(s)).map(|x| (s, x.card)))
            .filter(|&(_, card)| land(card))
    };
    if let Some((s, card)) = top_land {
        let entry = chars::get(&cx.d.view(), usize::from(s));
        // CR 305.9: a cast permission never offers a land.
        if p.of_kind(kind::PLAY_FROM_TOP)
            .filter(|src| {
                src.n & permit::LANDS != 0
                    || gx_state::mutant::on("permit-top-land-ignores-cast-only")
            })
            .any(|src| passes(prog, cx.g, seat, card, entry, src))
        {
            walk.insert(s);
        }
    }
    // CR 305.2, 601.3: the per-type permission gives one land each turn; a
    // source whose land bit is spent offers none.
    let used = spent(cx.g, &p);
    let all = per_type_open(&p, &used);
    if !all && !p.any(kind::PLAY_LANDS_FROM_GRAVE) {
        return Ok(());
    }
    let mut i = 0;
    loop {
        let found = {
            let r = cx.g.regions();
            let yard = zone::segment(r.order, r.zones, r.index, zone::graveyard(n));
            let Some(&s) = yard.get(i) else { break };
            r.slots
                .get(usize::from(s))
                .filter(|x| x.status & (status::TOKEN | status::COPY) == 0 && land(x.card))
                .map(|x| (s, x.card))
        };
        i += 1;
        let Some((s, card)) = found else { continue };
        // CR 305.2: the filter names the lands; no allowance is spent, the
        // turn's land plays are the only limit.
        let entry = chars::get(&cx.d.view(), usize::from(s));
        // The wrong engine offers every graveyard land.
        if all
            || gx_state::mutant::on("permit-yard-land-ignores-filter")
            || p.of_kind(kind::PLAY_LANDS_FROM_GRAVE)
                .any(|src| passes(prog, cx.g, seat, card, entry, src))
        {
            walk.insert(s);
        }
    }
    Ok(())
}

/// Whether the card in `slot` is a land `seat` may play by a static
/// permission now ([`lands`]).
pub(in crate::control) fn land_ok<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    if !cx.env.derive.prog.has_play_permits() {
        return Ok(false);
    }
    let mut walk = SlotWalk::empty();
    lands(cx, seat, &mut walk)?;
    let mut at = walk;
    while let Some(s) = at.pop() {
        if s == slot {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a per-type source of `p` has not yet given its land this turn.
fn per_type_open(p: &super::Permits, used: &[(ObjRef, u16)]) -> bool {
    p.of_kind(kind::PLAY_FROM_GRAVE_PER_TYPE).any(|s| {
        used.iter()
            .find(|(o, _)| *o == s.obj)
            .is_none_or(|&(_, v)| v & LAND_BIT == 0)
    })
}

/// Spends the per-type permission's land for the land play of the card in
/// `slot` just begun (CR 305.2, 601.3): a graveyard land no filter rule
/// admits takes the land bit of the first source with it unspent. Turn end
/// frees the row (CR 514.2).
pub(in crate::control) fn spend_land<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<(), StepError> {
    if !cx.env.derive.prog.has_play_permits() {
        return Ok(());
    }
    let n = usize::from(seat);
    let Some(card) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .filter(|x| x.zone == zone::graveyard(n))
            .map(|x| x.card)
    else {
        return Ok(());
    };
    let p = gather(cx, seat)?;
    if p.n == 0 || gx_state::mutant::on("permit-grave-land-unspent") {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let entry = chars::get(&cx.d.view(), usize::from(slot));
    if p.of_kind(kind::PLAY_LANDS_FROM_GRAVE)
        .any(|src| passes(prog, cx.g, seat, card, entry, src))
    {
        return Ok(());
    }
    let used = spent(cx.g, &p);
    let Some((obj, value)) = p.of_kind(kind::PLAY_FROM_GRAVE_PER_TYPE).find_map(|s| {
        let v = used
            .iter()
            .find(|(o, _)| *o == s.obj)
            .map_or(0, |&(_, v)| v);
        (v & LAND_BIT == 0).then_some((s.obj, v | LAND_BIT))
    }) else {
        return Ok(());
    };
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(obj.to_u32())
        .with_b(u32::from(TYPES) | (u32::from(value) << 16));
    cx.emit_with(&ev, &[])?;
    Ok(())
}
