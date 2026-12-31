//! `gx-core::control::activate::costs::moved`: a cost that gives up the ability's own source
//! (`gx_prog::part::Part::gives_source`; CR 602.2b, 701.21a, 400.3, 406.2): what that leaves for the
//! other parts of the cost, and whether the source can be sacrificed at all. The source leaves before
//! the ability resolves, which reads its last-known information (CR 608.2h).

use gx_prog::part::{Does, Part, Takes};
use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::{Buffer, ViewId};

use super::super::super::{Ctx, GameStore};
use super::{Whose, cant_give};

/// Whether a cost of `ab` takes its own source away as it is paid: sacrificed
/// as "this" (CR 701.21a) or moved to its owner's hand or to exile (CR 118.3,
/// 602.2b). The source is then no candidate of another chosen leg (but see [`spent`]), and a mana
/// ability that spends it cannot pay (CR 601.2h): the same two bars
/// [`super::sacrifices_self`] asks for a sacrifice.
pub(crate) fn removes_self(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| l.part().gives_source())
}

/// Whether the source of `ab` in `slot` is no candidate for what the cost chooses: `ab` gives it up
/// ([`removes_self`]) and cannot tap it first ([`taps_first`]).
#[inline]
pub(in super::super) fn spent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> bool {
    ab.costs.len() > 1 && removes_self(ab) && !taps_first(cx, (seat, slot), ab)
}

/// Whether the cost of `ab` could tap its source for "tap an untapped creature" and give it up after
/// that (CR 601.2h, 602.2b). The parts are paid in the order they are written in, so the tap has to
/// come first. Only where that one tap is all the cost chooses, without `{T}`, and not for a mana
/// ability, which the potential walks count.
#[inline]
pub(in super::super) fn could_tap_own(ab: &Ability<'_>) -> bool {
    ab.costs.len() > 1 && !ab.mana && !ab.tap && removes_self(ab) && own_tap(ab).is_some()
}

/// The part of the cost of `ab`, which gives up its source, that could tap it first
/// ([`could_tap_own`]).
#[cold]
#[inline(never)]
fn own_tap<'a>(ab: &Ability<'a>) -> Option<&'a Leg> {
    let picks = |l: &&Leg| super::needs_candidates(l.kind);
    let mut chosen = ab.costs.iter().filter(picks);
    let (Some(l), None) = (chosen.next(), chosen.next()) else {
        return None;
    };
    let at = |f: &dyn Fn(&Leg) -> bool| ab.costs.iter().position(f);
    // Engine point (CR 601.2h): wrong, what is given up as "this" is not tapped first.
    let never = (l.kind, l.n) != (leg::TAP_UNTAPPED, 1)
        || at(&|x| x.kind == leg::TAP_UNTAPPED) > at(&|x| x.part().gives_source())
        || gx_state::mutant::on("own-source-never-tapped-first");
    (!never).then_some(l)
}

/// Whether `ab` taps its source first ([`could_tap_own`]) because `seat` has nothing else to tap: then
/// no other cost can want the source, as the ability needs it untapped.
#[cold]
#[inline(never)]
fn taps_first<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
) -> bool {
    if !could_tap_own(ab) {
        return false;
    }
    let Some(l) = own_tap(ab) else {
        return false;
    };
    let mut other = cx.pull(ViewId::Chars).is_err();
    super::each_unordered(cx, l, (seat, slot, true, None, None), |_| {
        other = true;
        false
    });
    !other
}

/// Whether a cost of `ab` needs its source to be there until it is paid: it takes it away
/// ([`removes_self`]), puts counters on it or removes some, or takes an Equipment off it (CR 118.3, 602.2b, 701.3d).
pub(crate) fn needs_self(ab: &Ability<'_>) -> bool {
    let counters = |p: Part| {
        p.takes == Takes::Source && matches!(p.does, Does::Put | Does::Take)
            || p.does == Does::Unattach
    };
    // Engine point (wrong): a source whose counter the cost removes can be sacrificed for its mana.
    let forgets = gx_state::mutant::on("counter-cost-source-given-up");
    removes_self(ab) || !forgets && ab.costs.iter().any(|l| counters(l.part()))
}

/// Whether `seat` may sacrifice the source in `slot` as "this": only its
/// controller may (CR 701.21a, 118.3; a resolving payment whose source another
/// seat has taken), and a `class::CANT` replacement that drops the sacrifice
/// makes the cost unpayable (CR 614.17b, 614.17c). A view that cannot be
/// pulled proves no prohibition.
pub(super) fn sacrifice_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    whose: Whose,
) -> bool {
    if cx.pull(ViewId::Chars).is_err() {
        return true;
    }
    let taken = gx_view::chars::get(&cx.d.view(), usize::from(slot))
        .is_some_and(|c| c.controller() != seat);
    // Engine point (CR 701.21a): wrong, a payment sacrifices a source another
    // seat controls.
    if taken && !gx_state::mutant::on("payment-sacrifices-taken-source") {
        return false;
    }
    !cant_give(cx, (leg::SACRIFICE, 1), usize::from(slot), (seat, whose))
}
