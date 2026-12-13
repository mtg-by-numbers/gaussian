//! `gx-core::control::activate::class`: Class level and Case solved activation
//! gates (CR 717.2a, 720.3c).

use gx_state::event::emit::{class_level, is_solved};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::derive::Buffer;

use super::super::{Ctx, GameStore};

/// Whether the activated ability with routine `routine` on `slot` satisfies
/// its Class level (CR 717.2a) and Case solved (CR 720.3c) requirements:
/// - a class level bar (`up_to >= 2`) requires the permanent to be on the
///   battlefield at level `up_to - 1` and `seat` to have sorcery timing (CR
///   307.5, 717.2a);
/// - a level-gated ability (`min >= 2`, `up_to == 0`) requires the
///   permanent's level to be at least `min`;
/// - a `"Solved —"` ability requires the permanent to be solved (CR 720.3c).
pub(super) fn ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    routine: u16,
) -> bool {
    let prog = cx.env.derive.prog;
    if prog.has_cases() && prog.ability_requires_solved(routine) {
        let solved =
            cx.g.regions()
                .slots
                .get(usize::from(slot))
                .is_some_and(|s| is_solved(s.ctl_base));
        // Engine point (CR 702.169d): an unsolved Case's solved ability works.
        if !solved && !gx_state::mutant::on("case-solved-activated-ungated") {
            return false;
        }
    }
    if !prog.has_class_levels() {
        return true;
    }
    let (min, up_to) = prog.ability_level_req(routine);
    // Engine point (CR 717.3): an unbarred ability lapses above level 1.
    let lapses = gx_state::mutant::on("class-unbarred-activated-lapses");
    if min <= 1 && up_to < 2 && !lapses {
        return true;
    }
    let Some(s) = cx.g.regions().slots.get(usize::from(slot)).copied() else {
        return false;
    };
    let mut lvl = class_level(s.ctl_base);
    if gx_state::mutant::on("class-level-ends-with-its-type") && no_longer_enchantment(cx, slot) {
        lvl = 1;
    }
    if up_to >= 2 {
        // A level bar levels up a permanent (CR 717.2a), so only on the battlefield.
        s.zone == zone::battlefield(cx.g.regions().n)
            && lvl + 1 == up_to
            && super::targets::sorcery_now(cx.g, seat)
    } else {
        lvl >= min && !(lapses && min <= 1 && lvl > 1)
    }
}

/// Engine point (CR 717.2b): a permanent that is no longer an enchantment is
/// read as level 1. Debug builds only, behind `gx_state::mutant::on`.
#[cold]
#[inline(never)]
fn no_longer_enchantment<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let v = cx.d.view();
    gx_view::chars::get(&v, usize::from(slot))
        .is_some_and(|e| gx_view::chars::types(&e) & gx_prog::subtype_kinds::ty::ENCHANTMENT == 0)
}
