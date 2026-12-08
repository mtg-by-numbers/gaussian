//! `gx-core::control::activate::costs::pick`: which objects may pay a chosen or tap leg
//! (CR 602.2b, 118.3, 701.4a): the candidate test ([`fits`]), the zone's slot pool, the walk
//! over the candidates ([`each`]) and Hall's condition over the legs of one pool
//! ([`pool_ok`]). Moved out of [`super`] unchanged.
//!
//! Cost: one walk over the zone's segment per leg, never every slot.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::derive::{Buffer, ViewId};

use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ctx, GameStore};
use super::super::SLOT_WORDS;
use super::{POOL_LEGS, power_x, tap, yard};

/// Who pays: the activator, the source slot, whether the source is removed
/// as "this" (no candidate for another leg, [`removes_self`]), and a slot to
/// count as already gone ([`lost`]).
/// The last slot is one a mana ability has tapped: no candidate of a tap leg.
pub(super) type Who = (u8, u16, bool, Option<u16>, Option<u16>);

/// Whether the object in `si` may pay leg `l` for `seat` with source
/// `me`: a permanent it controls (layer 2) for a sacrifice, never the
/// source for "another", a card in its hand for a discard, that passes the
/// leg's filter; never phased out (CR 702.26b). With `no_me` (the ability
/// sacrifices or moves its source as "this") the source is no candidate for
/// any leg.
pub(super) fn fits<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    (seat, me, no_me, gone, tapped): Who,
    si: usize,
) -> bool {
    if gone.is_some_and(|g| usize::from(g) == si)
        || (tapped.is_some_and(|t| usize::from(t) == si) && tap::taps(l.kind))
    {
        return false;
    }
    if (no_me
        || matches!(l.kind, leg::SACRIFICE_OTHER | leg::TAP_POWER)
        || power_x::records(l.kind).is_some_and(|(_, other)| other))
        && si == usize::from(me)
    {
        return false;
    }
    let (z, st, obj, src) = {
        let r = cx.g.regions();
        let at = |i: usize| {
            r.slots.get(i).map_or(0, |s| {
                ObjRef {
                    slot: i as u16,
                    incarnation: s.incarnation,
                }
                .to_u32()
            })
        };
        match r.slots.get(si) {
            Some(s) => (s.zone, s.status, at(si), at(usize::from(me))),
            None => return false,
        }
    };
    let n = cx.g.regions().n;
    if !yard::in_zone(l.kind, z, seat, n) || st & status::PHASED_OUT != 0 {
        return false;
    }
    // A tap cost needs an untapped permanent (CR 602.2b, 702.122a); no
    // summoning sickness test applies, since the tap is not its own `{T}`
    // (CR 302.6).
    if tap::taps(l.kind) && st & status::TAPPED != 0 {
        return false;
    }
    // CR 101.2, 614.17c: a replacement that keeps the permanent untapped makes
    // the tap the cost would pay no tap at all, so it is no candidate and adds
    // no power, as `cast::convoke` decides for its own taps.
    // Engine point (CR 614.17b): a cost holding a tap that can't happen is payable.
    if tap::taps(l.kind) && tap::cant_tap(cx, si) && !gx_state::mutant::on("cant-tap-cost-payable")
    {
        return false;
    }
    // Engine point (CR 614.17b): a cost holding a discard that can't happen is payable.
    if l.kind == leg::DISCARD
        && tap::cant_discard(cx, si, seat)
        && !gx_state::mutant::on("cant-discard-cost-payable")
    {
        return false;
    }
    // CR 614.17b: an exile cost whose exile can't happen is no cost to pay with
    // this object. Engine point: such a cost is still payable.
    if exiles(l.kind) && cant_exile(cx, si) && !gx_state::mutant::on("cant-exile-cost-payable") {
        return false;
    }
    let v = cx.d.view();
    let Some(e) = gx_view::chars::get(&v, si) else {
        return false;
    };
    if yard::controlled(l.kind, z, n) && e.controller() != seat {
        return false;
    }
    let c = gx_view::chars::candidate(
        cx.env.derive.prog,
        &e,
        obj,
        &l.filter,
        cx.g.regions().slots.get(si),
    );
    let mut fx = FilterCx {
        controller: seat,
        // Engine point (CR 109.2, 602.2b): "another" reads no source.
        source: if gx_state::mutant::on("cost-source-unread") {
            u32::MAX
        } else {
            src
        },
        attached: if l.filter.reads_attached() && !gx_state::mutant::on("cost-attached-unread") {
            crate::trigger::attached_of(cx.g.regions().slots, src)
        } else {
            0
        },
        source_card: yard::source_card(cx.g, &l.filter, src),
        protector: crate::chosen::protector_cx(cx.g, &l.filter, src),
        ..FilterCx::default()
    };
    // CR 607.2: the ability's source's own choice, read only for an atom that
    // asks for it.
    if l.filter.reads_chosen() {
        crate::chosen::fill_cx(cx.g, &mut fx);
    }
    pf::test(&l.filter, &c, &fx)
}

/// Whether leg kind `k` pays by exiling the chosen object (CR 406.2).
const fn exiles(k: u8) -> bool {
    matches!(
        k,
        leg::MOVE_EXILE | spell_legs::EXILE_FROM_GRAVEYARD | spell_legs::EXILE_FROM_HAND
    )
}

/// Whether a `class::CANT` replacement drops the exile of the object in `si`
/// (CR 614.17b, 614.17c): the zone move [`super::moved::pay`] would emit.
fn cant_exile<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> bool {
    let to = zone::pack_dest(zone::exile(cx.g.regions().n), zone::Pos::Top);
    tap::cant_event(cx, si, EventKind::ZoneMove, |b, o| {
        Event::zone_move(b, o, to, zone::Cause::Exile)
    })
}

/// The slots of the zone leg `l` draws from for `seat`, as a bit set: the
/// battlefield for a sacrifice, `seat`'s hand for a discard. Built from the
/// zone's segment (top first, not ascending), so walking the set with
/// [`members`] is ascending slot order with no sort and no slot scan.
#[inline(never)]
pub(super) fn pool<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    seat: u8,
) -> SlotSet {
    let mut set = [0u32; SLOT_WORDS];
    let r = cx.g.regions();
    let z = yard::zone_of(l.kind, seat, r.n);
    // CR 701.4a: a behold leg also reads the payer's hand.
    let hand = (l.kind == spell_legs::BEHOLD).then(|| zone::hand(usize::from(seat)));
    for z in core::iter::once(z).chain(hand) {
        for &slot in zone::segment(r.order, r.zones, r.index, z) {
            if let Some(w) = set.get_mut(usize::from(slot) / 32) {
                *w |= 1 << (slot % 32);
            }
        }
    }
    set
}

/// Calls `f` with each slot that may pay leg `l` for `seat`, ascending,
/// until it returns false. Every caller pulls `chars` first (the cost stage
/// and its listing do), so a pull error here is a caller bug, not a stall.
pub(super) fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
    mut f: impl FnMut(u16) -> bool,
) {
    if cx.pull(ViewId::Chars).is_err() {
        debug_assert!(false, "costs::each: Chars not pulled by the caller");
        return;
    }
    let set = pool(cx, l, who.0);
    for si in members(&set, 0) {
        if fits(cx, l, who, si) && !f(si as u16) {
            return;
        }
    }
}

/// Whether leg kind `k` takes chosen objects.
pub(super) const fn chosen(k: u8) -> bool {
    matches!(
        k,
        leg::SACRIFICE
            | leg::SACRIFICE_OTHER
            | leg::DISCARD
            | leg::MOVE
            | leg::MOVE_EXILE
            | spell_legs::EXILE_FROM_GRAVEYARD
            | spell_legs::RETURN_FROM_GRAVEYARD
            | spell_legs::EXILE_FROM_HAND
            | spell_legs::BEHOLD
    ) || power_x::records(k).is_some()
}

/// Whether leg kind `k` needs candidates of its own: the chosen legs and the
/// tap legs (CR 602.2b, 702.122a). A mana ability that spends one of them
/// leaves such a leg short, as it does a sacrifice leg ([`lost`]).
pub(super) const fn needs_candidates(k: u8) -> bool {
    chosen(k) || tap::taps(k)
}

/// The slots that may pay leg `l`, as a set.
pub(super) fn fit_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
    who: Who,
) -> SlotSet {
    let mut set = [0u32; SLOT_WORDS];
    each(cx, l, who, |si| {
        if let Some(w) = set.get_mut(usize::from(si) / 32) {
            *w |= 1 << (si % 32);
        }
        true
    });
    set
}

/// Hall's condition over the chosen legs of one pool (CR 602.2b, 118.3):
/// for every non-empty subset of them, the slots fitting at least one of its
/// legs number at least the sum of their counts, a slot counted once. Exact
/// for up to [`POOL_LEGS`] legs; with more it is false (no compiled card has
/// more).
#[inline(never)]
pub(super) fn pool_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: Who,
    legs: &[Leg],
    class: u8,
) -> bool {
    let mut sets = [[0u32; SLOT_WORDS]; POOL_LEGS];
    let mut need = [0u32; POOL_LEGS];
    let mut m = 0;
    for l in legs
        .iter()
        .filter(|l| chosen(l.kind) && yard::class(l.kind) == class)
    {
        let (Some(s), Some(n)) = (sets.get_mut(m), need.get_mut(m)) else {
            return false;
        };
        *s = fit_set(cx, l, who);
        *n = u32::from(l.n);
        m += 1;
    }
    (1usize..1 << m).all(|sub| {
        let mut union = [0u32; SLOT_WORDS];
        let mut want = 0;
        for (i, (s, &n)) in sets.iter().zip(&need).enumerate().take(m) {
            if sub >> i & 1 != 0 {
                want += n;
                for (u, &w) in union.iter_mut().zip(s) {
                    *u |= w;
                }
            }
        }
        union.iter().map(|w| w.count_ones()).sum::<u32>() >= want
    })
}
