//! `gx-core::control::cast::convoke::spent`: the permanents a payment tapped
//! for convoke, improvise or waterbend, which no mana ability may give up afterwards in
//! the same payment (CR 601.2g, 601.2h, 701.67a, 702.51a, 702.126a).
//!
//! Mana abilities are activated before the total cost is paid, and a convoke
//! or improvise tap is part of paying it. A mana ability that sacrifices,
//! exiles or returns such a permanent (its own ability, or another source's
//! chosen leg) would have to come after that tap, which no order allows. A
//! mana ability that leaves the permanent where it is stays offered: making
//! its mana first and tapping after is a legal order.
//!
//! The record is the `CONVOKED` rows (creatures that convoked) and `TAP_PAID` rows
//! (other permanents) of the spell or ability paid for ([`payer`]), read only once the
//! frame's reserve bit says a tap batch was delivered: a payment with no tap reads one byte.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#payment-order-6012h).

use gx_state::event::emit::Regions;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::super::activate::{self, Bar};
use super::super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError, resolve};
use super::super::reserve::tap_paid;
use super::super::stage;
use crate::marks::link::{CONVOKED, TAP_PAID, tag};

/// The object whose rows name what the payment of frame `cf` tapped: the spell, the ability on the stack,
/// or for a cost that an instruction makes the spell or ability that resolves (CR 118.12).
pub(super) fn payer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cf: FrameRef,
) -> u32 {
    if cf.kind == FrameKind::Cast {
        return super::super::obj(cx, cf).to_u32();
    }
    match cx.frame(cf.below).filter(|b| b.kind == FrameKind::Resolve) {
        Some(b) => cx.read(usize::from(b.at) + resolve::OBJ, 4) as u32,
        None => activate::stack_obj(cx, cf).to_u32(),
    }
}

/// [`payer`] of the open payment `cf` where it has tapped permanents for convoke, improvise or
/// waterbend; else 0.
fn frame_owner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cf: FrameRef,
) -> u32 {
    let open = match cf.kind {
        FrameKind::Cast => cf.pc == stage::MANA,
        FrameKind::Activate => cf.pc == activate::stage::MANA,
        _ => false,
    };
    if !open || !tap_paid(cx, cf) {
        return 0;
    }
    // Engine point (CR 601.2g, 601.2h): a permanent tapped to pay may still be
    // given up for mana afterwards.
    if gx_state::mutant::on("tap-paid-given-up-for-mana") {
        return 0;
    }
    payer(cx, cf)
}

/// [`frame_owner`] for a cost walk: the payment open on top of the stack (the
/// window's own listing), or the one a mana ability's `Activate` frame pays
/// for, however many payments further out (CR 605.3a). Never anything else: a
/// spell's own cost legs are paid at other stages, where a convoked permanent
/// may still pay them (CR 601.2h).
pub(crate) fn walk_owner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> u32 {
    match cx.top() {
        Some(top) => owner(cx, top),
        None => 0,
    }
}

/// [`walk_owner`] for the payment of frame `cf`, or the one around it that has tapped some.
pub(in crate::control) fn owner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    mut cf: FrameRef,
) -> u32 {
    let mut spell = frame_owner(cx, cf);
    // Each mana ability is paid inside the one below it.
    while spell == 0 && cf.kind == FrameKind::Activate {
        cf = match cx.frame(cf.below) {
            Some(b) => b,
            None => return 0,
        };
        spell = frame_owner(cx, cf);
        // Engine point (CR 601.2g): wrong, only the payment next to it is read.
        if gx_state::mutant::on("convoke-spent-one-payment-deep") {
            break;
        }
    }
    spell
}

/// The link tag of the object now in `si` (`marks::link::tag`).
fn tag_at<B: ?Sized>(r: &Regions<'_, B>, si: usize) -> Option<u16> {
    let incarnation = r.slots.get(si)?.incarnation;
    let slot = u16::try_from(si).ok()?;
    Some(tag(ObjRef { slot, incarnation }.to_u32()))
}

/// Whether the permanent in `si` is one `owner`'s payment tapped to pay.
pub(crate) fn has<B: ?Sized>(r: &Regions<'_, B>, owner: u32, si: usize) -> bool {
    let Some(want) = tag_at(r, si) else {
        return false;
    };
    crate::marks::used_rows(r.links_free, r.links.len()).any(|i| {
        r.links.get(i).is_some_and(|rec| {
            rec.owner == owner && rec.value == want && matches!(rec.link, CONVOKED | TAP_PAID)
        })
    })
}

/// [`bar`], and with it the life the cast in `cf` still pays after its mana
/// (`costs::owed_life`, CR 119.4, 601.2h).
pub(super) fn owing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cf: FrameRef,
    seat: u8,
) -> Result<Bar, StepError> {
    let life = crate::control::cast::costs::owed_life(cx, cf);
    bar(cx, cf).owing(cx, seat, life)
}

/// What the window of `cf` must not offer once it has tapped permanents to
/// pay: a mana ability that gives one of them up, as its own source or as a
/// chosen cost ([`Bar::spent`]). [`Bar::NONE`] when it has tapped none.
pub(crate) fn bar<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cf: FrameRef,
) -> Bar {
    slots(cx, cf).map_or(Bar::NONE, |set| Bar::spent(&set))
}

/// The permanents that the cast in `cf`, or the one a mana ability in `cf` pays for, tapped to pay
/// ([`owner`]), one bit a slot; `None` when it has tapped none.
pub(in crate::control) fn slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cf: FrameRef,
) -> Option<[u32; activate::SLOT_WORDS]> {
    let owner = owner(cx, cf);
    if owner == 0 {
        return None;
    }
    let mut set = [0u32; activate::SLOT_WORDS];
    let r = cx.g.regions();
    for i in crate::marks::used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i) else {
            continue;
        };
        let si = usize::from(rec.value & 0x0FFF);
        if rec.owner == owner
            && matches!(rec.link, CONVOKED | TAP_PAID)
            && tag_at(&r, si) == Some(rec.value)
            && let Some(w) = set.get_mut(si / 32)
        {
            *w |= 1 << (si % 32);
        }
    }
    Some(set)
}
