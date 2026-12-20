// group: Cr701ActionPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_701_action_points`: engine points
//! for the keyword actions of CR 701 that only a store-rewriting or
//! card-rewriting wrong engine used to prove (#6230). Each variant turns on
//! one `gx_state::mutant` point, a wrong branch where the action is carried
//! out: the counter, exile, sacrifice and mill ops of `gx-core::exec`; scry
//! and surveil of 0 in `gx-core::exec::library`; the reveal op and the
//! reveal and shuffle folds of `gx-state::event`; the transform and convert
//! test of `gx-core::exec::faces`, the put-transformed check of
//! `gx-core::exec::library`, a "can't" replacement's test in
//! `gx-core::replace`, the face-change fold of `gx-state::event` and the
//! "transforms" trigger bucket of `gx-view::trig_index`; and the exert lock
//! of the untap step. A variant that replaces a fixture of the same mistake
//! keeps its name and rows. Compiled in a debug build only.

group! {
    Cr701ActionPoints;
    /// A countered spell goes to exile, not its owner's graveyard (CR 701.6a).
    CounteredToExile,
    /// A countered spell goes to its controller's graveyard, not its owner's
    /// (CR 701.6b).
    CounterToControllersYard,
    /// An object exiled from a hand or a graveyard stays there (CR 701.13a).
    ExileOnlyFromPlay,
    /// A permanent exiled from the battlefield goes to its owner's
    /// graveyard instead (CR 701.13a).
    ExileToYard,
    /// An indestructible permanent is not sacrificed: a sacrifice leaves it
    /// on the battlefield (CR 701.8c).
    IndestructibleStopsSacrifice,
    /// A mill puts only the first card into the graveyard (CR 701.17a).
    MillOneCard,
    /// A mill that would empty the library mills nothing (CR 701.17b).
    MillShortDoesNothing,
    /// A mill that would empty the library stops one card short: the last
    /// card stays in the library (CR 701.17d).
    MillShortStops,
    /// A milled card goes to exile, where nothing looking in the graveyard
    /// finds it (CR 701.17c).
    MilledCardLost,
    /// `SCRY` with count 0 looks at 1 card instead of doing nothing
    /// (CR 701.22b).
    ScryZeroLooks,
    /// `SURVEIL` with count 0 looks at 1 card instead of doing nothing
    /// (CR 701.25c).
    SurveilZeroLooks,
    /// A reveal pulls the card out of its zone (CR 701.20b).
    RevealMovesCard,
    /// Revealing a revealed card hides it again (CR 701.20c).
    RevealTwiceHides,
    /// A shuffle leaves the revealed cards revealed, and the same objects
    /// (CR 701.20d).
    ShuffleKeepsReveal,
    /// A transform does nothing (CR 701.27a, 701.27c, 712.15).
    TransformNoop,
    /// A convert does nothing (CR 701.28a, 701.28c).
    ConvertNoop,
    /// A transform never turns a permanent back to its front face
    /// (CR 701.27a).
    TransformOneWay,
    /// A transformed permanent is a new object (CR 701.27c).
    TransformNewObject,
    /// A card that is not double-faced has a back face to turn to (CR 701.27d,
    /// 701.28d, 712.7).
    PlainCardsTurn,
    /// An instant or sorcery face may be turned to (CR 701.27e, 701.28e).
    SpellFacesTurn,
    /// An ability of a permanent that already transformed since the ability
    /// was put onto the stack transforms it again as it resolves (CR 701.27g,
    /// 701.28f).
    StaleTransformRuns,
    /// A card whose back face is an instant or sorcery, put onto the
    /// battlefield transformed or converted from the stack, is not put into
    /// its owner's graveyard: the move is tried with that face up, and the
    /// card stays where it was (CR 701.27j, 701.28h).
    SpellBackFaceEnters,
    /// A permanent that can't transform still converts (CR 701.28g).
    ConvertIgnoresCantTransform,
    /// The "transforms" trigger listens for a permanent becoming tapped, so
    /// a transform or convert never triggers it (CR 701.27f).
    TransformsReadAsTapped,
    /// An exerted creature untaps during its controller's next untap step
    /// anyway (CR 701.43, 701.43a).
    ExertUntapsAnyway,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CounteredToExile, "countered-to-exile"),
    (M::CounterToControllersYard, "counter-to-controllers-yard"),
    (M::ExileOnlyFromPlay, "exile-only-from-play"),
    (M::ExileToYard, "exile-to-yard"),
    (M::IndestructibleStopsSacrifice, "indestructible-stops-sacrifice"),
    (M::MillOneCard, "mill-one-card"),
    (M::MillShortDoesNothing, "mill-short-does-nothing"),
    (M::MillShortStops, "mill-short-stops"),
    (M::MilledCardLost, "milled-card-lost"),
    (M::ScryZeroLooks, "scry-zero-looks"),
    (M::SurveilZeroLooks, "surveil-zero-looks"),
    (M::RevealMovesCard, "reveal-moves-card"),
    (M::RevealTwiceHides, "reveal-twice-hides"),
    (M::ShuffleKeepsReveal, "shuffle-keeps-reveal"),
    (M::TransformNoop, "transform-noop"),
    (M::ConvertNoop, "convert-noop"),
    (M::TransformOneWay, "transform-one-way"),
    (M::TransformNewObject, "transform-new-object"),
    (M::PlainCardsTurn, "plain-cards-turn"),
    (M::SpellFacesTurn, "spell-faces-turn"),
    (M::StaleTransformRuns, "stale-transform-runs"),
    (M::SpellBackFaceEnters, "spell-back-face-enters"),
    (M::ConvertIgnoresCantTransform, "convert-ignores-cant-transform"),
    (M::TransformsReadAsTapped, "transforms-read-as-tapped"),
    (M::ExertUntapsAnyway, "exert-untaps-anyway"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ExileToYard, &["701.13", "701.13a"]),
    (M::IndestructibleStopsSacrifice, &["701.8c"]),
    (M::MillShortDoesNothing, &["701.17b"]),
    (M::MillShortStops, &["701.17d"]),
    (M::ScryZeroLooks, &["701.22b"]),
    (M::SurveilZeroLooks, &["701.25c"]),
    (M::RevealMovesCard, &["701.20b"]),
    (M::RevealTwiceHides, &["701.20c"]),
    (M::ShuffleKeepsReveal, &["701.20d"]),
    (M::TransformNoop, &["701.27", "701.27a", "701.27c", "712.15"]),
    (M::ConvertNoop, &["701.28", "701.28a", "701.28c"]),
    (M::PlainCardsTurn, &["712.7"]),
    (M::PlainCardsTurn, &["701.27d", "701.28d", "712.7"]),
    (M::SpellFacesTurn, &["701.27e", "701.28e"]),
    (M::StaleTransformRuns, &["701.27g", "701.28f"]),
    (M::ConvertIgnoresCantTransform, &["701.28g"]),
    (M::TransformsReadAsTapped, &["701.27f"]),
    (M::ExertUntapsAnyway, &["701.43", "701.43a"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // The countered spells that go to a graveyard: a spell that can't be
    // countered, or an aftermath half (exiled however it leaves the stack),
    // never reaches the point.
    (
        M::CounteredToExile,
        &["701.6", "701.6a"],
        &[
            "a-countered-spell-triggers-wherever-it-goes",
            "a-spell-triggers-when-it-is-countered",
            "a-countered-spell-links-the-card-that-paid-to-nothing",
            "a-countered-spell-goes-to-its-owners-graveyard",
            "a-real-counterspell-puts-the-countered-spell-in-its-owners-graveyard",
            "a-real-modal-spell-with-a-payment-runs-its-last-mode-and-counters-an-unpaid-spell",
            "counter-removes-a-spell-from-the-stack",
            "a-countered-adventure-goes-to-its-owners-graveyard",
            "a-countered-commander-cast-counts",
        ],
    ),
    // The `EXILE` op from a hand and a graveyard; a replacement's exile is
    // another path.
    (
        M::ExileOnlyFromPlay,
        &["701.13a"],
        &["exile-takes-an-object-from-any-zone"],
    ),
    // The mills of the `MILL` op and of a replacement's mill rows; a real
    // card's mill into a set register is another path.
    (
        M::MillOneCard,
        &["701.17", "701.17a"],
        &[
            "mill-puts-the-top-cards-into-the-graveyard",
            "milling-more-than-the-library-mills-what-is-there",
            "a-milled-card-that-shuffles-itself-back-last-leaves-the-others-milled",
            "a-real-prevention-of-damage-you-deal-to-an-opponent-mills-each-opponent",
            "a-real-milled-card-is-no-permanent-that-would-die",
        ],
    ),
    // Only the scenario whose countered spell is controlled by another seat
    // can see the wrong graveyard.
    (
        M::CounterToControllersYard,
        &["701.6b"],
        &["a-countered-spell-goes-to-its-owners-graveyard"],
    ),
    (
        M::MilledCardLost,
        &["701.17c"],
        &["a-milled-card-is-found-in-the-graveyard"],
    ),
    // The mill of a card whose replacement shuffles it back, by a real
    // spell: the cards milled after it go to the graveyard.
    (
        M::MilledCardLost,
        &["701.17a"],
        &["a-milled-card-that-shuffles-itself-back-on-top-leaves-the-others-milled"],
    ),
    (
        M::TransformOneWay,
        &["701.27a"],
        &["transform-turns-the-same-object-over"],
    ),
    (
        M::TransformNewObject,
        &["701.27c"],
        &["transform-turns-the-same-object-over"],
    ),
    (
        M::SpellBackFaceEnters,
        &["701.27j"],
        &["a-spell-with-a-spell-back-face-goes-to-the-graveyard-when-put-transformed"],
    ),
    (
        M::SpellBackFaceEnters,
        &["701.28h"],
        &["a-spell-with-a-spell-back-face-goes-to-the-graveyard-when-put-converted"],
    ),
];

/// The module each engine point breaks (the rule-map Home column).
pub const HOMES: &[(M, &str)] = &[
    (M::CounteredToExile, "gx-core::exec"),
    (M::CounterToControllersYard, "gx-core::exec"),
    (M::ExileOnlyFromPlay, "gx-core::exec"),
    (M::ExileToYard, "gx-state::event"),
    (M::IndestructibleStopsSacrifice, "gx-core::exec"),
    (M::MillOneCard, "gx-core::exec::library"),
    (M::MillShortDoesNothing, "gx-core::exec::library"),
    (M::MillShortStops, "gx-core::exec::library"),
    (M::MilledCardLost, "gx-core::exec::library"),
    (M::ScryZeroLooks, "gx-core::exec::library"),
    (M::SurveilZeroLooks, "gx-core::exec::library"),
    (M::RevealMovesCard, "gx-core::exec"),
    (M::RevealTwiceHides, "gx-state::event"),
    (M::ShuffleKeepsReveal, "gx-state::event"),
    (M::TransformNoop, "gx-core::exec::faces"),
    (M::ConvertNoop, "gx-core::exec::faces"),
    (M::TransformOneWay, "gx-core::exec::faces"),
    (M::TransformNewObject, "gx-state::event"),
    (M::PlainCardsTurn, "gx-core::exec::faces"),
    (M::SpellFacesTurn, "gx-core::exec::faces"),
    (M::StaleTransformRuns, "gx-core::exec::faces"),
    (M::SpellBackFaceEnters, "gx-core::exec::library"),
    (M::ConvertIgnoresCantTransform, "gx-core::replace"),
    (M::TransformsReadAsTapped, "gx-view::trig_index"),
    (M::ExertUntapsAnyway, "gx-core::control::step"),
];
