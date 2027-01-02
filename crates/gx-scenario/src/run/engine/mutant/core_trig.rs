//! `gx-scenario::run::engine::mutant::core_trig`: the wrong engines of the
//! CORE-5 lane. Seam stub (CORE-1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    CoreTrig;
    /// One more keyword counter of a kind already on the object keeps the
    /// cell's old timestamp instead of restamping every counter of that kind
    /// (CR 613.7c). Engine point `keyword-counter-keeps-stamp` in
    /// `gx-state::event::emit::counters`.
    KeywordCounterKeepsStamp,
    /// A countered spell's trigger hears only a spell that went to the
    /// graveyard, not one a counter sent to exile, hand or library (CR 701.6a,
    /// 603.10e). Engine point `countered-graveyard-only` in
    /// `gx-view::trig_index::zone_classes`.
    CounteredGraveyardOnly,
    /// A spell on the stack lists no "when this spell is countered" row, so its
    /// own trigger never hears the counter (CR 603.10e, 701.6a). Engine point
    /// `countered-stack-row-unlisted` in `gx-view::trig_index::stack_rows`.
    CounteredStackRowUnlisted,
    /// A "put into a graveyard from anywhere" trigger hears only a card that
    /// died on the battlefield, not a milled card (CR 603.1).
    /// Engine point `to-graveyard-misses-mill` in
    /// `gx-view::trig_index::zone_classes`.
    ToGraveyardMissesMill,
    /// A "put into a graveyard from anywhere" row looks back, as a
    /// leaves-the-battlefield ability does, though 603.6c says it never is one
    /// (CR 603.6c, 603.10a): a card's own row is then read on the battlefield
    /// it left, where the graveyard row is not listed. Engine point
    /// `to-graveyard-looks-back` in `gx-view::trig_index::event_entry`.
    ToGraveyardLooksBack,
    /// A card's own "put into a graveyard from anywhere" row looks back when the
    /// card leaves the battlefield, as a leaves-the-battlefield ability does,
    /// and reads the state after the event from any other zone (CR 603.6c).
    /// Engine point `to-graveyard-own-looks-back` in
    /// `gx-view::trig_index::event_entry`.
    ToGraveyardOwnLooksBack,
    /// "That player controls" in a trigger's target reads the ability's
    /// controller instead of the player the event names (CR 603.2). Engine
    /// point `event-player-is-controller` in `gx-core::trigger::player`.
    EventPlayerIsController,
    /// Objects entering the battlefield in one batch are stamped in slot
    /// order, not APNAP order of their controllers (CR 613.7m). Engine point
    /// `stamps-in-slot-order` in `gx-core::act::entering::stamps`.
    StampsInSlotOrder,
    /// An "enters from a graveyard" row hears an arrival from any zone (CR
    /// 603.6a). Engine point `enter-from-any-zone` in
    /// `gx-core::trigger::program`.
    EnterFromAnyZone,
    /// A batched attack row names no player: "that player" of an attack on
    /// you reads seat 0, not the attacker's controller (CR 603.2, 508.3a).
    /// Engine point `batch-attack-names-no-player` in
    /// `gx-core::trigger::player::subject_byte`.
    BatchAttackNamesNoPlayer,
    /// A trigger set off while the triggers are being put joins the same
    /// ordering instead of waiting until all of them are on the stack (CR
    /// 603.3b). Engine point `trigger-during-put-joins-order` in
    /// `gx-core::control::trigger`.
    TriggerDuringPutJoinsOrder,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::KeywordCounterKeepsStamp, "keyword-counter-keeps-stamp"),
    (M::CounteredGraveyardOnly, "countered-graveyard-only"),
    (M::CounteredStackRowUnlisted, "countered-stack-row-unlisted"),
    (M::ToGraveyardMissesMill, "to-graveyard-misses-mill"),
    (M::ToGraveyardLooksBack, "to-graveyard-looks-back"),
    (M::ToGraveyardOwnLooksBack, "to-graveyard-own-looks-back"),
    (M::EventPlayerIsController, "event-player-is-controller"),
    (M::StampsInSlotOrder, "stamps-in-slot-order"),
    (M::EnterFromAnyZone, "enter-from-any-zone"),
    (M::BatchAttackNamesNoPlayer, "batch-attack-names-no-player"),
    (M::TriggerDuringPutJoinsOrder, "trigger-during-put-joins-order"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::KeywordCounterKeepsStamp,
        &["613.7c"],
        &["a-new-keyword-counter-restamps-the-old-ones"],
    ),
    (
        M::CounteredGraveyardOnly,
        &["603.10e", "701.6a"],
        &["a-countered-spell-triggers-wherever-it-goes"],
    ),
    (
        M::CounteredStackRowUnlisted,
        &["603.10e", "701.6a"],
        &["a-spell-triggers-when-it-is-countered"],
    ),
    (
        M::ToGraveyardMissesMill,
        &["603.1"],
        &["a-milled-card-triggers-a-library-to-graveyard-watcher"],
    ),
    (
        M::ToGraveyardLooksBack,
        &["603.6c"],
        &[
            "a-card-put-into-a-graveyard-from-anywhere-does-not-look-back",
            "a-card-put-into-a-graveyard-from-anywhere-leaving-with-its-source-hears-neither",
            "a-card-with-a-from-anywhere-trigger-in-the-graveyard-hears-its-own-move",
            "a-card-with-a-from-anywhere-trigger-hears-its-own-move-from-the-hand",
            "a-card-with-a-from-anywhere-trigger-hears-its-own-move-under-another-controller",
            "a-card-with-a-from-anywhere-trigger-that-lost-its-abilities-still-hears-its-own-move",
        ],
    ),
    (
        M::ToGraveyardOwnLooksBack,
        &["603.6c"],
        &[
            "a-card-with-a-from-anywhere-trigger-in-the-graveyard-hears-its-own-move",
            "a-card-with-a-from-anywhere-trigger-hears-its-own-move-under-another-controller",
            "a-card-with-a-from-anywhere-trigger-that-lost-its-abilities-still-hears-its-own-move",
        ],
    ),
    (
        M::BatchAttackNamesNoPlayer,
        &["508.3a"],
        &[
            "an-attack-on-the-monarch-damages-the-attacker-by-their-own-hand-size",
            "a-batch-attack-on-you-exiles-the-top-card-of-the-attackers-library",
        ],
    ),
    (
        M::EventPlayerIsController,
        &["510.1a"],
        &["a-real-combat-damage-trigger-targets-what-the-damaged-player-controls"],
    ),
    (
        M::StampsInSlotOrder,
        &["613.7m"],
        &["objects-entering-together-are-stamped-in-apnap-order"],
    ),
    (
        M::EnterFromAnyZone,
        &["603.6a"],
        &["an-enters-from-a-graveyard-trigger-ignores-a-cast-creature"],
    ),
    (
        M::EnterFromAnyZone,
        &["603.1"],
        &["a-real-card-hears-what-is-cast-or-enters-from-anywhere-but-a-hand"],
    ),
    (
        M::TriggerDuringPutJoinsOrder,
        &["603.3b"],
        &["a-trigger-set-off-while-triggers-are-put-waits-for-all-of-them"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::KeywordCounterKeepsStamp,
        "gx-state::event::emit::counters",
    ),
    (M::CounteredGraveyardOnly, "gx-view::trig_index"),
    (M::CounteredStackRowUnlisted, "gx-view::trig_index"),
    (M::ToGraveyardMissesMill, "gx-view::trig_index"),
    (M::ToGraveyardLooksBack, "gx-view::trig_index"),
    (M::ToGraveyardOwnLooksBack, "gx-view::trig_index"),
    (M::EventPlayerIsController, "gx-core::trigger::player"),
    (M::StampsInSlotOrder, "gx-core::act::entering::stamps"),
    (M::EnterFromAnyZone, "gx-core::trigger::program"),
    (M::TriggerDuringPutJoinsOrder, "gx-core::control::trigger"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
