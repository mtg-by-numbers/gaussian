//! Trigger and face mutations (REVIEW-main-f7b03ba F2, F4): the card
//! table read wrongly. Face-down and back-face abilities are proven by
//! `FaceDownShown` and `FacesIgnored`, whose scenarios now also cite the
//! ability rules (708.2a, 712.6d).

use super::Mutation;
use gx_prog::spell::On;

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
