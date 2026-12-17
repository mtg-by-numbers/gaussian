//! `gx-scenario::run::engine::mutant::m1_t2`: the wrong engines of the
//! M1T-2 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1T2;
    /// "This ability costs {n} less for each ..." is never applied: the
    /// reduction leg's per-object amount counts nothing, so the whole mana
    /// cost is charged (CR 601.2f, 118.7).
    ActivationReductionDropped,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ActivationReductionDropped,
    &["601.2f"],
    &[
        "an-activation-costs-one-less-for-each-artifact",
        "a-real-land-activation-costs-one-less-for-each-vampire",
    ],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the leg is compiled wrong (`program::words::legs`), so
/// the engine needs no snapshot and neither `ext` hook.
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
            "ActivationReductionDropped",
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
    fn a_real_lands_vampire_reduction_kills_activation_reduction_dropped() {
        let (msg, line) = killed(
            "ActivationReductionDropped",
            "602/a-real-land-activation-costs-one-less-for-each-vampire.scn",
        );
        assert_eq!(line, 40, "{msg}");
        assert_eq!(
            msg,
            "expected Offered(true, Activate, [Handle(\"manor\"), Int(6)]), engine has offered false"
        );
    }
}
