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
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program};

use super::{LAND_BIT, Src, TYPES, gather, passes_face, spent};
use crate::control::cast::SlotWalk;
use crate::control::land::{back_kept, land_faces};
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
    offered(cx, seat, FACES, walk)
}

/// Both faces of a card ([`land_faces`]).
const FACES: u8 = 3;

/// [`lands`] with one of the faces `mask` up: a modal two-faced card is judged by the face it
/// would be played as, not by its front, whatever its characteristics there are (CR 712.12).
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mask: u8,
    walk: &mut SlotWalk,
) -> Result<(), StepError> {
    let p = gather(cx, seat)?;
    if p.n == 0 {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let n = usize::from(seat);
    let faced = prog.features().faces && !back_kept();
    let land = |card: u16| land_faces(prog, faced, card) & mask;
    let top_land = {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::library(n))
            .first()
            .copied()
            .and_then(|s| r.slots.get(usize::from(s)).map(|x| (s, x.card)))
            .filter(|&(_, card)| land(card) != 0)
    };
    if let Some((s, card)) = top_land {
        let entry = chars::get(&cx.d.view(), usize::from(s));
        // CR 305.9: a cast permission never offers a land.
        if p.of_kind(kind::PLAY_FROM_TOP)
            .filter(|src| {
                src.n & permit::LANDS != 0
                    || gx_state::mutant::on("permit-top-land-ignores-cast-only")
            })
            .any(|src| passes_any(prog, cx.g, seat, (card, land(card)), entry, src))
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
                .filter(|x| x.status & (status::TOKEN | status::COPY) == 0 && land(x.card) != 0)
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
                .any(|src| passes_any(prog, cx.g, seat, (card, land(card)), entry, src))
        {
            walk.insert(s);
        }
    }
    Ok(())
}

/// Whether one of the faces `faces` of `card` passes the filter of `src`. `entry` is the card's
/// derived entry, its front face's (CR 712.8a), so the back is read as printed.
fn passes_any<G: GameStore>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    (card, faces): (u16, u8),
    entry: Option<ChEntry>,
    src: &Src,
) -> bool {
    (0..2).any(|f| {
        let entry = entry.filter(|_| f == 0);
        faces & 1 << f != 0 && passes_face(prog, g, seat, (card, f), entry, src)
    })
}

/// Whether the card in `slot` is a land `seat` may play with face `face` up by a static
/// permission now ([`lands`]).
pub(in crate::control) fn land_ok<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Result<bool, StepError> {
    if !cx.env.derive.prog.has_play_permits() {
        return Ok(false);
    }
    let mut walk = SlotWalk::empty();
    offered(cx, seat, 1 << face, &mut walk)?;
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
/// `slot`, its face `face` up, just begun (CR 305.2, 601.3): a graveyard land no filter rule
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
    (slot, face): (u16, u8),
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
        .any(|src| passes_any(prog, cx.g, seat, (card, 1 << face), entry, src))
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
