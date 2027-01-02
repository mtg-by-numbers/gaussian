// group: ActivationCosts + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::activation_costs`: engine points for what other objects change in the cost of
//! an activated ability (CR 601.2f, 602.2b, 118.7). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`, compiled in a debug build only.

group! {
    ActivationCosts;
    /// Nothing changes what an ability costs (wrong, CR 602.2b).
    AbilityCostChangeUnread,
    /// A change for one sort of ability is for every sort (wrong, CR 702.6a, 702.49a).
    AbilityCostOfAnySort,
    /// "You" and "your opponents" are whoever activates it (wrong, CR 109.5).
    AbilityCostIsAnyones,
    /// Whatever the source or the target is, it counts (wrong, CR 601.2f).
    AbilityCostFilterIgnored,
    /// A change under a condition holds always (wrong, CR 611.3a).
    AbilityCostUnconditional,
    /// An ability that cost no mana is not given a mana cost (wrong, CR 118.5, 601.2f).
    FreeAbilityStaysFree,
    /// What the printed cost has no more of is lost, though X adds generic mana (wrong, CR 107.3a, 601.2f).
    AbilityCostCutSparesX,
    /// What a card plotted from a hand costs less, one plotted from a library does too (wrong, CR 601.2f).
    PlotCostLessFromALibrary,
    /// A change for every activated ability is for plotting a card too (wrong, CR 116.2k, 601.2f).
    PlottingCostsAsAnAbility,
    /// Unlocking a door costs what activating an ability does (wrong, CR 116.2m, 601.2f).
    UnlockingCostsAsAnAbility,
    /// A change that an object was given for its own abilities is not counted (wrong, CR 707.9a, 113.10).
    GivenAbilityCostChangeUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AbilityCostChangeUnread, "ability-cost-change-unread"),
    (M::AbilityCostOfAnySort, "ability-cost-of-any-sort"),
    (M::AbilityCostIsAnyones, "ability-cost-is-anyones"),
    (M::AbilityCostFilterIgnored, "ability-cost-filter-ignored"),
    (M::AbilityCostUnconditional, "ability-cost-unconditional"),
    (M::FreeAbilityStaysFree, "free-ability-stays-free"),
    (M::AbilityCostCutSparesX, "ability-cost-cut-spares-x"),
    (M::PlotCostLessFromALibrary, "plot-cost-less-from-a-library"),
    (M::PlottingCostsAsAnAbility, "plotting-costs-as-an-ability"),
    (M::UnlockingCostsAsAnAbility, "unlocking-costs-as-an-ability"),
    (M::GivenAbilityCostChangeUnread, "given-ability-cost-change-unread"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const LADY: &str = "a-real-lady-takes-one-off-each-equip-of-her-player-and-no-reconfigure";
const WHIP: &str = "a-real-war-whip-takes-one-off-the-equip-of-other-equipment-alone";
const RUNNER: &str = "a-real-dwarf-is-equipped-for-two-less-and-nobody-else-is";
const FIELD: &str = "a-real-field-asks-two-more-for-each-ability-but-mana-abilities";
const TAKER: &str = "a-real-taker-asks-one-more-of-opponents-in-its-players-turn-alone";
const GLASS: &str = "a-real-spirit-asks-one-mana-for-the-loyalty-abilities-of-opponents";
const TALL: &str = "a-real-giant-takes-three-off-the-x-of-a-power-up";
const LIBRARY: &str = "a-real-bear-takes-two-off-a-plot-from-the-hand-and-none-from-the-library";
const PLOTTED: &str = "a-real-field-asks-nothing-more-of-a-card-that-is-plotted";
const DOORS: &str = "a-real-glimmer-takes-one-off-each-door-its-player-unlocks";
const GENERIC: &str = "a-real-glimmer-takes-generic-mana-alone-off-the-doors-of-its-player";
const TWO: &str = "two-real-glimmers-take-two-off-a-door";
const OPENED: &str = "a-real-field-asks-nothing-more-of-a-door-that-is-unlocked";
const COPIED: &str =
    "a-real-fighter-copies-an-equipment-whose-copy-costs-two-less-to-equip-until-an-upkeep";
const COLOURED: &str =
    "a-real-fighters-copy-of-an-equipment-keeps-the-coloured-mana-of-its-equip-cost";
const RECOPIED: &str = "a-copy-of-a-real-fighters-token-equips-for-two-less-too-and-stays";
const GIVEN_AWAY: &str =
    "a-real-fighters-token-that-an-opponent-controls-is-not-sacrificed-and-equips-for-less";
const TWINS: &str = "a-real-fighters-two-tokens-for-one-copy-are-both-sacrificed";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::AbilityCostChangeUnread, &["601.2f"], &[LADY, FIELD, RUNNER]),
    (M::AbilityCostOfAnySort, &["601.2f"], &[LADY]),
    (M::AbilityCostIsAnyones, &["601.2f"], &[LADY, TAKER]),
    (M::AbilityCostFilterIgnored, &["601.2f"], &[WHIP, RUNNER, GLASS]),
    (M::AbilityCostUnconditional, &["601.2f"], &[TAKER]),
    (M::FreeAbilityStaysFree, &["601.2f"], &[FIELD, GLASS]),
    (M::AbilityCostCutSparesX, &["601.2f"], &[TALL]),
    (M::PlotCostLessFromALibrary, &["601.2f"], &[LIBRARY]),
    (M::PlottingCostsAsAnAbility, &["601.2f"], &[PLOTTED]),
    (M::UnlockingCostsAsAnAbility, &["601.2f"], &[DOORS, GENERIC, TWO, OPENED]),
    (M::GivenAbilityCostChangeUnread, &["707.9a"], &[COPIED, COLOURED, RECOPIED, GIVEN_AWAY, TWINS]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AbilityCostChangeUnread, "gx-core::control::cast::costmods::abilities"),
    (M::AbilityCostOfAnySort, "gx-core::control::cast::costmods::abilities"),
    (M::AbilityCostIsAnyones, "gx-core::control::cast::costmods::abilities"),
    (M::AbilityCostFilterIgnored, "gx-core::control::cast::costmods::abilities"),
    (M::AbilityCostUnconditional, "gx-core::control::cast::costmods::abilities"),
    (M::FreeAbilityStaysFree, "gx-core::control::activate::costs::reduce"),
    (M::AbilityCostCutSparesX, "gx-core::control::activate::costs::reduce"),
    (M::PlotCostLessFromALibrary, "gx-core::control::special::plot"),
    (M::PlottingCostsAsAnAbility, "gx-core::control::cast::costmods::abilities"),
    (M::UnlockingCostsAsAnAbility, "gx-core::control::activate::costs::reduce"),
    (M::GivenAbilityCostChangeUnread, "gx-core::control::cast::costmods::abilities"),
];
