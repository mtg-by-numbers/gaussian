//! `gx-scenario::run::engine::mutant::m1_r7`: the wrong engines of the
//! M1R-7 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1R7;
    /// `same_name` counts every candidate of the leg's filter whatever its
    /// name: "three lands" instead of "three lands with the same name"
    /// (CR 602.5b, 201.2).
    SameNameCountsAll,
    /// `requires::mode` passes a `SOURCE_MATCHES` leg without testing the
    /// source: "activate only if this is a creature" offered to a source that
    /// is not one (CR 602.5).
    SourceMatchesIgnored,
    /// `requires::history` holds a turn-tally leg without reading the tally:
    /// "activate only if a creature died this turn" offered when none has
    /// (CR 602.5b).
    ActHistoryIgnored,
    /// `requires::mode` drops the step half of a `YOUR_UPKEEP` leg:
    /// "activate only during your upkeep" offered in every step of the
    /// activator's turn (CR 602.5b, 503.1).
    UpkeepStepIgnored,
    /// `requires::opponent` reads the activator in place of the opponents:
    /// "activate only if an opponent has three or more poison counters"
    /// asks the activator's own (CR 602.5b, 102.2).
    OpponentReadsActivator,
    /// `requires::holds` counts the activator's permanents without reading the
    /// leg's filter: "only if you control a creature with toughness 4 or
    /// greater" holds with any permanent (CR 602.5b).
    ActControlFilterUnread,
    /// The activation walk leaves a candidate's attachment and counter state
    /// unread: no creature is modified, so "an attacking modified creature"
    /// never holds and a per-modified-creature reduction is none (CR 700.9).
    ActWornUnfilled,
    /// What a cost takes is read without its counters: a land with a counter can't be given up
    /// (CR 118.3, 122.1).
    CostCountersUnread,
    /// `requires::different` counts every passing permanent as a value of its
    /// own: "seven differently named lands" holds with seven of one name
    /// (CR 602.5b, 201.2, 105.2).
    ActDifferentCountsObjects,
    /// A both-zones count reads the graveyard alone: "you control a Desert or
    /// a Desert card is in your graveyard" fails with the Desert on the
    /// battlefield (CR 602.5b, 404.1).
    ActYardAndBoardSkipsBoard,
    /// A "fewer than" count is read as "at least": "only if you control no
    /// creatures" needs a creature (CR 602.5b).
    ActFewerReadsAtLeast,
    /// "Only if you have N or more life" reads the life total's rise over the
    /// starting total (CR 602.5b, 119.1).
    ActLifeReadsRise,
    /// `requires::mode` passes a `YOUR_TURN` leg on any turn: "activate only
    /// during your turn" offered on an opponent's turn (CR 602.5b, 102.1).
    ActYourTurnIgnored,
    /// The exile count reads every exiled card, whoever owns it: "only if you
    /// own a card in exile" holds with an opponent's (CR 602.5b, 406.1, 108.3).
    ActExileReadsEveryOwner,
    /// The host test leaves its filter unread: "only if enchanted creature is
    /// white" holds on a green host (CR 602.5b, 303.4).
    ActHostFilterUnread,
    /// "An opponent controls more lands than you" holds on a tie (CR 602.5b).
    ActOpponentMoreTakesEqual,
    /// A per-turn maximum that is a count is read as the most the marks keep:
    /// "no more times than the number of snow Swamps you control" allows a
    /// second use with one (CR 602.5b).
    ActMaxCountUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::SameNameCountsAll, "same-name-counts-all"),
    (M::SourceMatchesIgnored, "source-matches-ignored"),
    (M::ActHistoryIgnored, "act-history-ignored"),
    (M::UpkeepStepIgnored, "upkeep-step-ignored"),
    (M::OpponentReadsActivator, "act-opponent-reads-activator"),
    (M::ActControlFilterUnread, "act-control-filter-unread"),
    (M::ActWornUnfilled, "act-worn-unfilled"),
    (M::CostCountersUnread, "cost-counters-unread"),
    (M::ActDifferentCountsObjects, "act-different-counts-objects"),
    (M::ActYardAndBoardSkipsBoard, "act-yard-and-board-skips-board"),
    (M::ActFewerReadsAtLeast, "act-fewer-reads-at-least"),
    (M::ActLifeReadsRise, "act-life-reads-rise"),
    (M::ActYourTurnIgnored, "act-your-turn-ignored"),
    (M::ActExileReadsEveryOwner, "act-exile-reads-every-owner"),
    (M::ActHostFilterUnread, "act-host-filter-unread"),
    (M::ActOpponentMoreTakesEqual, "act-opponent-more-takes-equal"),
    (M::ActMaxCountUnread, "act-max-count-unread"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SameNameCountsAll,
        &["602.5b"],
        &["an-ability-activated-only-with-three-lands-of-one-name"],
    ),
    (
        M::SourceMatchesIgnored,
        &["602.5"],
        &[
            "an-ability-activated-only-if-its-source-has-power-four",
            "an-ability-activated-only-with-counters-on-its-source",
            "a-real-mana-ability-needs-oil-counters-on-its-source",
            "an-ability-activated-only-while-its-source-is-in-combat",
            "an-ability-activated-only-while-its-source-lacks-defender",
        ],
    ),
    (
        M::ActHistoryIgnored,
        &["602.5"],
        &[
            "an-ability-activated-only-if-a-creature-died-this-turn",
            "a-real-ability-needs-attackers-declared-this-turn",
        ],
    ),
    (
        M::UpkeepStepIgnored,
        &["602.5"],
        &[
            "a-real-ability-activated-only-during-your-upkeep",
            "a-real-graveyard-ability-activated-only-during-your-upkeep",
            "a-real-graveyard-ability-needs-artifacts-and-your-upkeep",
            "a-real-presented-ability-activated-only-during-your-upkeep",
        ],
    ),
    (
        M::OpponentReadsActivator,
        &["602.5"],
        &[
            "an-ability-activated-only-if-an-opponent-has-three-poison-counters",
            "an-ability-activated-only-if-an-opponent-lost-life-this-turn",
            "an-ability-activated-only-during-an-opponents-turn",
            "an-ability-activated-only-if-an-opponent-has-eight-cards-in-their-graveyard",
            "an-ability-activated-only-if-an-opponent-controls-four-lands",
        ],
    ),
    (
        M::ActControlFilterUnread,
        &["602.5"],
        &[
            "a-real-ability-counts-a-creature-by-toughness-or-colour",
            "a-real-graveyard-ability-needs-your-commander-on-the-battlefield",
            "a-real-graveyard-ability-needs-three-artifacts-in-upkeep",
        ],
    ),
    (
        M::ActWornUnfilled,
        &["602.5"],
        &["a-real-ability-reads-modified-creatures"],
    ),
    (
        M::ActWornUnfilled,
        &["700.9"],
        &["a-real-card-comes-back-for-a-modified-creature"],
    ),
    (
        M::CostCountersUnread,
        &["118.3"],
        &["a-real-soldier-gives-up-only-a-land-with-its-counter"],
    ),
    (
        M::ActDifferentCountsObjects,
        &["602.5"],
        &["a-real-ability-needs-different-names-or-colours"],
    ),
    (
        M::ActYardAndBoardSkipsBoard,
        &["602.5"],
        &["a-real-ability-counts-a-subtype-on-the-battlefield-and-in-the-graveyard"],
    ),
    (
        M::ActFewerReadsAtLeast,
        &["602.5"],
        &["a-real-ability-needs-fewer-creatures-or-cards-in-hand"],
    ),
    (
        M::ActLifeReadsRise,
        &["602.5"],
        &["a-real-ability-needs-a-life-total"],
    ),
    (
        M::ActYourTurnIgnored,
        &["602.5"],
        &["a-real-exhaust-ability-activated-only-during-your-turn"],
    ),
    (
        M::ActHistoryIgnored,
        &["602.5"],
        &["a-real-ability-needs-two-conditions-at-once"],
    ),
    (
        M::OpponentReadsActivator,
        &["602.5"],
        &["a-real-ability-needs-two-conditions-at-once"],
    ),
    (
        M::ActExileReadsEveryOwner,
        &["602.5"],
        &["a-real-ability-needs-a-card-you-own-in-exile"],
    ),
    (
        M::ActHostFilterUnread,
        &["602.5"],
        &["a-real-aura-ability-needs-a-white-untapped-host-once-each-turn"],
    ),
    (
        M::ActOpponentMoreTakesEqual,
        &["602.5"],
        &["a-real-ability-needs-an-opponent-with-more-lands"],
    ),
    (
        M::ActMaxCountUnread,
        &["602.5"],
        &["a-real-ability-is-limited-each-turn-by-a-count"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::SameNameCountsAll,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::SourceMatchesIgnored,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::ActHistoryIgnored,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::UpkeepStepIgnored,
        "gx-core::control::activate::costs::requires",
    ),
    (
        M::OpponentReadsActivator,
        "gx-core::control::activate::costs::requires",
    ),
    (M::ActControlFilterUnread, "gx-core::control::activate::costs::requires"),
    (M::ActWornUnfilled, "gx-core::control::activate::costs::pick"),
    (M::CostCountersUnread, "gx-core::control::activate::costs::pick"),
    (M::ActDifferentCountsObjects, "gx-core::control::activate::costs::requires"),
    (M::ActYardAndBoardSkipsBoard, "gx-core::control::activate::costs::requires"),
    (M::ActFewerReadsAtLeast, "gx-core::control::activate::costs::requires"),
    (M::ActLifeReadsRise, "gx-core::control::activate::costs::requires"),
    (M::ActYourTurnIgnored, "gx-core::control::activate::costs::requires"),
    (M::ActExileReadsEveryOwner, "gx-core::control::activate::costs::requires"),
    (M::ActHostFilterUnread, "gx-core::control::activate::costs::requires"),
    (M::ActOpponentMoreTakesEqual, "gx-core::control::activate::costs::requires"),
    (M::ActMaxCountUnread, "gx-core::control::activate::costs::requires"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
