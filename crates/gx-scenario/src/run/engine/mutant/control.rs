//! Control mutations (CR 613.1b, 611.3a, 110.2a, 104.4b; 506.4's is
//! `LeaverStaysInCombat` in combat.rs, 302.6's `SicknessIgnored`, 608.3b's
//! lives in attach.rs): the store broken
//! after an action, outside `emit`.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use core::mem::offset_of;
use gx_state::store::d04_control_stack::FrameGame;
use gx_state::zone;

group! {
    Control;
    /// The store controller does not follow layer 2: a permanent whose
    /// controller changed in place gets its old one back (CR 613.1b).
    ControlNotFollowed,
    /// A permanent spell enters under its owner's control, not its
    /// controller's (CR 110.2a).
    EntersUnderOwner,
    /// The controller a stolen permanent returns to is lost: the store's
    /// `ctl_base` is cleared, so an ended control effect leaves it with
    /// the thief (CR 611.3a).
    ControlBaseLost,
    /// The loop detector never arms: the `Game` frame's `forced` count is
    /// cleared after every action, so a loop of mandatory actions runs on
    /// (CR 104.4b, 733.4).
    LoopNeverArms,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ControlNotFollowed, &["613.1b"]),
    (M::EntersUnderOwner, &["110.2a"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact: 611.3a is also
/// cited by statics gated on board state, which no control change touches.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ControlBaseLost,
        &["611.3a"],
        &["control-returns-when-the-aura-leaves"],
    ),
    // The loop with a "may" in it cites the same ids and is no draw either way.
    (
        M::LoopNeverArms,
        &["104.4b", "733.4"],
        &["a-mandatory-loop-is-a-draw"],
    ),
];

impl<G: Layout> Game<G> {
    /// Applies the control mutation after an action.
    pub(super) fn control_after(&mut self, b: &Before) {
        if self.mutation == Mutation::LoopNeverArms {
            // CR 104.4b: the count of resolutions with no choice is lost.
            let at = offset_of!(FrameGame, forced);
            if let Some(f) = self.g.regions().frames.get_mut(at..at + 2) {
                f.fill(0);
            }
            return;
        }
        if !matches!(
            self.mutation,
            Mutation::ControlNotFollowed | Mutation::EntersUnderOwner | Mutation::ControlBaseLost
        ) {
            return;
        }
        let n = self.n();
        let (stack, bf) = (zone::stack(n), zone::battlefield(n));
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = self.g.regions().slots.get(i).copied() else {
                continue;
            };
            // The same permanent, now under another controller.
            let stolen = now.zone == bf
                && old.zone == bf
                && now.incarnation == old.incarnation
                && now.controller() != old.controller();
            match self.mutation {
                Mutation::ControlNotFollowed if stolen => self.write_slot(i, |s| {
                    s.set_controller(old.controller());
                    s.ctl_base = old.ctl_base;
                }),
                Mutation::EntersUnderOwner
                    if old.zone == stack && now.zone == bf && now.controller() != now.owner() =>
                {
                    self.write_slot(i, |s| s.set_controller(now.owner()));
                }
                Mutation::ControlBaseLost if now.ctl_base != 0 => {
                    self.write_slot(i, |s| s.ctl_base = 0);
                }
                _ => {}
            }
        }
    }
}
