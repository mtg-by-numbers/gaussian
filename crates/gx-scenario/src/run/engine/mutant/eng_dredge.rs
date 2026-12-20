// group: EngDredge + HOMES + SCOPED + POINTS
//! Engine points for dredge as a draw replacement (CR 702.52a, 702.52b, 121.2).

group! {
    EngDredge;
    /// Dredging still draws a card in addition to milling and returning (CR 702.52a).
    DrawsToo,
    /// Dredge applies even with fewer than N cards in the library (CR 702.52b).
    IgnoresLibrarySize,
    /// Dredge is mandatory instead of optional (CR 702.52a).
    Mandatory,
    /// Dredge applies to another player's draw (CR 702.52a).
    AnyDrawer,
    /// Dredge is listed while the card is on the battlefield (CR 702.52a, 113.6).
    ListedOnBattlefield,
    /// A multi-card draw offers dredge only once per batch instead of per draw (CR 121.2).
    OncePerBatch,
    /// Granted graveyard-land dredge keeps applying after its static's source leaves (CR 702.52a, 113.6).
    GrantedOutlivesSource,
    /// Granted graveyard-land dredge also applies to nonland cards in your graveyard (CR 702.52a, 205.2a).
    GrantedNonland,
    /// Granted graveyard-land dredge also applies to opponents' graveyards (CR 702.52a, 404.1).
    GrantedOpponentYard,
}

pub const POINTS: &[(M, &str)] = &[
    (M::DrawsToo, "dredge-draws-too"),
    (M::IgnoresLibrarySize, "dredge-ignores-library-size"),
    (M::Mandatory, "dredge-mandatory"),
    (M::AnyDrawer, "dredge-any-drawer"),
    (M::ListedOnBattlefield, "dredge-listed-on-battlefield"),
    (M::OncePerBatch, "dredge-once-per-batch"),
    (M::GrantedOutlivesSource, "granted-dredge-outlives-source"),
    (M::GrantedNonland, "granted-dredge-nonland"),
    (M::GrantedOpponentYard, "granted-dredge-opponent-yard"),
];

pub const ALL: &[(M, &[&str])] = &[];

pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DrawsToo,
        &["702.52a", "614.11"],
        &["dredge-on-draw-step-mills-and-returns-without-drawing"],
    ),
    (
        M::DrawsToo,
        &["702.52"],
        &["dredge-on-draw-step-mills-and-returns-without-drawing"],
    ),
    (
        M::IgnoresLibrarySize,
        &["702.52a"],
        &[
            "dredge-with-too-few-cards-in-library-is-not-offered",
            "a-real-dredge-six-is-not-offered-with-five-cards-in-the-library",
        ],
    ),
    (
        M::IgnoresLibrarySize,
        &["702.52b"],
        &[
            "dredge-with-too-few-cards-in-library-is-not-offered",
            "a-real-dredge-six-is-not-offered-with-five-cards-in-the-library",
        ],
    ),
    (
        M::Mandatory,
        &["702.52a"],
        &["dredge-declined-draws-normally"],
    ),
    (
        M::AnyDrawer,
        &["702.52a"],
        &["dredge-does-not-apply-to-another-players-draw"],
    ),
    (
        M::ListedOnBattlefield,
        &["702.52a", "113.6"],
        &[
            "dredge-on-the-battlefield-is-not-offered",
            "a-real-dredge-land-on-the-battlefield-is-not-offered",
        ],
    ),
    (
        M::OncePerBatch,
        &["702.52a", "616.1"],
        &["dredge-offers-once-per-draw-and-picks-between-two"],
    ),
    // The draws after a replaced draw of a sequence never happen.
    (
        M::OncePerBatch,
        &["121.6b"],
        &["a-replaced-draw-finishes-its-draws-before-the-sequence-resumes"],
    ),
    (
        M::GrantedOutlivesSource,
        &["702.52a", "113.6"],
        &["granted-dredge-offers-two-lands-and-ends-when-source-leaves"],
    ),
    (
        M::GrantedNonland,
        &["702.52a"],
        &["granted-dredge-ignores-nonlands-and-opponent-graveyards"],
    ),
    (
        M::GrantedOpponentYard,
        &["702.52a", "404.1"],
        &["granted-dredge-ignores-nonlands-and-opponent-graveyards"],
    ),
];

pub const HOMES: &[(M, &str)] = &[
    (M::DrawsToo, "gx-core::replace::zone_redirect"),
    (M::IgnoresLibrarySize, "gx-core::replace::zone_redirect"),
    (M::Mandatory, "gx-view::repl_index::everywhere"),
    (M::AnyDrawer, "gx-core::replace::zone_redirect"),
    (M::ListedOnBattlefield, "gx-view::repl_index::everywhere"),
    (M::OncePerBatch, "gx-core::exec::seat_ops"),
    (M::GrantedOutlivesSource, "gx-view::repl_index::yard_grant"),
    (M::GrantedNonland, "gx-view::repl_index::yard_grant"),
    (M::GrantedOpponentYard, "gx-view::repl_index::yard_grant"),
];
