//! `gx-scenario::run::engine::mutant::eng_omen`: the engine points for the
//! resolution of an Omen spell (CR 721.3d) and of an Adventure (716.3d). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngOmen;
    /// An Omen spell resolves into exile like an Adventure, not into its
    /// owner's library (CR 721.3d, 716.3d).
    OmenToExile,
    /// An Omen spell joins its owner's library but the library is never
    /// shuffled (CR 721.3d, 701.24a).
    OmenNoShuffle,
    /// What an Adventure or an Omen does instead of going to the graveyard applies
    /// before any other effect on that move, and nobody is asked (CR 616.1, 616.1e).
    InsetMoveUnasked,
    /// A spell cast as an Adventure is on an adventure whatever exiles it (CR 716.3d).
    AnyExileIsAnAdventure,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::OmenToExile, "omen-to-exile"),
    (M::OmenNoShuffle, "omen-no-shuffle"),
    (M::InsetMoveUnasked, "inset-move-unasked"),
    (M::AnyExileIsAnAdventure, "any-exile-is-an-adventure"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OmenToExile,
        &["721.3d"],
        &["an-omen-resolves-into-the-library-and-shuffles"],
    ),
    (
        M::OmenNoShuffle,
        &["721.3d"],
        &["an-omen-resolves-into-the-library-and-shuffles"],
    ),
    (
        M::InsetMoveUnasked,
        &["616.1", "616.1e"],
        &[
            "a-real-adventure-that-another-effect-exiles-is-not-on-an-adventure",
            "a-real-adventure-goes-on-its-adventure-when-its-player-says-so",
            "a-real-adventure-is-exiled-with-a-counter-when-its-player-says-so",
            "a-real-omen-is-shuffled-or-exiled-as-its-player-says",
        ],
    ),
    (
        M::AnyExileIsAnAdventure,
        &["614.1a", "616.1"],
        &[
            "a-real-adventure-that-another-effect-exiles-is-not-on-an-adventure",
            "a-real-adventure-that-does-not-resolve-is-not-on-an-adventure-in-exile",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OmenToExile, "gx-view::repl_index::rebound"),
    (M::OmenNoShuffle, "gx-view::repl_index::rebound"),
    (M::InsetMoveUnasked, "gx-view::repl_index::rebound"),
    (M::AnyExileIsAnAdventure, "gx-state::event::emit::faces"),
];
