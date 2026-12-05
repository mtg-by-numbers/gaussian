//! Trigger and face mutations (REVIEW-main-f7b03ba F2, F4): the card
//! table read wrongly. Face-down and back-face abilities are proven by
//! `FaceDownShown` and `FacesIgnored`, whose scenarios now also cite the
//! ability rules (708.2a, 712.6d).

use super::super::{Game, Layout};
use super::Mutation;
use gx_core::control::DecisionKind;
use gx_prog::spell::On;
use gx_state::event::emit::cast_as;
use gx_state::zone::{self, status};

group! {
    TrigFaces;
    /// A "whenever you cast" trigger reads as a draw trigger: it never
    /// triggers when a spell becomes cast (CR 601.2i).
    CastTriggerIgnored,
    /// A face-down permanent shows its printed face: the `face-down` setup
    /// flag writes nothing (CR 708.2, 708.2a).
    FaceDownShown,
    /// Cards have one face: every layout reads normal and no `back` or
    /// `half` face exists, so no prototype face either (CR 709.3, 709.3b,
    /// 712.6d, 716.3, 716.3d, 702.160a, 719.3b).
    FacesIgnored,
    /// A copy of an Adventure spell takes the card's normal face instead of
    /// its alternative Adventure characteristics (CR 716.3c).
    AdventureCopyUsesCreature,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::FaceDownShown, &["708.2", "708.2a", "712.12"]),
    (M::FacesIgnored, &["709.3", "709.3b", "712.6", "712.6d", "716.3", "716.3d"]),
    (M::FacesIgnored, &["702.160a", "719.3b"]),
    (M::CastTriggerIgnored, &["601.2i"]),
    (M::AdventureCopyUsesCreature, &["716.3c"]),
];

impl Mutation {
    /// The event a `triggered cast` row listens to: a spell becoming cast
    /// (CR 601.2i), or under [`Mutation::CastTriggerIgnored`] a draw, so it
    /// never triggers at a cast.
    pub(in crate::run::engine) fn cast_trigger_on(self) -> On {
        if self == Mutation::CastTriggerIgnored {
            On::Draw
        } else {
            On::Cast
        }
    }
}

impl<G: Layout> Game<G> {
    /// [`Mutation::AdventureCopyUsesCreature`]: once priority resumes after a
    /// copy of an Adventure spell is placed on the stack, reverts the copy to
    /// the card's normal face (`face = 0`, `cast_as::NORMAL`, CR 716.3c).
    pub(super) fn trig_faces_after(&mut self) {
        if self.mutation != Mutation::AdventureCopyUsesCreature {
            return;
        }
        if !self
            .pending()
            .ok()
            .flatten()
            .is_some_and(|d| d.kind == DecisionKind::Priority)
        {
            return;
        }
        let slots: Vec<usize> = {
            let r = self.g.regions();
            let stack = zone::stack(r.n);
            r.slots
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    (s.zone == stack
                        && s.status & status::COPY != 0
                        && s.cast_as == cast_as::INSET)
                        .then_some(i)
                })
                .collect()
        };
        for si in slots {
            self.write_slot(si, |s| {
                s.face = 0;
                s.cast_as = cast_as::NORMAL;
                s.base = u32::from(s.card);
            });
        }
    }
}
