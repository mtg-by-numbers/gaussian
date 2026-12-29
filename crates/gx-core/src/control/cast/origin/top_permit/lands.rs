//! `gx-core::control::cast::origin::top_permit::lands`: the lands a static play
//! permission lets a seat play (CR 305.1, 305.2, 305.3, 401.5, 601.3).
//!
//! The library's top card, when a [`kind::PLAY_FROM_TOP`] rule's filter passes
//! it, and the graveyard: every land card of it under a
//! [`kind::PLAY_FROM_GRAVE_PER_TYPE`] rule, and each land card a
//! [`kind::PLAY_LANDS_FROM_GRAVE`] rule's filter passes, or a [`kind::PLAY_LIMITED`] rule's whose one use
//! is for a land or a spell. The play is the
//! turn's land play: `control::land` asks [`lands`] and [`land_ok`] after its
//! own checks (main phase, empty stack, priority, the turn's count), so a
//! second permission gives no second play.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use core::ops::ControlFlow;

use gx_prog::player_rule::{PlayerRule, kind, limited, permit};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::{LAND_BIT, Src, TYPES, each_turn, each_walk, passes_at, spent_of};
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

fn is_land_permit(r: &PlayerRule, top_cast_ok: bool) -> bool {
    matches!(
        r.kind,
        kind::PLAY_FROM_GRAVE_PER_TYPE | kind::PLAY_LANDS_FROM_GRAVE
    ) || limited_lands(r)
        || (r.kind == kind::PLAY_FROM_TOP && (r.n & permit::LANDS != 0 || top_cast_ok))
}

/// Whether `r` lets a land be played with its one use each turn: [`each_turn`]'s other half (CR 601.1a).
fn limited_lands(r: &PlayerRule) -> bool {
    r.kind == kind::PLAY_LIMITED && limited::lands(r.n)
}

/// Whether the use `src` gives a land this turn is left: always, but for a limited one. A land is played in
/// its player's own turn only (CR 305.1), so "during each of your turns" holds.
fn unspent<G: EmitStore + ?Sized>(g: &mut G, src: &Src) -> bool {
    // Engine point (CR 601.3): wrong, a land may be played after its one use is spent.
    src.kind != kind::PLAY_LIMITED
        || spent_of(g, src.obj) & each_turn::bit(src.idx) == 0
        || gx_state::mutant::on("limited-land-after-its-use")
}

/// [`lands`] with one of the faces `mask` up: a modal two-faced card is judged by the face it
/// would be played as, not by its front, whatever its characteristics there are (CR 712.12).
fn offered<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mask: u8,
    walk: &mut SlotWalk,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return Ok(());
    }
    let n = usize::from(seat);
    let faced = prog.features().faces && !back_kept();
    let (top_land, has_grave) = {
        let r = cx.g.regions();
        let top = zone::segment(r.order, r.zones, r.index, zone::library(n))
            .first()
            .copied()
            .and_then(|s| r.slots.get(usize::from(s)).map(|x| (s, x.card)))
            .map(|(s, card)| (s, card, land_faces(prog, faced, card) & mask))
            .filter(|&(_, _, faces)| faces != 0);
        (
            top,
            !zone::segment(r.order, r.zones, r.index, zone::graveyard(n)).is_empty(),
        )
    };
    if top_land.is_none() && !has_grave {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let top_entry = top_land.and_then(|(s, _, _)| chars::get(&v, usize::from(s)));
    // CR 305.9: a cast permission never offers a land.
    let top_cast_ok = gx_state::mutant::on("permit-top-land-ignores-cast-only");
    // The wrong engine offers every graveyard land.
    let yard_any = gx_state::mutant::on("permit-yard-land-ignores-filter");
    let (mut top_hit, mut grave_all) = (top_land.is_none(), false);
    let _ = each_walk(
        prog,
        cx.g,
        &v,
        seat,
        |r| is_land_permit(r, top_cast_ok),
        |g, src| {
            match src.kind {
                kind::PLAY_FROM_TOP
                    if !top_hit
                        && let Some((s, card, faces)) = top_land
                        && passes_any(prog, g, seat, (s, card, faces), top_entry, src) =>
                {
                    walk.insert(s);
                    top_hit = true;
                }
                kind::PLAY_FROM_GRAVE_PER_TYPE
                    if has_grave && !grave_all && spent_of(g, src.obj) & LAND_BIT == 0 =>
                {
                    grave_all = true;
                }
                kind::PLAY_LANDS_FROM_GRAVE | kind::PLAY_LIMITED
                    if has_grave && !grave_all && unspent(g, src) =>
                {
                    if yard_any {
                        grave_all = true;
                    } else {
                        add_grave_lands(prog, g, &v, seat, (faced, mask), Some(src), walk);
                    }
                }
                _ => {}
            }
            if top_hit && (grave_all || !has_grave) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        },
    );
    if grave_all {
        add_grave_lands(prog, cx.g, &v, seat, (faced, mask), None, walk);
    }
    Ok(())
}

/// Inserts `seat`'s graveyard land cards (all if `src` is `None`, else those passing `src`).
fn add_grave_lands<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    (faced, mask): (bool, u8),
    src: Option<&Src>,
    walk: &mut SlotWalk,
) {
    let n = usize::from(seat);
    let mut i = 0;
    loop {
        let found = {
            let r = g.regions();
            let Some(&s) = zone::segment(r.order, r.zones, r.index, zone::graveyard(n)).get(i)
            else {
                break;
            };
            r.slots
                .get(usize::from(s))
                .filter(|x| x.status & (status::TOKEN | status::COPY) == 0)
                .map(|x| (s, x.card, land_faces(prog, faced, x.card) & mask))
                .filter(|&(_, _, faces)| faces != 0)
        };
        i += 1;
        let Some((s, card, faces)) = found else {
            continue;
        };
        if src.is_none_or(|src| {
            passes_any(
                prog,
                g,
                seat,
                (s, card, faces),
                chars::get(v, usize::from(s)),
                src,
            )
        }) {
            walk.insert(s);
        }
    }
}

/// Whether one of the faces `faces` of `card` passes the filter of `src`. `entry` is the card's
/// derived entry, its front face's (CR 712.8a), so the back is read as printed.
fn passes_any<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    (slot, card, faces): (u16, u16, u8),
    entry: Option<ChEntry>,
    src: &Src,
) -> bool {
    (0..2).any(|f| {
        let entry = entry.filter(|_| f == 0);
        faces & 1 << f != 0 && passes_at(prog, g, seat, (slot, card, f), entry, src)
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

/// The most uses one land is offered with.
const MOST: usize = 8;

/// The uses that differ for the land play of one card, each the source and its row once spent: the land
/// of a per-type permission, or the one use of a limited one. None when a permission without a limit
/// covers it. A use is another when its rule or what is left of its source is: the player says which one
/// is taken (CR 601.3, 305.2).
#[derive(Clone, Copy)]
pub(in crate::control) struct Uses([(Src, u16); MOST], usize);

impl Uses {
    /// How many there are to choose from.
    pub(in crate::control) const fn len(&self) -> usize {
        self.1
    }
}

/// [`Uses`] of the land in `slot` with face `face` up.
pub(in crate::control) fn uses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Result<Uses, StepError> {
    let mut out = Uses([(Src::NONE, 0); MOST], 0);
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() || gx_state::mutant::on("permit-grave-land-unspent") {
        return Ok(out);
    }
    let yard = zone::graveyard(usize::from(seat));
    let Some(card) = (cx.g.regions().slots.get(usize::from(slot)))
        .filter(|x| x.zone == yard)
        .map(|x| x.card)
    else {
        return Ok(out);
    };
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let entry = chars::get(&v, usize::from(slot));
    let free = each_walk(
        prog,
        cx.g,
        &v,
        seat,
        |r| r.kind != kind::PLAY_FROM_TOP && is_land_permit(r, false),
        |g, src| {
            let bit = match src.kind {
                kind::PLAY_FROM_GRAVE_PER_TYPE => LAND_BIT,
                _ if !passes_any(prog, g, seat, (slot, card, 1 << face), entry, src) => {
                    return ControlFlow::Continue(());
                }
                kind::PLAY_LIMITED => each_turn::bit(src.idx),
                _ => return ControlFlow::Break(()),
            };
            let row = spent_of(g, src.obj);
            let Uses(list, n) = &mut out;
            let same = |(s, u): &(Src, u16)| {
                (s.card, s.face, s.idx, *u) == (src.card, src.face, src.idx, row | bit)
            };
            if row & bit == 0
                && !list.iter().take(*n).any(same)
                && let Some(to) = list.get_mut(*n)
            {
                *to = (*src, row | bit);
                *n += 1;
            }
            ControlFlow::Continue(())
        },
    )
    .is_break();
    if free {
        out.1 = 0;
    }
    // Engine point (CR 601.3): wrong, the first permission is used and the player is not asked.
    if gx_state::mutant::on("land-permission-not-asked") {
        out.1 = out.1.min(1);
    }
    Ok(out)
}

/// Spends the use `k` of [`uses`] for the land play of the card in `slot`, its face `face` up, just begun
/// (CR 305.2, 601.3). Turn end frees the row (CR 514.2). `false` when there is no such use to choose.
pub(in crate::control) fn spend_land<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
    k: usize,
) -> Result<bool, StepError> {
    let Uses(list, n) = uses(cx, seat, at)?;
    let Some(&(src, row)) = list.iter().take(n).nth(k) else {
        return Ok(k == 0);
    };
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(src.obj.to_u32())
        .with_b(u32::from(TYPES) | (u32::from(row) << 16));
    cx.emit_with(&ev, &[])?;
    Ok(true)
}
