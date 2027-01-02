// group: EngGrantedRowShared + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_granted_row_shared`: the wrong
//! compile of a grant that names a row the card prints too (CR 113.10a,
//! 605.1a). A variant is a one-line wrong branch in `gx-compile` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is
//! built ([`toggle`] names it).

group! {
    EngGrantedRowShared;
    /// Every shared grant names the first printed row, so a land is given one
    /// colour only, whichever it was meant to have (wrong, CR 605.1a).
    GrantedRowSharedNamesFirst,
    /// A static that gives its objects riot, unleash or read ahead compiles no
    /// entry grant, so nothing is asked as they enter (wrong, CR 113.10, 614.1c).
    GrantedChoiceDropped,
    /// A static that gives its objects unleash compiles the entry grant but not
    /// the bar on blocking, so a Dog with a counter blocks (wrong, CR 702.98a).
    UnleashBarDropped,
    /// A static that gives its objects unleash bars every creature with a +1/+1
    /// counter from blocking, not only the objects of its set (wrong, CR 702.98a,
    /// 611.3a).
    UnleashBarAnySeat,
    /// A grant whose amount reads its granter (its toughness, its counters)
    /// compiles as one counter (wrong, CR 614.1c, 208.1, 122.1).
    GranterAmountDropped,
    /// An effect whose parts fill its places loses the last one, here the last colour of the mana
    /// ability it gives (wrong, CR 113.10a).
    EffectLastPartDropped,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EffectLastPartDropped,
        &["113.10a"],
        &["a-real-thief-makes-one-permanent-of-each-player-a-treasure"],
    ),
    (
        M::GrantedRowSharedNamesFirst,
        &["113.10a"],
        &[
            "a-real-thief-makes-one-permanent-of-each-player-a-treasure",
            "a-printed-and-granted-mana-ability-are-one-row-per-colour",
            "a-real-saga-gives-the-same-mana-abilities-in-two-chapters",
        ],
    ),
    (
        M::GrantedChoiceDropped,
        &["702.155a", "702.98a", "614.1c"],
        &[
            "a-real-granter-gives-read-ahead-to-the-sagas-its-controller-casts",
            "a-real-granter-gives-unleash-to-the-dogs-its-controller-casts",
            "a-dog-that-takes-a-granted-unleash-counter-cannot-block",
            "a-dog-that-declines-a-granted-unleash-counter-can-block",
        ],
    ),
    (
        M::UnleashBarDropped,
        &["702.98a", "611.3a"],
        &[
            "a-dog-that-takes-a-granted-unleash-counter-cannot-block",
            "a-dog-with-a-counter-from-another-source-cannot-block-under-the-granter",
        ],
    ),
    (
        M::UnleashBarAnySeat,
        &["702.98a", "611.3a"],
        &["another-seats-dog-is-not-asked-and-not-barred-by-the-granter"],
    ),
    (
        M::GranterAmountDropped,
        &["614.1c", "614.12"],
        &[
            "a-real-granter-adds-its-toughness-in-counters-to-the-creatures-entering-after-it",
            "a-real-granter-adds-as-many-counters-as-it-has-to-the-creatures-entering-after-it",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::GrantedRowSharedNamesFirst,
        "gx-compile::layout::granted",
    ),
    (M::EffectLastPartDropped, "gx-compile::effects::grant"),
    (M::GrantedChoiceDropped, "gx-compile::enter"),
    (M::UnleashBarDropped, "gx-compile::enter"),
    (M::UnleashBarAnySeat, "gx-compile::enter"),
    (M::GranterAmountDropped, "gx-compile::enter"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::GrantedRowSharedNamesFirst => "granted-row-shared-names-first",
        M::GrantedChoiceDropped => "granted-choice-dropped",
        M::EffectLastPartDropped => "effect-last-part-dropped",
        M::UnleashBarDropped => "granted-unleash-bar-dropped",
        M::UnleashBarAnySeat => "granted-unleash-bar-any-seat",
        M::GranterAmountDropped => "granter-amount-dropped",
    }
}
