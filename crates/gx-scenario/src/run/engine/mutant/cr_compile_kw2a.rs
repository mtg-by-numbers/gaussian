//! `gx-scenario::run::engine::mutant::cr_compile_kw2a`: keyword wrong
//! compiles (prowess, reinforce, For Mirrodin!, job select, fabricate,
//! mentor, evolve, undying, persist, suspend, cumulative upkeep, backup), the wrong engines that break the producer itself
//! (docs/hld/16-scenarios.md, "Oracle faces"). A variant is a one-line wrong
//! branch in `gx-front` behind `toggle::on("name")`, turned on while the
//! scenario's `oracle` card table is built ([`toggle`] names it). To add one:
//! add the variant to `group!`, a `toggle` arm, a `SCOPED` row (CR ids, the
//! scenario stems that must fail on it) and a `HOMES` row, and the toggle call
//! site.

group! {
    CrCompileKw2a;
    /// Prowess triggers on every spell its controller casts, creature spells
    /// too (wrong, CR 702.108a).
    ProwessHearsCreatureSpells,
    /// A second equal prowess instance is dropped, so the creature has one
    /// trigger (wrong, CR 702.108b).
    ProwessInstancesMerged,
    /// A token made with prowess, cascade or cumulative upkeep has the trigger alone and not the
    /// keyword (wrong, CR 111.3, 702.108a).
    TokenKeywordWordDropped,
    /// A permanent given cumulative upkeep has the trigger alone and not the keyword (wrong, CR 613.1f).
    GrantedKeywordMarkerDropped,
    /// Reinforce N puts N + 1 +1/+1 counters on the target (wrong, CR 702.77a).
    ReinforceOneExtraCounter,
    /// For Mirrodin! creates the Rebel but never attaches the Equipment to it
    /// (wrong, CR 702.163a).
    ForMirrodinAttachDropped,
    /// Job select creates the Hero but never attaches the Equipment to it
    /// (wrong, CR 702.182a).
    JobSelectAttachDropped,
    /// Fabricate always puts the counters: no choice, and no Servos when the
    /// permanent is gone (wrong, CR 702.123a).
    FabricateAlwaysCounters,
    /// Mentor may target any attacking creature, not only one with lesser
    /// power (wrong, CR 702.134a).
    MentorAnyPower,
    /// Training fires beside any other attacker, not only a greater-power one
    /// (wrong, CR 702.149a).
    TrainingAnyPower,
    /// Battle cry pumps its own source too, not only each other attacking
    /// creature (wrong, CR 702.91a).
    BattleCryPumpsSource,
    /// Battle cry's pump never ends at the cleanup step (wrong, CR 702.91a,
    /// 514.2).
    BattleCryNeverEnds,
    /// Evolve compares power alone, never toughness (wrong, CR 702.100a).
    EvolvePowerOnly,
    /// Evolve puts its counter without testing the sizes again on resolution
    /// (wrong, CR 702.100a, 603.4).
    EvolveNoResolutionTest,
    /// Undying returns the creature even when it had a +1/+1 counter (wrong,
    /// CR 702.93a).
    UndyingIgnoresCounters,
    /// Persist returns the creature even when it had a -1/-1 counter (wrong,
    /// CR 702.79a).
    PersistIgnoresCounters,
    /// Persist's "if it had no -1/-1 counters" tests +1/+1 counters instead
    /// (wrong, CR 702.79a).
    PersistReadsPlusCounters,
    /// Living metal makes the permanent an artifact creature on opponents' turns too
    /// (wrong, CR 702.161a).
    LivingMetalAlwaysCreature,
    /// Suspend exiles the card with one time counter, whatever its N (wrong,
    /// CR 702.62a).
    SuspendOneCounter,
    /// Cumulative upkeep pays its cost once, whatever the age counters
    /// (wrong, CR 702.24a).
    CumulativeUpkeepPaysOnce,
    /// Cumulative upkeep puts no age counter (wrong, CR 702.24a).
    CumulativeUpkeepNoAge,
    /// Cumulative upkeep keeps the permanent when the cost is not paid
    /// (wrong, CR 702.24a).
    CumulativeUpkeepKeepsUnpaid,
    /// Cumulative upkeep's paid/declined trigger is dropped (wrong, CR 702.24a).
    CumulativeUpkeepTriggerDropped,
    /// Cumulative upkeep's declined trigger hangs on the sacrifice succeeding
    /// instead of on not paying alone (wrong, CR 702.24a, 101.2).
    CumulativeUpkeepDeclinedNeedsSacrifice,
    /// Backup puts its counters but grants nothing (wrong, CR 702.165a).
    BackupGrantDropped,
    /// Backup grants only while the backup creature is still on the
    /// battlefield as the ability resolves (wrong, CR 702.165d).
    BackupGrantNeedsSource,
}

/// No wrong compile is rule-wide: each is claim-scoped to the scenarios that
/// read the card text it breaks.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ProwessHearsCreatureSpells,
        &["702.108a"],
        &["prowess-pumps-only-on-a-noncreature-spell"],
    ),
    (
        M::ProwessInstancesMerged,
        &["702.108b"],
        &["a-real-two-prowess-instances-each-pump-the-creature"],
    ),
    (
        M::TokenKeywordWordDropped,
        &["111.3", "702.108a"],
        &["a-real-token-made-with-prowess-has-the-keyword-and-its-trigger"],
    ),
    (
        M::GrantedKeywordMarkerDropped,
        &["702.24a"],
        &["a-real-creature-given-cumulative-upkeep-has-the-keyword"],
    ),
    (
        M::ReinforceOneExtraCounter,
        &["702.77a"],
        &["reinforce-discards-the-card-for-counters-on-a-creature"],
    ),
    (
        M::ForMirrodinAttachDropped,
        &["702.163", "702.163a"],
        &["a-real-for-mirrodin-equipment-makes-a-rebel-and-attaches"],
    ),
    (
        M::JobSelectAttachDropped,
        &["702.182", "702.182a"],
        &["a-real-job-select-equipment-makes-a-hero-and-attaches"],
    ),
    (
        M::FabricateAlwaysCounters,
        &["702.123a"],
        &["a-real-fabricate-creature-takes-counters-or-servos"],
    ),
    (
        M::MentorAnyPower,
        &["702.134a"],
        &["a-real-mentor-creature-grows-a-lesser-attacker"],
    ),
    (
        M::TrainingAnyPower,
        &["702.149a"],
        &["a-real-training-creature-stays-beside-an-equal-attacker"],
    ),
    (
        M::BattleCryPumpsSource,
        &["702.91a"],
        &[
            "a-real-battle-cry-creature-pumps-each-other-attacker",
            "two-battle-cry-creatures-pump-each-other-and-a-third-attacker",
        ],
    ),
    (
        M::BattleCryNeverEnds,
        &["702.91a"],
        &["a-battle-cry-pump-ends-at-cleanup"],
    ),
    (
        M::EvolvePowerOnly,
        &["702.100a"],
        &["a-real-evolve-creature-grows-on-greater-power-or-toughness"],
    ),
    (
        M::EvolveNoResolutionTest,
        &["702.100a"],
        &["a-real-evolve-creature-grows-on-greater-power-or-toughness"],
    ),
    (
        M::UndyingIgnoresCounters,
        &["702.93a"],
        &[
            "a-real-undying-creature-returns-once-with-a-counter",
            "a-real-static-undying-grant-returns-a-creature-once",
        ],
    ),
    (M::PersistIgnoresCounters, &["702.79a"], &["a-real-persist-creature-returns-once-with-a-counter"]),
    (
        M::PersistReadsPlusCounters,
        &["702.79a"],
        &["a-real-persist-creature-with-a-plus-counter-still-returns"],
    ),
    (
        M::SuspendOneCounter,
        &["702.62a"],
        &["a-real-suspend-card-is-exiled-with-its-time-counters"],
    ),
    (
        M::CumulativeUpkeepPaysOnce,
        &["702.24", "702.24a"],
        &[
            "a-real-cumulative-upkeep-creature-pays-for-each-age-counter",
            "a-real-cumulative-upkeep-creature-is-sacrificed-when-the-total-is-unpayable",
        ],
    ),
    (
        M::CumulativeUpkeepNoAge,
        &["702.24a"],
        &[
            "a-real-cumulative-upkeep-creature-pays-for-each-age-counter",
            "a-real-cumulative-upkeep-creature-is-sacrificed-when-its-controller-declines",
        ],
    ),
    (
        M::CumulativeUpkeepKeepsUnpaid,
        &["702.24a"],
        &[
            "a-real-cumulative-upkeep-creature-is-sacrificed-when-the-total-is-unpayable",
            "a-real-cumulative-upkeep-creature-is-sacrificed-when-its-controller-declines",
        ],
    ),
    (
        M::CumulativeUpkeepTriggerDropped,
        &["702.24a"],
        &[
            "a-real-enchantment-declined-cumulative-upkeep-deals-damage-by-age-counters",
            "a-real-enchantment-paid-cumulative-upkeep-searches-creature-by-age-counters",
        ],
    ),
    (
        M::CumulativeUpkeepDeclinedNeedsSacrifice,
        &["702.24a", "101.2"],
        &["a-real-enchantment-declined-cumulative-upkeep-still-triggers-when-cant-be-sacrificed"],
    ),
    (
        M::BackupGrantDropped,
        &["702.165a"],
        &["a-real-backup-creature-grows-and-arms-another-creature"],
    ),
    (
        M::BackupGrantNeedsSource,
        &["702.165d"],
        &["a-real-backup-grant-stays-when-the-backup-creature-leaves"],
    ),
    (
        M::LivingMetalAlwaysCreature,
        &["702.161a"],
        &[
            "a-real-living-metal-vehicle-is-a-creature-only-on-your-turn",
            "a-real-living-metal-intel-counters-and-convert",
            "a-real-living-metal-monarch-convert-and-draw-life-loss",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ProwessHearsCreatureSpells, "gx-front::lower::mech"),
    (M::ProwessInstancesMerged, "gx-front::lower::dedup"),
    (M::TokenKeywordWordDropped, "gx-front::lower::tokens"),
    (M::GrantedKeywordMarkerDropped, "gx-front::lower::grant"),
    (M::ReinforceOneExtraCounter, "gx-front::lower::mech"),
    (M::ForMirrodinAttachDropped, "gx-front::lower::mech::kw3"),
    (M::JobSelectAttachDropped, "gx-front::lower::mech::kw3"),
    (M::FabricateAlwaysCounters, "gx-front::lower::mech::kw3"),
    (M::MentorAnyPower, "gx-front::lower::mech::kw3"),
    (M::TrainingAnyPower, "gx-front::lower::mech::kw3"),
    (M::BattleCryPumpsSource, "gx-front::lower::mech::kw3"),
    (M::BattleCryNeverEnds, "gx-front::lower::mech::kw3"),
    (M::EvolvePowerOnly, "gx-front::lower::mech::kw3::kw4"),
    (M::EvolveNoResolutionTest, "gx-front::lower::mech::kw3::kw4"),
    (M::UndyingIgnoresCounters, "gx-front::lower::mech::kw3::kw4::returns"),
    (M::PersistIgnoresCounters, "gx-front::lower::mech::kw3::kw4::returns"),
    (M::PersistReadsPlusCounters, "gx-front::lower::mech::kw3::kw4::returns"),
    (M::SuspendOneCounter, "gx-compile::mech::suspend"),
    (M::CumulativeUpkeepPaysOnce, "gx-front::lower::mech::kw3::cumulative"),
    (M::CumulativeUpkeepNoAge, "gx-front::lower::mech::kw3::cumulative"),
    (M::CumulativeUpkeepKeepsUnpaid, "gx-front::lower::mech::kw3::cumulative"),
    (
        M::CumulativeUpkeepTriggerDropped,
        "gx-front::lower::mech::kw3::cumulative",
    ),
    (
        M::CumulativeUpkeepDeclinedNeedsSacrifice,
        "gx-front::lower::mech::kw3::cumulative",
    ),
    (M::BackupGrantDropped, "gx-front::lower::backup"),
    (M::BackupGrantNeedsSource, "gx-front::lower::backup"),
    (M::LivingMetalAlwaysCreature, "gx-front::lower::mech::kw3"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ProwessHearsCreatureSpells => "prowess-hears-creature-spells",
        M::ProwessInstancesMerged => "prowess-instances-merged",
        M::TokenKeywordWordDropped => "token-keyword-word-dropped",
        M::GrantedKeywordMarkerDropped => "granted-keyword-marker-dropped",
        M::ReinforceOneExtraCounter => "reinforce-one-extra-counter",
        M::ForMirrodinAttachDropped => "for-mirrodin-attach-dropped",
        M::JobSelectAttachDropped => "job-select-attach-dropped",
        M::FabricateAlwaysCounters => "fabricate-always-counters",
        M::MentorAnyPower => "mentor-any-power",
        M::TrainingAnyPower => "training-any-power",
        M::BattleCryPumpsSource => "battle-cry-pumps-source",
        M::BattleCryNeverEnds => "battle-cry-never-ends",
        M::EvolvePowerOnly => "evolve-power-only",
        M::EvolveNoResolutionTest => "evolve-no-resolution-test",
        M::UndyingIgnoresCounters => "undying-ignores-counters",
        M::PersistIgnoresCounters => "persist-ignores-counters",
        M::PersistReadsPlusCounters => "persist-reads-plus-counters",
        M::SuspendOneCounter => "suspend-one-counter",
        M::CumulativeUpkeepPaysOnce => "cumulative-upkeep-pays-once",
        M::CumulativeUpkeepNoAge => "cumulative-upkeep-no-age",
        M::CumulativeUpkeepKeepsUnpaid => "cumulative-upkeep-keeps-unpaid",
        M::CumulativeUpkeepTriggerDropped => "cumulative-upkeep-trigger-dropped",
        M::CumulativeUpkeepDeclinedNeedsSacrifice => "cumulative-upkeep-declined-needs-sacrifice",
        M::BackupGrantDropped => "backup-grant-dropped",
        M::BackupGrantNeedsSource => "backup-grant-needs-source",
        M::LivingMetalAlwaysCreature => "living-metal-always-creature",
    }
}
