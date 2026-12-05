//! `gx-core::control::activate::costs::requires`: "activate only if you
//! control ..." (`leg::REQUIRES_CONTROL`, CR 602.1b, 602.5): an activation
//! instruction, never paid, that keeps the ability from being begun while
//! its activator controls fewer than `n` phased-in permanents passing the
//! leg's filter.
//!
//! The count walks the battlefield's segment as a sacrifice leg's
//! candidates do ([`super::each`]): a permanent the activator controls
//! (layer 2), phased in (CR 702.26b), that passes the filter. The source
//! counts when it passes, unless the filter says "another" (the `SOURCE`
//! atom reads `FilterCx::source`). Only an ability that carries the leg
//! reaches this module.
//!
//! A leg whose `n` has [`leg::LIFE_ABOVE_START`] set tests life instead
//! (CR 602.5b, 903.7, 119.1): "activate only if your life total is at least
//! N greater than your starting life total" holds while the activator's life
//! total is `n & 0x7FFF` or more over the starting total their seat facts
//! record. A negative difference never holds.

use gx_prog::spell::{Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer;

use super::super::super::{Ctx, GameStore};

/// Whether `seat`, activating the ability of the permanent in `slot`,
/// controls at least `l.n` (at least one when `n` is 0) permanents that
/// pass `l.filter`, stopping the walk at the count.
pub(super) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    if l.n & leg::LIFE_ABOVE_START != 0 {
        return life_over_start(cx, seat, l.n & !leg::LIFE_ABOVE_START);
    }
    let need = l.n.max(1);
    let mut have = 0u16;
    super::each(cx, l, (seat, slot, false, None, None), |_| {
        have += 1;
        have < need
    });
    have >= need
}

/// Whether `seat`'s life total is at least `by` over their starting life total.
fn life_over_start<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    by: u16,
) -> bool {
    let r = cx.g.regions();
    let (life, start) = (
        r.seats.get(usize::from(seat)).map(|s| s.life),
        r.seat_facts.get(usize::from(seat)).map(|f| f.start_life),
    );
    life.zip(start)
        .is_some_and(|(life, start)| life - i32::from(start) >= i32::from(by))
}

/// How many permanents `seat`, activating the ability of the permanent in
/// `slot`, controls that pass `l.filter` (CR 601.2f): the same walk as
/// [`holds`], without stopping at a count. The total is locked before any
/// cost is paid (CR 601.2f), so no slot is gone or tapped yet.
#[inline(never)]
pub(super) fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> u16 {
    let mut have = 0u16;
    super::each(cx, l, (seat, slot, false, None, None), |_| {
        have = have.saturating_add(1);
        true
    });
    have
}

/// Whether `seat`, activating the ability of the permanent in `slot`,
/// controls at least `l.n` permanents (at least one when `n` is 0) that pass
/// `l.filter` and share one name (`leg::REQUIRES_SAME_NAME`, CR 602.5b,
/// 201.2).
///
/// The name is the layered characteristic, so a copy shows the name it copies
/// and a token the name of its token row; a face-down permanent has no name
/// (id 0, CR 708.2a) and neither starts a group nor joins one. The passing
/// slots are collected into a fixed set first, then the walk runs inside the
/// walk, each stopping at the count: no buffer and no allocation.
#[inline(never)]
pub(super) fn same_name<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    let need = usize::from(l.n.max(1));
    let set = super::fit_set(cx, l, (seat, slot, false, None, None));
    let v = cx.d.view();
    let all = gx_state::mutant::on("same-name-counts-all");
    let named = |si: usize| gx_view::chars::get(&v, si).map_or(0, |e| e.name);
    super::members(&set, 0).any(|a| {
        let name = named(a);
        name != 0
            && super::members(&set, 0)
                .filter(|&b| all || named(b) == name)
                .take(need)
                .count()
                >= need
    })
}
