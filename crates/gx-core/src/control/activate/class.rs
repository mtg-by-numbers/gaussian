//! `gx-core::control::activate::class`: Class level activation gates (CR 717.2a).

use gx_state::event::emit::class_level;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore};

/// Whether the activated ability with routine `routine` on `slot` satisfies
/// its Class level requirement (CR 717.2a):
/// - a class level bar (`up_to >= 2`) requires the permanent to be at level
///   `up_to - 1` and `seat` to have sorcery timing (CR 307.5, 717.2a);
/// - a level-gated ability (`min >= 2`, `up_to == 0`) requires the
///   permanent's level to be at least `min`.
pub(super) fn ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    routine: u16,
) -> bool {
    let prog = cx.env.derive.prog;
    if !prog.has_class_levels() {
        return true;
    }
    let (min, up_to) = prog.ability_level_req(routine);
    if min <= 1 && up_to < 2 {
        return true;
    }
    let Some(lvl) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| class_level(s.ctl_base))
    else {
        return false;
    };
    if up_to >= 2 {
        lvl + 1 == up_to && super::targets::sorcery_now(cx.g, seat)
    } else {
        lvl >= min
    }
}
