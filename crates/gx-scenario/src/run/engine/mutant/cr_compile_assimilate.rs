// group: CrCompileAssimilate + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_assimilate`: wrong readings of "assimilate"
//! (CR 701.72), each a branch of `gx-front::lower::keyword_act::assimilate` behind
//! `toggle::on("name")`, turned on while the scenario's `oracle` card table is built ([`toggle`]
//! names it).

group! {
    CrCompileAssimilate;
    /// The assimilated card enters without its +1/+1 counter (wrong, CR 701.72b).
    AssimilateWithoutCounter,
    /// The assimilated card keeps the types it has and gains none (wrong, CR 701.72b).
    AssimilateKeepsTypes,
    /// What an instruction says its card is as it enters is left out (wrong, CR 611.2e).
    ArrivalChangesMissing,
    /// A card that attacks as it enters only if it is of a kind never does so (wrong, CR 508.4).
    WhenAttackingNeverSo,
    /// A permanent that enters transformed gets none of the counters it is to enter with (wrong, CR 122.6).
    TurnedArrivalLosesItsCounters,
}

/// No wrong reading is rule-wide: each is claim-scoped to the scenarios that read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

const BOARDS: &[&str] = &[
    "a-real-enchantment-assimilates-a-creature-card-in-any-graveyard-at-the-end-step",
    "a-real-creature-assimilates-only-from-an-opponents-graveyard",
    "a-real-attacker-assimilates-one-creature-card-it-exiled",
    "a-real-spacecraft-assimilates-a-card-it-exiled-or-exiles-a-creature",
    "a-real-queen-assimilates-the-first-creature-card-of-a-library",
];

/// Claim-scoped wrong readings: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::AssimilateWithoutCounter, &["701.72b"], BOARDS),
    (M::AssimilateKeepsTypes, &["701.72b"], BOARDS),
    (
        M::TurnedArrivalLosesItsCounters,
        &["122.6"],
        &["a-spell-that-comes-back-with-its-other-face-has-its-counter", "a-real-god-that-dies-is-its-owners-land-until-its-counters-are-gone"],
    ),
    (
        M::ArrivalChangesMissing,
        &["611.2e"],
        &[
            "a-real-attacked-player-picks-the-creature-that-returns-as-a-vampire",
            "a-real-sorcery-returns-nine-cards-that-are-four-four-creatures",
            "a-real-squire-puts-a-small-creature-in-attacking-and-indestructible",
        ],
    ),
    (
        M::WhenAttackingNeverSo,
        &["508.4"],
        &["a-real-pole-puts-an-enchantment-creature-in-tapped-and-attacking"],
    ),
];

/// The module each wrong reading breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AssimilateWithoutCounter, "gx-front::lower::keyword_act::assimilate"),
    (M::AssimilateKeepsTypes, "gx-front::lower::keyword_act::assimilate"),
    (M::ArrivalChangesMissing, "gx-front::lower::lanes::arrive_changes"),
    (M::WhenAttackingNeverSo, "gx-front::lower::enter::when"),
    (
        M::TurnedArrivalLosesItsCounters,
        "gx-front::lower::lanes::arrive_changes",
    ),
];

/// The toggle name a wrong reading turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::AssimilateWithoutCounter => "assimilate-without-counter",
        M::AssimilateKeepsTypes => "assimilate-keeps-types",
        M::ArrivalChangesMissing => "arrival-changes-missing",
        M::WhenAttackingNeverSo => "when-attacking-never-so",
        M::TurnedArrivalLosesItsCounters => "turned-arrival-loses-its-counters",
    }
}
