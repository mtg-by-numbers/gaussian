// group: SourcePickPaid + HOMES + SCOPED + POINTS
//! Engine points: the object a cost took, in the choice of a source of damage
//! (`gx-core::control::cast::paid_object`; CR 609.7a, 707.10).

group! {
    SourcePickPaid;
    /// An object that paid for a spell or ability whose text refers to it is no choice (wrong, CR 609.7a).
    SourcePickForgetsAPaidObject,
    /// A copy refers to none of the objects that paid for its original (wrong, CR 707.10).
    CopyForgetsAPaidObject,
}

pub const POINTS: &[(M, &str)] = &[
    (M::SourcePickForgetsAPaidObject, "source-pick-forgets-a-paid-object"),
    (M::CopyForgetsAPaidObject, "copy-forgets-a-paid-object"),
];
pub const ALL: &[(M, &[&str])] = &[];
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SourcePickForgetsAPaidObject,
        &["609.7a"],
        &[
            "a-real-source-pick-offers-a-card-discarded-for-a-spell-that-asks-about-it",
            "a-real-source-pick-offers-a-card-exiled-for-an-ability-that-copies-it",
            "a-real-source-pick-offers-a-card-exiled-for-an-ability-that-reads-its-power",
            "a-real-source-pick-offers-a-creature-sacrificed-for-a-spell-that-reads-its-power",
            "a-real-source-pick-offers-a-creature-sacrificed-for-an-ability-that-reads-its-power",
            "a-real-source-pick-offers-a-creature-tapped-for-an-ability-that-reads-its-power-after-it-died",
            "a-real-source-pick-offers-the-creature-sacrificed-for-a-spell-its-copy-refers-to",
        ],
    ),
    (
        M::CopyForgetsAPaidObject,
        &["609.7a"],
        &["a-real-source-pick-offers-the-creature-sacrificed-for-a-spell-its-copy-refers-to"],
    ),
];
pub const HOMES: &[(M, &str)] = &[
    (M::SourcePickForgetsAPaidObject, "gx-core::control::cast::paid_object"),
    (M::CopyForgetsAPaidObject, "gx-core::exec::copy_to"),
];
