// group: EngTurnRule + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_turn_rule`: engine points for the
//! rules an effect gives a seat for the turn (CR 611.2a, 305.2, 514.2). A
//! variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngTurnRule;
    /// Two grants of one rule count as one: the number of the first row is the
    /// whole of it (wrong, CR 305.2).
    TurnRuleCountsOnce,
    /// The row is owned by the ability's source, not by the object that
    /// resolves: a source gone as it resolves gives nothing, and one source
    /// that gives the rule twice keeps one row (wrong, CR 113.7a, 305.2).
    TurnRuleOwnedBySource,
    /// The mark a "next spell" rule left on a spell is not read by a counter (wrong, CR 101.2).
    NextUncounterableUnread,
    /// The rule for this turn's spells is not read by a counter (wrong, CR 611.2c).
    TurnUncounterableUnread,
    /// A "next spell" rule is not used up: every later spell is covered too (wrong, CR 611.2a).
    NextUncounterableNotUsedUp,
    /// The rule for this turn's spells covers a copy put on the stack too (wrong, CR 707.10).
    TurnUncounterableTakesACopy,
    /// Of two "next spell" rules about the type chosen, each reads the type of the first (wrong, CR 607.2d).
    NextSpellTypeOfTheFirstRule,
    /// The +1/+1 counter a "next spell" rule puts on the creature as it enters is dropped (wrong, CR 614.1c).
    NextSpellPlusOneDropped,
    /// The resolve-to-hand replacement a "next spell" rule gives a spell is dropped (wrong, CR 608.2n, 614.1a).
    NextSpellToHandDropped,
    /// A "next spell from hand" rule is used up by a spell cast from another zone too (wrong, CR 611.2a).
    NextHandIgnoresFromHand,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TurnRuleCountsOnce, "turn-rule-counts-once"),
    (M::TurnRuleOwnedBySource, "turn-rule-owned-by-source"),
    (M::NextUncounterableUnread, "next-uncounterable-unread"),
    (M::TurnUncounterableUnread, "turn-uncounterable-unread"),
    (
        M::NextUncounterableNotUsedUp,
        "next-uncounterable-not-used-up",
    ),
    (
        M::TurnUncounterableTakesACopy,
        "turn-uncounterable-takes-a-copy",
    ),
    (
        M::NextSpellTypeOfTheFirstRule,
        "next-spell-type-of-the-first-rule",
    ),
    (M::NextSpellPlusOneDropped, "next-spell-plus-one-dropped"),
    (M::NextSpellToHandDropped, "next-spell-to-hand-dropped"),
    (M::NextHandIgnoresFromHand, "next-hand-ignores-from-hand"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const SACRIFICED: &str = "a-permanent-sacrificed-as-the-cost-still-gives-its-land-plays";
const TWICE: &str = "a-permanent-activated-twice-gives-its-land-plays-twice";
const GRANTS: &str = "a-rule-for-the-turn-gives-additional-land-plays-until-it-ends";
const NEXT: &str = "a-real-the-next-spell-cannot-be-countered-and-the-one-after-it-can";
const TWO: &str = "a-real-two-next-spell-rules-are-both-about-the-same-spell";
const EACH: &str = "a-real-creature-spells-you-cast-this-turn-cannot-be-countered";
const SORCERY: &str =
    "a-real-next-sorcery-is-cast-in-another-players-turn-and-the-one-after-it-is-not";
const NORMAL: &str = "a-real-next-sorcery-cast-in-a-main-phase-uses-the-permission-up";
const TYPES: &str = "a-real-two-next-spell-permissions-of-two-chosen-types-keep-their-own-type";
const CHANGELING: &str =
    "a-real-changeling-spell-uses-up-the-next-spell-permissions-of-two-types";
const COPY: &str = "a-real-a-copy-of-a-creature-spell-you-cast-can-be-countered";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::TurnRuleCountsOnce, &["305.2"], &[GRANTS]),
    (M::TurnRuleOwnedBySource, &["305.2"], &[SACRIFICED, TWICE]),
    (M::NextUncounterableUnread, &["101.2"], &[NEXT, TWO]),
    (M::TurnUncounterableUnread, &["101.2"], &[EACH]),
    (M::NextUncounterableNotUsedUp, &["701.6a"], &[NEXT, TWO]),
    (M::TurnUncounterableTakesACopy, &["707.10"], &[COPY]),
    (M::NextUncounterableNotUsedUp, &["601.3e"], &[SORCERY, NORMAL, CHANGELING]),
    (M::NextSpellTypeOfTheFirstRule, &["607.2d"], &[TYPES]),
    (
        M::NextSpellPlusOneDropped,
        &["614.1c"],
        &[
            "a-real-next-creature-spell-has-flash-cannot-be-countered-and-enters-with-a-counter",
            "two-real-next-creature-spells-stack-two-counters-on-the-next-creature",
        ],
    ),
    (
        M::NextSpellToHandDropped,
        &["608.2n"],
        &["a-real-next-instant-from-hand-returns-to-hand-as-it-resolves"],
    ),
    (
        M::NextHandIgnoresFromHand,
        &["608.2n"],
        &["a-real-next-instant-from-hand-is-used-up-if-countered-and-spares-flashback"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TurnRuleCountsOnce, "gx-core::marks"),
    (M::TurnRuleOwnedBySource, "gx-core::exec"),
    (M::TurnUncounterableTakesACopy, "gx-core::marks"),
    (M::NextUncounterableUnread, "gx-core::marks"),
    (M::TurnUncounterableUnread, "gx-core::marks"),
    (
        M::NextUncounterableNotUsedUp,
        "gx-core::control::cast::until_cast",
    ),
    (M::NextSpellTypeOfTheFirstRule, "gx-core::marks"),
    (
        M::NextSpellPlusOneDropped,
        "gx-core::control::cast::until_cast",
    ),
    (
        M::NextSpellToHandDropped,
        "gx-core::control::cast::until_cast",
    ),
    (
        M::NextHandIgnoresFromHand,
        "gx-core::control::cast::until_cast",
    ),
];
