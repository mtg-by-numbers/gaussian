//! Trigger and face mutations (REVIEW-main-f7b03ba F2, F4): the card
//! table read wrongly. Face-down and back-face abilities are proven by
//! `FaceDownShown` and `FacesIgnored`, whose scenarios now also cite the
//! ability rules (708.2a, 712.6d).

use super::Mutation;
use gx_prog::spell::On;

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
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::FaceDownShown, &["708.2", "708.2a"]),
    (M::FacesIgnored, &["709.3", "709.3b", "712.6d", "716.3", "716.3d"]),
    (M::FacesIgnored, &["702.160a", "719.3b"]),
    (M::CastTriggerIgnored, &["601.2i"]),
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
