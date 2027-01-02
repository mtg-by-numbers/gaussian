// group: EngDamagePair + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_damage_pair`: engine points for
//! per-turn (source, recipient) damage-pair tracking (`marks::link::DAMAGE_PAIR`;
//! CR 120.3, 400.7, 603.10a) and the turn's mark of counters put on an object
//! (`marks::link::COUNTERS_PUT`, CR 122.6) and of what crewed or saddled a permanent
//! (`marks::link::CREWED`, CR 702.122c, 702.171c). Each variant turns on a `gx_state::mutant::on`
//! branch in `gx-core` in debug builds only.

group! {
    EngDamagePair;
    /// `damage_results` never stages a `DAMAGE_PAIR` row (wrong, CR 120.3, 603.10a).
    DamagePairNeverWritten,
    /// Damage-pair reader ignores the source owner and matches any damage pair
    /// for the recipient (wrong, CR 120.3).
    DamagePairIgnoresSource,
    /// Turn sweep skips `DAMAGE_PAIR` rows at `TurnBegin` (wrong, CR 120.3).
    PairSurvivesTurn,
    /// Damage-pair reader matches the slot alone and ignores incarnation bits
    /// after a zone change (wrong, CR 400.7, 120.3).
    PairIgnoresIncarnation,
    /// `toxic::any_record` never writes a `DAMAGE_SEAT_ANY` row, so damage to
    /// a player that is not combat damage is never recorded (wrong, CR 120.3a).
    SeatAnyNeverWritten,
    /// The record of the players a source dealt damage to keeps only the last one
    /// (wrong, CR 120.3a).
    SeatAnyKeepsTheLast,
    /// A combat-only read of the seats a source dealt damage to reads the
    /// any-damage row (wrong, CR 510.2, 120.3a).
    CombatSeatsReadAny,
    /// The read of "dealt damage to the event's object" takes the pair the other
    /// way round: the event's object as the damager (wrong, CR 120.3).
    PairEventReversed,
    /// The read of "dealt damage to the event's object" matches a damage row of
    /// the candidate to any recipient (wrong, CR 120.3).
    PairEventIgnoresRecipient,
    /// A counter of any kind put on an object is remembered as a +1/+1 counter
    /// (wrong, CR 122.6).
    PutAnyIsPlusOne,
    /// Only the last player who put counters on an object is remembered (wrong,
    /// CR 122.6).
    PutKeepsTheLast,
    /// The turn ends and a static ability that asked about its counters is not
    /// looked at again (wrong, CR 611.3a).
    PutStaticNotRewalked,
    /// The creatures tapped to crew or saddle are never noted (wrong, CR 702.122c, 702.171c).
    CrewNeverNoted,
    /// A creature that crewed or saddled any permanent counts for each (wrong, CR 702.171c).
    CrewIgnoresTheVehicle,
    /// Who crewed what is read the other way round (wrong, CR 702.122c, 702.171c).
    CrewReversed,
    /// A creature that crewed a permanent counts as one that saddled it (wrong, CR 702.171c).
    CrewIsSaddle,
    /// What a step dealt damage to is taken for what dealt it (wrong, CR 120.3).
    DamagedSetTakesTheSource,
    /// One player dealt damage this way counts for every player (wrong, CR 120.3).
    HurtSeatsAreEverySeat,
    /// The damage dealt this way is what the last object or player was dealt (wrong, CR 120.3).
    DealtKeepsTheLast,
    /// Counters put by a step count as damage dealt this way (wrong, CR 120.3, 608.2h).
    CountersPutCountAsDealt,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DamagePairNeverWritten, "damage-pair-never-written"),
    (M::DamagePairIgnoresSource, "damage-pair-ignores-source"),
    (M::PairSurvivesTurn, "damage-pair-survives-turn"),
    (M::PairIgnoresIncarnation, "damage-pair-ignores-incarnation"),
    (M::SeatAnyNeverWritten, "damage-seat-any-never-written"),
    (M::SeatAnyKeepsTheLast, "damage-seat-any-keeps-the-last"),
    (M::CombatSeatsReadAny, "damage-seat-combat-reads-any"),
    (M::PairEventReversed, "damage-pair-event-reversed"),
    (
        M::PairEventIgnoresRecipient,
        "damage-pair-ignores-recipient",
    ),
    (M::PutAnyIsPlusOne, "counters-put-any-is-plus-one"),
    (M::PutKeepsTheLast, "counters-put-keeps-the-last"),
    (M::PutStaticNotRewalked, "static-counters-put-not-rewalked"),
    (M::CrewNeverNoted, "crewed-never-noted"),
    (M::CrewIgnoresTheVehicle, "crewed-ignores-the-vehicle"),
    (M::CrewReversed, "crewed-pair-reversed"),
    (M::CrewIsSaddle, "crewed-is-saddled"),
    (M::DamagedSetTakesTheSource, "damaged-set-takes-the-source"),
    (M::HurtSeatsAreEverySeat, "hurt-seats-are-every-seat"),
    (M::DealtKeepsTheLast, "dealt-keeps-the-last"),
    (M::CountersPutCountAsDealt, "counters-put-count-as-dealt"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const DIES: &str = "creature-dealt-damage-by-source-this-turn-dies-triggers";
const BLINK: &str = "creature-returned-after-damage-by-source-does-not-trigger";
const SEAT_ANY: &str = "a-real-instant-exiles-only-a-creature-that-dealt-damage-to-you-this-turn";
const SEAT_OPP: &str =
    "a-real-end-step-trigger-grows-only-a-creature-that-dealt-damage-to-an-opponent";
const SEAT_EACH: &str = "damage-to-each-opponent-at-once-is-recorded-for-the-first";
const RESET: &str = "a-dying-creature-resets-only-the-creatures-that-damaged-it-this-turn";
const SEAT_COMBAT: &str =
    "a-real-trigger-sacrifices-only-a-creature-that-dealt-combat-damage-to-you";

const PUT_FLIES: &str =
    "a-real-creature-flies-only-while-you-put-a-plus-one-counter-on-it-this-turn";
const PUT_ENDS: &str = "a-real-static-is-read-again-when-the-turn-of-its-counter-ends";
const PUT_EACH: &str =
    "a-real-creature-gives-hexproof-to-each-creature-you-put-a-plus-one-counter-on";

const HURT: &str = "a-real-spell-pumps-only-the-creatures-it-dealt-damage";

const HIT_ONE: &str = "a-real-dragon-makes-only-the-player-it-hurt-discard";
const HIT_MANY: &str = "a-real-spell-gains-the-damage-it-dealt-to-each-creature-it-hit";
const HIT_ALL: &str = "a-real-upkeep-damage-with-lifelink-gains-both-amounts";
const NOT_DEALT: &str = "counters-put-after-damage-add-nothing-to-the-damage-dealt";
const SADDLED: &str = "a-real-attack-puts-a-counter-only-on-a-creature-that-saddled-this-mount";
const SACRIFICED: &str = "a-real-mount-sacrifices-a-creature-that-saddled-it-for-its-power";
const LAST_TURN: &str = "a-real-mount-finds-no-creature-that-saddled-it-this-turn";
const MOUNT_DIED: &str = "a-real-mount-that-died-still-knows-what-saddled-it";
const PILOT: &str = "a-real-creature-pays-for-a-combat-only-when-a-vehicle-it-crewed-attacks";
const BOTH: &str = "a-real-copy-is-crewed-then-saddled-and-tells-the-two-apart";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::DamagePairNeverWritten, &["120.3", "603.10a"], &[DIES]),
    (M::DamagePairIgnoresSource, &["120.3"], &[DIES]),
    (M::PairSurvivesTurn, &["120.3"], &[DIES]),
    (M::PairIgnoresIncarnation, &["400.7", "120.3"], &[BLINK]),
    (M::SeatAnyNeverWritten, &["120.3a"], &[SEAT_ANY, SEAT_OPP]),
    (M::SeatAnyKeepsTheLast, &["120.4"], &[SEAT_EACH]),
    (M::CombatSeatsReadAny, &["510.2"], &[SEAT_COMBAT]),
    (M::PairEventReversed, &["120.3"], &[RESET]),
    (M::PairEventIgnoresRecipient, &["120.3"], &[RESET]),
    (M::PutAnyIsPlusOne, &["122.6"], &[PUT_FLIES]),
    (M::PutKeepsTheLast, &["122.6"], &[PUT_EACH]),
    (M::PutStaticNotRewalked, &["611.3a"], &[PUT_ENDS]),
    (M::CrewNeverNoted, &["702.171c"], &[SADDLED, SACRIFICED, LAST_TURN, MOUNT_DIED]),
    (M::CrewIgnoresTheVehicle, &["702.171c"], &[SADDLED, SACRIFICED]),
    (M::CrewReversed, &["702.122c"], &[PILOT]),
    (M::CrewIsSaddle, &["702.171c"], &[BOTH]),
    (M::DamagedSetTakesTheSource, &["120.6"], &[HURT]),
    (M::HurtSeatsAreEverySeat, &["608.2h"], &[HIT_ONE]),
    (M::DealtKeepsTheLast, &["608.2h"], &[HIT_MANY, HIT_ALL]),
    (M::CountersPutCountAsDealt, &["608.2h"], &[NOT_DEALT]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DamagePairNeverWritten, "gx-core::act"),
    (M::DamagePairIgnoresSource, "gx-core::facts"),
    (M::PairSurvivesTurn, "gx-core::control::activate::costs"),
    (M::PairIgnoresIncarnation, "gx-core::facts"),
    (M::SeatAnyNeverWritten, "gx-core::act"),
    (M::SeatAnyKeepsTheLast, "gx-core::act"),
    (M::CombatSeatsReadAny, "gx-core::facts"),
    (M::PairEventReversed, "gx-core::facts"),
    (M::PairEventIgnoresRecipient, "gx-core::facts"),
    (M::PutAnyIsPlusOne, "gx-core::act"),
    (M::PutKeepsTheLast, "gx-core::act"),
    (M::PutStaticNotRewalked, "gx-view::derive"),
    (M::CrewNeverNoted, "gx-core::control::activate::costs"),
    (M::CrewIgnoresTheVehicle, "gx-core::facts"),
    (M::CrewReversed, "gx-core::facts"),
    (M::CrewIsSaddle, "gx-core::facts"),
    (M::DamagedSetTakesTheSource, "gx-state::event::emit"),
    (M::HurtSeatsAreEverySeat, "gx-state::event::emit"),
    (M::DealtKeepsTheLast, "gx-state::event::emit"),
    (M::CountersPutCountAsDealt, "gx-state::event::emit"),
];
