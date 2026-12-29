// group: ListingOnStack + HOMES + SCOPED + POINTS
//! Engine point: the listing judges a cast's targets with its card on the stack (CR 601.2c, 601.2e).

group! {
    ListingOnStack;
    /// The listing judges the targets with the card where it lies, so a cast whose only
    /// target stops being legal when the card leaves is listed, and one whose target is legal only then is not.
    ListingJudgesTargetsInHand,
}

pub const POINTS: &[(M, &str)] = &[(
    M::ListingJudgesTargetsInHand,
    "listing-judges-targets-in-hand",
)];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ListingJudgesTargetsInHand,
        &["601.2c"],
        &[
            "a-spell-is-listed-for-the-targets-it-has-on-the-stack",
            "a-spell-is-not-listed-for-a-size-that-an-exiled-card-takes-from-the-hand-it-leaves",
            "a-real-spell-in-a-graveyard-is-not-offered-for-a-target-that-counts-that-very-card",
            "a-real-spell-in-exile-is-not-offered-for-a-target-that-counts-that-very-card",
            "a-real-spell-in-hand-is-not-offered-for-a-target-that-counts-that-very-card",
            "a-real-spell-in-a-graveyard-is-offered-for-a-target-that-shrinks-as-it-is-cast",
            "a-real-spell-in-exile-is-offered-for-a-target-that-shrinks-as-it-is-cast",
            "a-real-spell-in-hand-is-offered-for-a-target-that-grows-as-it-is-cast",
            "a-real-spell-in-hand-is-offered-for-a-target-that-shrinks-as-it-is-cast",
        ],
    ),
    (
        M::ListingJudgesTargetsInHand,
        &["601.2f"],
        &[
            "a-real-spell-in-hand-is-offered-at-the-lower-cost-of-a-target-that-grows-as-it-is-cast",
            "a-real-spell-in-a-graveyard-is-offered-at-the-lower-cost-of-a-target-that-loses-shroud-as-it-is-cast",
            "a-real-spell-in-a-graveyard-is-offered-with-the-added-cost-of-a-target-that-shrinks-as-it-is-cast",
            "a-real-spell-in-hand-is-not-offered-when-only-the-target-with-an-added-cost-is-left-as-it-is-cast",
            "a-real-spell-in-a-graveyard-is-not-offered-when-only-the-target-with-an-added-cost-is-left-as-it-is-cast",
            "a-real-spell-that-costs-less-for-a-white-target-is-offered-for-one-that-its-cast-makes-legal",
            "a-real-spell-that-costs-less-for-a-white-target-is-not-offered-for-one-that-its-cast-turns-black",
            "a-real-spell-that-costs-less-for-a-black-target-is-not-offered-for-one-that-its-cast-turns-green",
        ],
    ),
];
pub const HOMES: &[(M, &str)] = &[(
    M::ListingJudgesTargetsInHand,
    "gx-core::control::cast::on_stack",
)];
