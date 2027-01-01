//! `gx-scenario::run::engine::mutant::m1_t2`: the wrong engines of "this ability costs {n} less, or more,
//! to activate ..." (CR 601.2f, 118.7), points of `gx-core::control::activate::costs::reduce`.

use super::hooks::Hooks;

group! {
    M1T2;
    /// The number is never read, so the ability costs what it says (CR 601.2f).
    ActivationCostNumberIgnored,
    /// "You" is the next player in turn order as the number is counted (CR 109.5).
    ActivationCostNumberOfTheNextSeat,
    /// What costs more costs less (CR 601.2f).
    ActivationCostMoreIsLess,
    /// Less than no generic mana takes coloured symbols away too (CR 118.7a).
    ActivationCostLessTakesColours,
    /// The total is counted again as it is paid, after the mana for it was made (CR 601.2f).
    TotalCountedAgainAsItIsPaid,
    /// Coloured mana that comes off is taken off the generic part (CR 118.7).
    ActivationCostColourKept,
    /// An ability that costs less for its target is listed at its printed cost (CR 601.2c, 601.2f).
    ActivationTargetCostListedInFull,
    /// The total that is locked asks nothing about the target chosen (CR 601.2f).
    ActivationTargetCostNotLocked,
    /// A target is offered whatever the ability then costs (CR 601.2c, 601.2h).
    ActivationTargetOfferedUnpayable,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::ActivationCostNumberIgnored,
        "activation-cost-number-ignored",
    ),
    (
        M::ActivationCostNumberOfTheNextSeat,
        "activation-cost-number-of-the-next-seat",
    ),
    (M::ActivationCostMoreIsLess, "activation-cost-more-is-less"),
    (
        M::ActivationCostLessTakesColours,
        "activation-cost-less-takes-colours",
    ),
    (
        M::TotalCountedAgainAsItIsPaid,
        "activation-total-counted-again",
    ),
    (M::ActivationCostColourKept, "activation-cost-colour-kept"),
    (
        M::ActivationTargetCostListedInFull,
        "activation-target-cost-listed-in-full",
    ),
    (
        M::ActivationTargetCostNotLocked,
        "activation-target-cost-not-locked",
    ),
    (
        M::ActivationTargetOfferedUnpayable,
        "activation-target-offered-unpayable",
    ),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ActivationCostNumberIgnored,
        &["601.2f"],
        &[
            "an-activation-costs-one-less-for-each-artifact",
            "a-real-land-activation-costs-one-less-for-each-vampire",
            "act-cost-28a21e56-increase-adds-generic",
        ],
    ),
    (
        M::ActivationCostNumberOfTheNextSeat,
        &["601.2f"],
        &[
            "act-cost-00187de2-zero-and-opponent-graveyard",
            "act-cost-53745903-new-controller",
        ],
    ),
    (
        M::ActivationCostMoreIsLess,
        &["601.2f"],
        &["act-cost-28a21e56-increase-adds-generic"],
    ),
    (
        M::ActivationCostLessTakesColours,
        &["118.7a"],
        &[
            "act-cost-00187de2-coloured-floor",
            "act-cost-1c197b3c-coloured-floor",
        ],
    ),
    (
        M::TotalCountedAgainAsItIsPaid,
        &["601.2f"],
        &[
            "act-cost-00187de2-locked-before-exile-mana",
            "act-cost-28a21e56-locked-before-discard-mana",
            "act-cost-5454dddf-locked-before-remove-counter",
        ],
    ),
    (
        M::ActivationCostColourKept,
        &["601.2f"],
        &["a-real-spirit-drains-for-free-after-three-cards-drawn"],
    ),
    (
        M::ActivationTargetCostListedInFull,
        &["601.2f"],
        &[
            "a-real-guard-pays-less-to-tap-a-small-creature",
            "a-real-belt-costs-less-for-a-strong-creature",
            "a-real-blade-costs-less-for-each-counter-on-its-target",
            "a-real-blade-costs-less-for-each-colour-of-its-target",
        ],
    ),
    (
        M::ActivationTargetCostNotLocked,
        &["601.2f"],
        &[
            "a-real-guard-pays-less-to-tap-a-small-creature",
            "a-real-belt-costs-less-for-a-strong-creature",
            "a-real-blade-costs-less-for-each-counter-on-its-target",
            "a-real-blade-costs-less-for-each-colour-of-its-target",
        ],
    ),
    (
        M::ActivationTargetOfferedUnpayable,
        &["601.2f"],
        &[
            "a-real-guard-pays-less-to-tap-a-small-creature",
            "a-real-belt-costs-less-for-a-strong-creature",
            "a-real-blade-costs-less-for-each-counter-on-its-target",
            "a-real-blade-costs-less-for-each-colour-of-its-target",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ActivationCostNumberIgnored,
        "gx-core::control::activate::costs::reduce",
    ),
    (
        M::ActivationCostNumberOfTheNextSeat,
        "gx-core::control::activate::costs::reduce",
    ),
    (
        M::ActivationCostMoreIsLess,
        "gx-core::control::activate::costs::reduce",
    ),
    (
        M::ActivationCostLessTakesColours,
        "gx-core::control::activate::costs::reduce",
    ),
    (M::TotalCountedAgainAsItIsPaid, "gx-core::control::activate"),
    (
        M::ActivationCostColourKept,
        "gx-core::control::activate::costs::reduce",
    ),
    (
        M::ActivationTargetCostListedInFull,
        "gx-core::control::activate::targets::priced",
    ),
    (
        M::ActivationTargetCostNotLocked,
        "gx-core::control::activate::targets::priced",
    ),
    (
        M::ActivationTargetOfferedUnpayable,
        "gx-core::control::activate::targets::priced",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): neither a snapshot nor an `ext` hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// The scenario a wrong engine of this group must kill, and the `[expect]`
    /// line it dies on.
    fn killed(name: &str, file: &str) -> (String, u32) {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("{name} not registered"));
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{name}: {bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("{name}: expected Fail, got {:?}", bad.outcome);
        };
        (ps[0].msg.clone(), ps[0].line)
    }

    /// CR 601.2f: with the reduction counting nothing the whole `{5}{U}` is
    /// charged, which three generic and a blue do not pay, so the ability is
    /// not offered.
    #[test]
    fn an_activation_reduction_that_counts_nothing_charges_the_whole_cost() {
        let (msg, line) = killed(
            "ActivationCostNumberIgnored",
            "602/an-activation-costs-one-less-for-each-artifact.scn",
        );
        assert_eq!(line, 55, "{msg}");
        assert_eq!(
            msg,
            "expected Offered(true, Activate, [Handle(\"engine\"), Int(0)]), engine has offered false"
        );
    }

    /// CR 601.2f, 118.7, 207.2c: dropping the real land's per-Vampire reduction
    /// charges the full `{5}`, so `{4}` with one Vampire does not offer the ability.
    #[test]
    fn a_real_lands_vampire_reduction_kills_a_number_ignored() {
        let (msg, line) = killed(
            "ActivationCostNumberIgnored",
            "602/a-real-land-activation-costs-one-less-for-each-vampire.scn",
        );
        assert_eq!(line, 40, "{msg}");
        assert_eq!(
            msg,
            "expected Offered(true, Activate, [Handle(\"manor\"), Int(6)]), engine has offered false"
        );
    }
}
