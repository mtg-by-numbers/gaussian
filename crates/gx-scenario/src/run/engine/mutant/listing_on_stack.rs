// group: ListingOnStack + HOMES + SCOPED + POINTS
//! Engine point: the listing judges a cast's targets with its card on the stack (CR 601.2c, 601.2e).

group! {
    ListingOnStack;
    /// The listing judges the targets with the card still in the hand, so a cast whose only
    /// target stops being legal when the card leaves it is listed.
    ListingJudgesTargetsInHand,
}

pub const POINTS: &[(M, &str)] = &[(
    M::ListingJudgesTargetsInHand,
    "listing-judges-targets-in-hand",
)];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ListingJudgesTargetsInHand,
    &["601.2c"],
    &[
        "a-spell-is-listed-for-the-targets-it-has-on-the-stack",
        "a-spell-is-not-listed-for-a-size-that-an-exiled-card-takes-from-the-hand-it-leaves",
    ],
)];
pub const HOMES: &[(M, &str)] = &[(
    M::ListingJudgesTargetsInHand,
    "gx-core::control::cast::on_stack",
)];
