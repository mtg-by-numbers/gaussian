//! `gx-scenario::run::engine::mutant::eng_zone`: engine points for zones,
//! stack objects and nested replacements (CR 400.7f, 616.1g), and (rules
//! sub-orch run 31) rebound's exile and upkeep cast (CR 702.88a, 702.88b), and
//! (run 35) a payment scaled by a count (CR 702.24a), and (run 37) a departed
//! explorer's last known controller (CR 701.44c), and (M1+ run 10) an object's colour count (CR 105.2b). A variant is a
//! one-line wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    EngZone;
    /// A trigger resolving after its source left the battlefield finds no
    /// new object for the source: the Aura that fell off its host keeps no
    /// public `new_ref` (CR 400.7f, 704.5m, 603.6e).
    AuraNewObjectLost,
    /// A permanent spell that resolves leaves the effects scoped to it
    /// behind: the permanent is a new object no record names (CR 400.7a,
    /// 112.4).
    SpellEffectsDropped,
    /// The counters effects had a spell enter with are not put on it (wrong, CR 614.1c).
    SpellGivenCountersDropped,
    /// A second effect that has a spell enter with counters takes the place of the first (wrong,
    /// CR 614.1c, 616.1).
    SpellGivenCountersReplaced,
    /// A permanent spell that resolves leaves live prevention shields naming
    /// it behind: the permanent is a new object no shield row names
    /// (CR 400.7b, 609.7a, 615.8).
    SpellShieldsDropped,
    /// A rebound spell cast from anywhere, not only a hand, is exiled as it
    /// resolves (wrong, CR 702.88a).
    ReboundIgnoresCastZone,
    /// Rebound's exile is a replacement of another class than the other
    /// effects on the spell's move, so it applies first and its controller is
    /// not asked (wrong, CR 616.1, 616.1e).
    ReboundNoChoice,
    /// Rebound's trigger fires at the next upkeep of any player, not its
    /// controller's (wrong, CR 702.88a).
    ReboundAnyUpkeep,
    /// Rebound's trigger is not once-only: a card left in exile triggers again
    /// at every later upkeep (wrong, CR 702.88a, 603.7b).
    ReboundNotOnce,
    /// Rebound's cast pays the card's mana cost (wrong, CR 702.88a, 702.88b).
    ReboundCastPaysManaCost,
    /// Rebound's optional cast asks yes or no instead of one pick list with
    /// `DONE` (wrong, CR 608.2d, 702.88a).
    ReboundMayAsksYesNo,
    /// A scaled payment pays its cost once, whatever the count (wrong, CR
    /// 702.24a).
    PayScaleIgnored,
    /// A scaled non-mana cost leg takes at most one object or life, whatever
    /// the count (wrong, CR 702.24a, 118.3).
    ScaledCostLegTakesOne,
    /// `GET` of a departed object's controller reads nothing, so a gone
    /// permanent's explore reveals no card (wrong, CR 701.44c).
    LkiControllerUnread,
    /// A permanent that leaves the battlefield is not tallied for the seat
    /// that controlled it, so revolt never holds (wrong, CR 701.8a: the
    /// destroyed permanent left).
    LeftBattlefieldUntallied,
    /// `GET` of an object's colour count reads at most one, so a
    /// multicoloured spell counts as one colour (wrong, CR 105.2b).
    ColourCountOne,
    /// `COUNT_DISTINCT` of powers counts the objects, not their different
    /// values (wrong, CR 208.1).
    DistinctCountsObjects,
    /// `COUNT_DISTINCT` of powers reads the printed power, not the power
    /// after every effect (wrong, CR 208.1, 613).
    DistinctReadsPrintedPower,
    /// `COUNT_DISTINCT` of names counts the named objects, not their
    /// different names (wrong, CR 201.2).
    DistinctNamesCountsObjects,
    /// A count of different names keeps the object it asks first, also one of two names that
    /// shares each with another object (wrong, CR 201.2b).
    TwoNamesCountInOrder,
    /// `COUNT_DISTINCT` of the permanents "other than" the source counts the
    /// source's own kinds too (wrong, CR 608.2h).
    DistinctCountsTheSource,
    /// `COUNT_DISTINCT` over a set register counts every permanent, not the set's members (wrong,
    /// CR 608.2c).
    DistinctSetIsTheBattlefield,
    /// An object with every creature type is in no group of a creature type (wrong, CR 702.73a).
    LargestGroupSkipsChangelings,
    /// A static pump of the different basic land types or colours counts the
    /// permanents, not the values among them (wrong, CR 305.6, 105.2).
    StaticDistinctCountsPermanents,
    /// A static pump of the different basic land types counts one type per
    /// land, though a land can have several (wrong, CR 305.6).
    StaticDistinctOneTypePerLand,
    /// A static pump of the different values among permanents "you control"
    /// counts every player's (wrong, CR 613.4c).
    StaticDistinctIgnoresController,
    /// An entering permanent's own enters-tapped / enters-with-counters
    /// modifier always applies inline and is never offered as a CR 616.1e
    /// candidate beside another entering replacement (wrong, CR 614.1c, 616.1e).
    OwnEntryNot616Candidate,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AuraNewObjectLost, "aura-new-object-lost"),
    (M::SpellEffectsDropped, "ce-carry-dropped"),
    (M::SpellGivenCountersDropped, "spell-given-counters-dropped"),
    (M::SpellGivenCountersReplaced, "spell-given-counters-replaced"),
    (M::SpellShieldsDropped, "shield-carry-dropped"),
    (M::ReboundIgnoresCastZone, "rebound-ignores-cast-zone"),
    (M::ReboundNoChoice, "rebound-no-choice"),
    (M::ReboundAnyUpkeep, "rebound-any-upkeep"),
    (M::ReboundNotOnce, "rebound-not-once"),
    (M::ReboundCastPaysManaCost, "rebound-cast-pays-mana-cost"),
    (M::ReboundMayAsksYesNo, "rebound-may-asks-yes-no"),
    (M::LeftBattlefieldUntallied, "left-battlefield-untallied"),
    (M::PayScaleIgnored, "pay-scale-ignored"),
    (M::ScaledCostLegTakesOne, "scaled-cost-leg-takes-one"),
    (M::LkiControllerUnread, "lki-controller-unread"),
    (M::ColourCountOne, "colour-count-one"),
    (M::DistinctCountsObjects, "distinct-counts-objects"),
    (M::DistinctReadsPrintedPower, "distinct-reads-printed-power"),
    (
        M::DistinctNamesCountsObjects,
        "distinct-names-counts-objects",
    ),
    (M::TwoNamesCountInOrder, "two-names-count-in-order"),
    (M::DistinctCountsTheSource, "distinct-counts-the-source"),
    (
        M::DistinctSetIsTheBattlefield,
        "distinct-set-is-the-battlefield",
    ),
    (
        M::LargestGroupSkipsChangelings,
        "largest-group-skips-changelings",
    ),
    (
        M::StaticDistinctCountsPermanents,
        "static-distinct-counts-permanents",
    ),
    (
        M::StaticDistinctOneTypePerLand,
        "static-distinct-one-type-per-land",
    ),
    (
        M::StaticDistinctIgnoresController,
        "static-distinct-ignores-controller",
    ),
    (M::OwnEntryNot616Candidate, "own-entry-not-616-candidate"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AuraNewObjectLost,
        &["400.7f"],
        &["an-aura-trigger-finds-the-card-it-became-after-its-host-left"],
    ),
    (
        M::AuraNewObjectLost,
        &["603.6e"],
        &["a-dies-trigger-finds-the-card-in-the-graveyard"],
    ),
    (
        M::SpellGivenCountersDropped,
        &["614.1c"],
        &[
            "a-spell-enters-with-the-counters-of-each-ability-that-gave-it-some",
            "a-creature-that-enters-as-a-copy-has-the-counters-its-spell-was-given",
        ],
    ),
    (
        M::SpellGivenCountersReplaced,
        &["614.1c"],
        &["a-spell-enters-with-the-counters-of-each-ability-that-gave-it-some"],
    ),
    (
        M::SpellEffectsDropped,
        &["400.7a", "112.4"],
        &[
            "an-effect-on-a-creature-spell-carries-to-the-permanent",
            "a-control-effect-on-a-creature-spell-carries-to-the-permanent",
            "a-keyword-given-to-a-spell-as-it-is-cast-stays-on-its-permanent",
        ],
    ),
    (
        M::SpellShieldsDropped,
        &["400.7b", "609.7a"],
        &[
            "a-chosen-source-prevention-shield-carries-to-the-permanent",
            "a-real-chosen-creature-spell-is-the-source-as-the-permanent-it-becomes",
        ],
    ),
    (
        M::ReboundIgnoresCastZone,
        &["702.88", "702.88a"],
        &["a-real-rebound-spell-is-exiled-and-cast-again-at-the-next-upkeep"],
    ),
    (
        M::ReboundNoChoice,
        &["616.1", "616.1e"],
        &["rebound-and-an-exile-instead-effect-are-one-choice-of-the-caster"],
    ),
    (
        M::ReboundAnyUpkeep,
        &["702.88", "702.88a"],
        &[
            "a-real-rebound-spell-is-exiled-and-cast-again-at-the-next-upkeep",
            "a-real-rebound-spell-not-cast-stays-in-exile",
        ],
    ),
    (
        M::ReboundNotOnce,
        &["702.88a"],
        &["a-real-rebound-spell-not-cast-stays-in-exile"],
    ),
    (
        M::ReboundCastPaysManaCost,
        &["702.88b"],
        &["a-real-rebound-spell-is-exiled-and-cast-again-at-the-next-upkeep"],
    ),
    (
        M::ReboundMayAsksYesNo,
        &["702.88a"],
        &[
            "a-real-rebound-spell-is-exiled-and-cast-again-at-the-next-upkeep",
            "a-real-rebound-spell-not-cast-stays-in-exile",
        ],
    ),
    (
        M::PayScaleIgnored,
        &["702.24", "702.24a"],
        &[
            "a-real-cumulative-upkeep-creature-pays-for-each-age-counter",
            "a-real-cumulative-upkeep-creature-is-sacrificed-when-the-total-is-unpayable",
        ],
    ),
    (
        M::ScaledCostLegTakesOne,
        &["702.24a"],
        &[
            "a-real-sphinx-cumulative-upkeep-discards-per-age-counter-and-draws-on-death",
            "a-real-construct-cumulative-upkeep-sacrifices-creatures-per-age-counter",
            "a-real-kraken-cumulative-upkeep-sacrifices-lands-per-age-counter",
        ],
    ),
    (
        M::LkiControllerUnread,
        &["701.44c"],
        &["a-real-explore-by-a-gone-permanent-still-reveals"],
    ),
    (
        M::LeftBattlefieldUntallied,
        &["701.8a"],
        &["a-real-revolt-spell-destroys-a-bigger-creature-after-your-permanent-left"],
    ),
    (
        M::ColourCountOne,
        &["105.2b"],
        &["a-real-cast-trigger-counts-the-spells-colours"],
    ),
    (
        M::DistinctCountsObjects,
        &["208.1"],
        &["the-different-powers-are-counted-after-every-effect"],
    ),
    (
        M::DistinctCountsObjects,
        &["608.2h"],
        &[
            "a-real-spell-draws-for-each-different-mana-value-among-permanents",
            "a-real-attack-trigger-counts-the-kinds-of-counters-among-your-permanents",
        ],
    ),
    (
        M::DistinctCountsObjects,
        &["701.34a"],
        &["a-real-creature-proliferates-once-for-each-planeswalker-type-of-its-controller"],
    ),
    (
        M::LargestGroupSkipsChangelings,
        &["702.73a"],
        &["a-real-changeling-is-in-the-largest-group-of-every-creature-type"],
    ),
    (
        M::DistinctReadsPrintedPower,
        &["208.1"],
        &["the-different-powers-are-counted-after-every-effect"],
    ),
    (
        M::DistinctNamesCountsObjects,
        &["107.1"],
        &["the-different-names-among-a-group-count-once-each"],
    ),
    (
        M::TwoNamesCountInOrder,
        &["201.2a"],
        &["a-count-of-different-names-does-not-depend-on-the-order-of-two-names"],
    ),
    (
        M::DistinctCountsTheSource,
        &["608.2h"],
        &["an-impulse-exile-counts-the-kinds-among-other-permanents"],
    ),
    (
        M::DistinctSetIsTheBattlefield,
        &["608.2h"],
        &[
            "a-real-discard-makes-a-token-for-each-card-type-discarded",
            "a-real-attacker-draws-for-the-card-types-every-player-discarded",
        ],
    ),
    (
        M::StaticDistinctCountsPermanents,
        &["305.6", "105.2"],
        &[
            "a-real-static-pump-counts-the-basic-land-types-among-your-lands",
            "a-real-static-pump-counts-the-colours-among-your-allies",
        ],
    ),
    (
        M::StaticDistinctOneTypePerLand,
        &["305.6"],
        &["a-real-static-pump-counts-the-basic-land-types-among-your-lands"],
    ),
    (
        M::StaticDistinctIgnoresController,
        &["305.6", "105.2"],
        &[
            "a-real-static-pump-counts-the-basic-land-types-among-your-lands",
            "a-real-static-pump-counts-the-colours-among-your-allies",
        ],
    ),
    (
        M::OwnEntryNot616Candidate,
        &["616.1", "616.1e", "614.1c", "614.12"],
        &["own-enters-tapped-with-counters-is-ordered-with-an-opponents-enters-tapped"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AuraNewObjectLost, "gx-core::act::lki::read"),
    (M::SpellEffectsDropped, "gx-state::event::emit::ce"),
    (M::SpellGivenCountersDropped, "gx-core::act::entering::spell_fact"),
    (M::SpellGivenCountersReplaced, "gx-core::exec::status"),
    (M::SpellShieldsDropped, "gx-state::event::emit::shields"),
    (M::ReboundIgnoresCastZone, "gx-view::repl_index::rebound"),
    (M::ReboundNoChoice, "gx-view::repl_index::rebound"),
    (M::ReboundAnyUpkeep, "gx-core::trigger::rebound"),
    (M::ReboundNotOnce, "gx-core::trigger::rebound"),
    (M::ReboundCastPaysManaCost, "gx-core::trigger::rebound"),
    (M::ReboundMayAsksYesNo, "gx-core::trigger::rebound"),
    (M::PayScaleIgnored, "gx-core::exec::pay"),
    (M::ScaledCostLegTakesOne, "gx-core::exec::pay"),
    (M::LkiControllerUnread, "gx-core::exec::each"),
    (M::LeftBattlefieldUntallied, "gx-core::act::tally"),
    (M::ColourCountOne, "gx-core::exec::each"),
    (M::DistinctCountsObjects, "gx-core::exec::query"),
    (M::DistinctReadsPrintedPower, "gx-core::exec::query"),
    (M::DistinctNamesCountsObjects, "gx-core::exec::query"),
    (M::TwoNamesCountInOrder, "gx-view::chars::values"),
    (M::DistinctCountsTheSource, "gx-core::exec::query"),
    (M::DistinctSetIsTheBattlefield, "gx-core::exec::query"),
    (M::LargestGroupSkipsChangelings, "gx-view::chars::values"),
    (
        M::StaticDistinctCountsPermanents,
        "gx-view::chars::scope::count",
    ),
    (
        M::StaticDistinctOneTypePerLand,
        "gx-view::chars::scope::count",
    ),
    (
        M::StaticDistinctIgnoresController,
        "gx-view::chars::scope::count",
    ),
    (M::OwnEntryNot616Candidate, "gx-core::act::entering::own"),
];
