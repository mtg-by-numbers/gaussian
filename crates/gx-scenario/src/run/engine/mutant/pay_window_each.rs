// group: PayWindowEach + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pay_window_each`: the wrong engine of the
//! payment window's test of a source that gives itself up and adds units each
//! of a colour picked as it resolves (CR 605.3a, 601.2g; #6240), and those of
//! its test of a source whose cost taps another permanent (CR 118.3; #6734).

group! {
    PayWindowEach;
    /// The window's test reads no units from such a source, so it is not
    /// offered though the listing counted it (wrong, CR 605.3a).
    EachUnitSourceUnread,
    /// The window's test counts the permanent a source's cost taps as untapped
    /// still, so it lists a colour the rest cannot be paid after (wrong, CR
    /// 118.10, 601.2g).
    HelperStillFree,
    /// The window's test bars the source it taps and forgets the permanent its cost
    /// taps, which then pays another source's cost too (wrong, CR 118.3).
    HelperTapsTwice,
    /// The window's test takes a permanent tapped for one mana cost as gone, so it
    /// drops an answer that sacrifices it afterwards (wrong, CR 118.3, 701.21a).
    TappedHelperIsGone,
    /// A walk that leaves out a source's conversion says nothing of it, so the window's
    /// test drops a colour that would pay for the conversion (wrong, CR 601.2g).
    LeftOutUnsaid,
    /// The window's test skips a source whose tap cost has no `{T}`, so it lists a
    /// colour nothing can finish the payment after (wrong, CR 601.2g, 605.3a).
    OnlyTapSources,
    /// The window's test takes a supply that never taps a mana source for a cost of two
    /// taps as the whole of it, and drops a colour that can pay (wrong, CR 118.3).
    MissedTapsUnsaid,
    /// The window's test takes the walk's one pairing of a tap cost and a permanent for
    /// the only one, and drops a colour another pairing pays after (wrong, CR 601.2g).
    FirstPairingOnly,
    /// The window's test lets another cost tap the source of the ability being activated,
    /// whose own `{T}` is still to be paid, and lists a colour nothing pays after (wrong,
    /// CR 118.3, 602.2b).
    ReservedSourceTapsAgain,
    /// The window's test takes a supply that counts a cost of two taps short as proof, and
    /// drops a colour of a source that taps nothing else (wrong, CR 118.3, 605.3a).
    ShortWalkUnsaid,
    /// The window's test takes a source sacrificed for its mana as tapped only, counts
    /// that mana again, and lists a colour nothing can pay after (wrong, CR 701.21a).
    GoneSourceOnlyTapped,
    /// The window's test takes a source tapped for its mana as gone, and drops a colour
    /// the rest pays after by sacrificing that source (wrong, CR 118.3, 701.21a).
    TappedSourceIsGone,
    /// The window's test asks nothing once the pool pays, and lists a source that takes
    /// the last creature the activation still has to tap (wrong, CR 118.3, 602.2b).
    PooledTapCostUntested,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EachUnitSourceUnread, "pay-window-each-unit-source-unread"),
    (M::HelperStillFree, "pay-window-helper-still-free"),
    (M::HelperTapsTwice, "pay-window-helper-taps-twice"),
    (M::TappedHelperIsGone, "pay-window-tapped-helper-is-gone"),
    (M::LeftOutUnsaid, "coupled-left-out-unsaid"),
    (M::OnlyTapSources, "pay-window-only-tap-sources"),
    (M::MissedTapsUnsaid, "pay-window-missed-taps-unsaid"),
    (M::FirstPairingOnly, "pay-window-first-pairing-only"),
    (M::ReservedSourceTapsAgain, "pay-window-reserved-source-taps-again"),
    (M::ShortWalkUnsaid, "pay-window-short-walk-unsaid"),
    (M::GoneSourceOnlyTapped, "pay-window-gone-source-only-tapped"),
    (M::TappedSourceIsGone, "pay-window-tapped-source-is-gone"),
    (M::PooledTapCostUntested, "pay-window-pooled-tap-cost-untested"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EachUnitSourceUnread,
        &["605.3a"],
        &["a-sacrificed-source-of-two-mana-of-any-colours-is-offered-once-its-cost-is-in-the-pool"],
    ),
    (
        M::HelperStillFree,
        &["118.10", "601.2g"],
        &["a-source-that-taps-what-another-has-to-tap-lists-only-the-colour-that-can-pay"],
    ),
    (
        M::HelperTapsTwice,
        &["118.3"],
        &["two-sources-that-tap-another-list-only-the-colours-that-can-pay"],
    ),
    (
        M::TappedHelperIsGone,
        &["118.3", "701.21a"],
        &["a-creature-tapped-for-a-mana-cost-can-still-be-sacrificed-for-mana"],
    ),
    (
        M::LeftOutUnsaid,
        &["601.2g", "605.3a"],
        &["a-colour-that-pays-for-another-source-s-mana-ability-is-listed"],
    ),
    (
        M::PooledTapCostUntested,
        &["601.2g", "602.2b"],
        &["a-paying-pool-leaves-the-creature-an-activation-must-tap"],
    ),
    (
        M::OnlyTapSources,
        &["601.2g", "605.3a"],
        &[
            "two-creatures-whose-tap-is-the-whole-cost-list-only-the-colour-that-can-pay",
            "two-creatures-whose-tap-is-the-whole-cost-list-only-the-half-chosen-of-a-hybrid-cost",
        ],
    ),
    (
        M::MissedTapsUnsaid,
        &["118.3", "605.3a"],
        &["a-colour-is-listed-while-two-creatures-that-make-mana-can-be-tapped-for-the-rest"],
    ),
    (
        M::FirstPairingOnly,
        &["601.2g", "605.3a"],
        &[
            "a-colour-is-listed-while-another-source-can-tap-the-creature-the-cost-does-not-need",
            "a-colour-bought-with-mana-is-listed-while-another-source-can-tap-the-creature-the-cost-does-not-need",
        ],
    ),
    (
        M::ReservedSourceTapsAgain,
        &["602.2b", "118.3"],
        &[
            "a-source-that-taps-for-its-own-ability-is-not-tapped-for-the-mana-that-pays-it",
            "only-the-colour-that-pays-is-listed-while-the-spare-creature-is-the-ability-s-own-source",
        ],
    ),
    (
        M::ShortWalkUnsaid,
        &["605.3a", "118.3"],
        &["a-land-s-colour-is-listed-while-two-creatures-that-make-mana-can-be-tapped-for-the-other"],
    ),
    (
        M::GoneSourceOnlyTapped,
        &["701.21a", "118.3"],
        &["a-creature-sacrificed-for-one-colour-does-not-also-give-the-other"],
    ),
    (
        M::TappedSourceIsGone,
        &["118.3", "701.21a"],
        &["a-colour-is-listed-while-its-tapped-source-can-still-be-sacrificed-for-mana"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EachUnitSourceUnread, "gx-core::control::activate::sacrifice::cache"),
    (M::HelperStillFree, "gx-core::control::activate::sacrifice"),
    (M::HelperTapsTwice, "gx-core::control::activate::tap_cost::another"),
    (M::TappedHelperIsGone, "gx-core::control::activate::tap_cost::another"),
    (M::LeftOutUnsaid, "gx-core::control::activate::potential::coupled"),
    (M::OnlyTapSources, "gx-core::control::activate::tap_cost::another"),
    (M::MissedTapsUnsaid, "gx-core::control::activate::tap_cost::another"),
    (M::FirstPairingOnly, "gx-core::control::activate::sacrifice"),
    (M::ReservedSourceTapsAgain, "gx-core::control::activate::tap_cost::more"),
    (M::ShortWalkUnsaid, "gx-core::control::activate::tap_cost::pairing"),
    (M::GoneSourceOnlyTapped, "gx-core::control::activate::tap_cost::pairing"),
    (M::TappedSourceIsGone, "gx-core::control::activate::tap_cost::pairing"),
    (M::PooledTapCostUntested, "gx-core::control::activate::sacrifice"),
];
