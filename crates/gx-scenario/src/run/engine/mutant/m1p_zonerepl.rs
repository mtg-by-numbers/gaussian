//! `gx-scenario::run::engine::mutant::m1p_zonerepl`: the wrong engines of the
//! M1P-8b lane. Seam stub (M1P-0a): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1pZonerepl;
    /// "If this would be put into a graveyard from anywhere" applies only to
    /// the card leaving the battlefield: a discard, a mill and a counter put
    /// it into the graveyard (CR 113.6, 614.1a).
    ShuffleOnlyFromBattlefield,
    /// The card goes into its owner's library and the library is never
    /// shuffled (CR 701.24a), whatever chance source the game runs on.
    NoShuffleRow,
    /// The shuffle a replacement owes is lost when a later row of the batch
    /// names a card of the same library: the engine that shuffles at the
    /// marker cannot write those rows, and this wrong engine drops the
    /// shuffle instead (CR 701.24a).
    ShuffleLostAfterMove,
    /// A card discarded to pay for its own cycling is taken for any card discarded (CR 702.29a).
    CycledIsDiscarded,
    /// A permanent that lost its abilities still has cycling (CR 614.1a).
    CyclingNeverLost,
    /// A permission to cast spells with cycling finds none (CR 702.29f).
    PermitSpellTextUnread,
    /// A library is not shuffled when the card that was to be shuffled into it goes elsewhere instead (CR 701.24c).
    ShuffleOnlyWithItsCard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ShuffleOnlyFromBattlefield, "zonerepl-battlefield-only"),
    (M::NoShuffleRow, "zonerepl-no-shuffle-row"),
    (M::ShuffleLostAfterMove, "zonerepl-shuffle-lost-after-move"),
    (M::CycledIsDiscarded, "cycled-card-is-a-card-discarded"),
    (M::CyclingNeverLost, "cycling-is-never-lost"),
    (M::PermitSpellTextUnread, "permit-spell-text-unread"),
    (M::ShuffleOnlyWithItsCard, "shuffle-only-with-its-card"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
    M::ShuffleOnlyFromBattlefield,
    &["113.6", "614.1a"],
    &["to-the-graveyard-from-anywhere-shuffles-instead"],
    ),
    (
        M::NoShuffleRow,
        &["614.1a"],
        &["to-the-graveyard-from-anywhere-shuffles-instead"],
    ),
    (
        M::ShuffleLostAfterMove,
        &["614.6"],
        &["two-milled-cards-that-shuffle-themselves-back-are-both-replaced"],
    ),
    (
        M::CycledIsDiscarded,
        &["702.29a"],
        &["a-real-tomb-exiles-a-card-with-cycling-that-is-discarded-and-not-one-that-is-cycled"],
    ),
    (
        M::CyclingNeverLost,
        &["614.1a"],
        &["a-real-tomb-exiles-a-dying-creature-that-has-cycling-as-it-dies"],
    ),
    (
        M::PermitSpellTextUnread,
        &["702.29f"],
        &["a-real-tomb-lets-spells-that-have-cycling-be-cast-from-the-graveyard"],
    ),
    (
        M::ShuffleOnlyWithItsCard,
        &["701.24c"],
        &[
            "a-real-commander-cast-as-an-omen-goes-to-the-command-zone-and-its-library-is-shuffled",
            "a-real-commander-that-shuffles-itself-away-goes-to-the-command-zone-and-its-library-is-shuffled",
            "a-real-commander-that-returns-from-exile-is-shuffled-away-and-goes-to-the-command-zone",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ShuffleOnlyFromBattlefield,
        "gx-core::replace::zone_redirect::affected_ok",
    ),
    (M::NoShuffleRow, "gx-core::act::shuffle::settle"),
    (M::ShuffleLostAfterMove, "gx-core::act::quiet::emit_rows"),
    (M::CycledIsDiscarded, "gx-core::replace::qual"),
    (M::CyclingNeverLost, "gx-view::chars::abilities"),
    (M::PermitSpellTextUnread, "gx-core::control::cast::origin::top_permit"),
    (M::ShuffleOnlyWithItsCard, "gx-core::act::shuffle::owed"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
