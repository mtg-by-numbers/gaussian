// group: AnyNumberRun + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::any_number_run`: the wrong engines of an "any
//! number of target" or "up to X target" word held as a run word past the eight places
//! (CR 601.2c, 115.1d; `gx_core::control::cast::run`, Part of #4344).

group! {
    AnyNumberRun;
    /// An "any number of target" run word stops at the eight places the spread had:
    /// a ninth target is never offered (CR 601.2c, 115.1d).
    AnyNumberRunHeldToEight,
    /// An "any number of target" run word offers no `DONE`: the caster must take every
    /// candidate (CR 601.2c, 115.1d).
    OpenRunOffersNoDone,
    /// An "up to X target" run word's X is offered only as far as the run holds, though
    /// the caster may announce more and choose fewer targets (CR 601.2c).
    OpenXHeldToRunRoom,
    /// An "any number of target" or "up to X target" run word ends when its first 32
    /// entries are full, though a legal target is left (CR 601.2c, 115.1d).
    OpenRunNeverGrows,
    /// A run word that grows past 32 entries loses the targets chosen before (CR 601.2c).
    GrownRunForgetsItsTargets,
    /// Of the targets an amount is divided over, those past the first 32 entries of the run
    /// take no share (CR 601.2d).
    SharesEndAtThirtyTwo,
    /// The picks of an "any number of target" run word are never summed or compared, so any candidate may stand
    /// beside those chosen (CR 601.2c).
    RunTotalNotAsked,
    /// The total or the comparison of a run word's picks is not asked again as the spell or ability resolves (CR 608.2b).
    RunTotalNotRechecked,
    /// A new target for a copy is offered beside the earlier picks alone, though it leaves the later ones no answer
    /// that keeps to the total or the comparison (CR 115.7e, 707.10c).
    NewTargetBreaksTheRest,
    /// Of a copy a kept target that is no legal target counts in the total or the comparison (CR 115.7d, 608.2b).
    IllegalKeptTargetCounts,
    /// Of a copy a target may be kept though another one changed and the final set then breaks the total (CR 115.7d).
    DoneBreaksTheNewTotal,
    /// The total or the comparison of a run word reads the first 32 of the targets chosen before (CR 601.2c).
    RunTotalReadsThirtyTwo,
    /// A later pick of a copy whose target is no longer legal is never changed to bring the total down (CR 115.7d, 115.7e).
    FreedPickLowersNoTotal,
    /// A change of the one target of a spell does nothing when it is a pick of a run word (CR 115.7a).
    RunPickNeverChanged,
    /// A change of a target takes what came back for the target that left (CR 115.7a, 400.7).
    ChangeReadsTheSlot,
    /// Among the targets of a run word a player is read as the object in the slot of their number (CR 115.4).
    RunReadsAPlayerAsASlot,
    /// The players among the targets of a run word are left out as it resolves (CR 115.4, 120.3a).
    RunWordDropsPlayers,
    /// An exact-X word with a comparison total does not bound X by the largest compatible group (CR 601.2c, 107.3a).
    XCountIgnoresTotal,
    /// An exact-X run word with a comparison total offers picks that leave too few compatible targets (CR 601.2c).
    RunExactBarsIgnoreNeed,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AnyNumberRunHeldToEight, "any-number-run-held-to-eight"),
    (M::OpenRunOffersNoDone, "open-run-offers-no-done"),
    (M::OpenXHeldToRunRoom, "open-x-held-to-run-room"),
    (M::OpenRunNeverGrows, "open-run-never-grows"),
    (
        M::GrownRunForgetsItsTargets,
        "grown-run-forgets-its-targets",
    ),
    (M::SharesEndAtThirtyTwo, "shares-end-at-thirty-two"),
    (M::RunTotalNotAsked, "run-total-not-asked"),
    (M::RunTotalNotRechecked, "run-total-not-rechecked"),
    (M::NewTargetBreaksTheRest, "new-target-breaks-the-rest"),
    (M::IllegalKeptTargetCounts, "illegal-kept-target-counts"),
    (M::DoneBreaksTheNewTotal, "done-breaks-the-new-total"),
    (M::RunTotalReadsThirtyTwo, "run-total-reads-thirty-two"),
    (M::FreedPickLowersNoTotal, "freed-pick-lowers-no-total"),
    (M::RunPickNeverChanged, "run-pick-never-changed"),
    (M::ChangeReadsTheSlot, "change-reads-the-slot"),
    (M::RunReadsAPlayerAsASlot, "run-reads-a-player-as-a-slot"),
    (M::RunWordDropsPlayers, "run-word-drops-players"),
    (M::XCountIgnoresTotal, "x-count-ignores-total"),
    (M::RunExactBarsIgnoreNeed, "run-exact-bars-ignore-need"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AnyNumberRunHeldToEight,
        &["601.2c"],
        &[
            "a-real-any-number-spell-destroys-nine-chosen-creatures",
            "a-real-read-count-ability-destroys-nine-chosen-creatures",
            "a-real-trigger-puts-counters-on-nine-chosen-creatures",
            "a-real-per-target-spell-doubles-counters-on-nine-creatures-and-pays-for-eight",
        ],
    ),
    (
        M::OpenRunOffersNoDone,
        &["601.2c"],
        &[
            "a-real-any-number-run-word-ends-with-done",
            "a-real-any-number-spell-destroys-nine-chosen-creatures",
            "a-real-read-count-ability-word-ends-with-done",
            "a-real-trigger-puts-counters-on-nine-chosen-creatures",
        ],
    ),
    (
        M::OpenXHeldToRunRoom,
        &["601.2c"],
        &["a-real-up-to-x-target-word-takes-an-x-past-the-runs-room"],
    ),
    (
        M::OpenRunNeverGrows,
        &["601.2c"],
        &[
            "a-real-up-to-x-target-word-destroys-thirty-three-chosen-artifacts",
            "a-watcher-triggers-for-each-of-thirty-four-creatures-that-become-targets-of-one-spell",
            "a-real-read-count-ability-destroys-thirty-three-chosen-creatures",
        ],
    ),
    (
        M::GrownRunForgetsItsTargets,
        &["601.2c"],
        &[
            "a-real-up-to-x-target-word-destroys-thirty-three-chosen-artifacts",
            "a-real-read-count-ability-destroys-thirty-three-chosen-creatures",
        ],
    ),
    (
        M::SharesEndAtThirtyTwo,
        &["601.2d"],
        &["a-real-divided-damage-gives-each-of-forty-targets-its-share"],
    ),
    (
        M::RunTotalNotAsked,
        &["601.2c"],
        &[
            "a-real-copy-of-a-nine-target-total-takes-new-targets-that-keep-to-it",
            "a-real-graveyard-ability-returns-nine-artifacts-of-total-mana-value-ten",
            "a-real-sorcery-targets-nine-creature-cards-of-which-four-have-no-power",
            "a-real-spell-destroys-forty-chosen-creatures-with-equal-toughness",
            "a-real-trigger-destroys-nine-artifacts-of-total-mana-value-two",
        ],
    ),
    (
        M::NewTargetBreaksTheRest,
        &["601.2c", "707.10c"],
        &[
            "a-real-copy-moves-to-nine-creatures-of-another-toughness",
            "a-real-copy-of-a-nine-target-total-takes-new-targets-that-keep-to-it",
        ],
    ),
    (
        M::IllegalKeptTargetCounts,
        &["601.2c", "707.10c"],
        &[
            "a-real-copy-ignores-the-toughness-of-a-kept-target-that-left",
            "a-real-copy-of-another-player-ignores-the-power-of-the-targets-it-keeps",
        ],
    ),
    (
        M::DoneBreaksTheNewTotal,
        &["601.2c", "707.10c"],
        &["a-real-copy-cannot-keep-a-target-that-breaks-the-total-once-one-changed"],
    ),
    (
        M::RunTotalReadsThirtyTwo,
        &["601.2c"],
        &[
            "a-real-copy-counts-a-new-target-chosen-after-thirty-three-others",
            "a-real-total-counts-a-target-chosen-after-thirty-three-others",
        ],
    ),
    (
        M::FreedPickLowersNoTotal,
        &["707.10c"],
        &["a-real-copy-goes-over-its-total-until-a-target-of-negative-power-brings-it-back"],
    ),
    (
        M::RunPickNeverChanged,
        &["115.7a"],
        &["a-real-change-of-the-one-target-of-an-x-word-has-to-name-another"],
    ),
    (
        M::ChangeReadsTheSlot,
        &["115.7a"],
        &["a-real-damaged-creature-that-left-and-came-back-is-another-target-to-change-to"],
    ),
    (
        M::RunReadsAPlayerAsASlot,
        &["601.2c"],
        &["a-real-word-of-any-targets-names-three-players-after-nine-creatures"],
    ),
    (
        M::RunWordDropsPlayers,
        &["601.2c", "601.2d", "603.3d"],
        &[
            "a-real-divided-amount-among-ten-targets-gives-each-player-their-share",
            "a-real-trigger-hits-players-and-creatures-up-to-the-number-of-kicks",
            "a-real-word-of-any-targets-names-sixty-six-creatures-and-two-players",
            "a-real-word-of-any-targets-names-three-players-after-nine-creatures",
        ],
    ),
    (
        M::RunTotalNotRechecked,
        &["601.2c"],
        &[
            "a-real-sorcery-returns-none-of-eight-cards-whose-total-power-grew-too-great",
            "a-real-spell-destroys-none-of-forty-creatures-once-one-has-another-toughness",
            "a-real-spell-destroys-none-of-nine-creatures-once-one-has-another-toughness",
        ],
    ),
    (
        M::XCountIgnoresTotal,
        &["601.2c"],
        &[
            "a-real-x-exile-from-one-graveyard-bounds-x-and-bars-small-yards",
            "a-real-x-return-of-different-mana-values-caps-x-by-distinct-values",
        ],
    ),
    (
        M::RunExactBarsIgnoreNeed,
        &["601.2c"],
        &["a-real-x-exile-from-one-graveyard-bounds-x-and-bars-small-yards"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AnyNumberRunHeldToEight, "gx-core::control::cast::run"),
    (M::OpenRunOffersNoDone, "gx-core::control::cast::run"),
    (M::OpenXHeldToRunRoom, "gx-core::control::cast::count"),
    (M::OpenRunNeverGrows, "gx-core::control::cast::run"),
    (
        M::GrownRunForgetsItsTargets,
        "gx-state::event::emit::cast",
    ),
    (M::SharesEndAtThirtyTwo, "gx-core::control::cast::divide"),
    (M::RunTotalNotAsked, "gx-core::control::cast::candidates::total"),
    (M::RunTotalNotRechecked, "gx-core::control::cast::candidates::total"),
    (M::NewTargetBreaksTheRest, "gx-core::control::cast::candidates::total"),
    (M::IllegalKeptTargetCounts, "gx-core::control::cast::candidates::total"),
    (M::DoneBreaksTheNewTotal, "gx-core::control::cast::run"),
    (M::RunTotalReadsThirtyTwo, "gx-core::control::cast::candidates::total"),
    (M::FreedPickLowersNoTotal, "gx-core::control::cast::candidates::total"),
    (M::RunPickNeverChanged, "gx-core::control::cast::run"),
    (M::ChangeReadsTheSlot, "gx-core::control::cast::must"),
    (M::RunReadsAPlayerAsASlot, "gx-core::control::cast::targets"),
    (M::RunWordDropsPlayers, "gx-core::exec::route"),
    (M::XCountIgnoresTotal, "gx-core::control::cast::candidates::total"),
    (M::RunExactBarsIgnoreNeed, "gx-core::control::cast::candidates::total"),
];
