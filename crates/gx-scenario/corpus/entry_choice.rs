//! The entry-choice mutation (`mutant::cr2_status::M::EntryChoiceSkipped`),
//! kept beside the corpus's other claim-scoped checks.

use gx_scenario::{ledger, run};

/// The entry-choice mutation (`mutant::cr2_status::M::EntryChoiceSkipped`)
/// drops "as this enters, choose a creature type or a colour" (CR 614.1c,
/// 614.12): no choice is posed, so each scenario fails at the
/// `decision p1 choose` fact that the choice is owed before the permanent is
/// on the battlefield, not by a refusal.
#[test]
fn the_entry_choice_mutation_poses_no_choice() {
    use run::engine::Mutation as M;
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases: [&str; 2] = [
        "614/as-it-enters-choose-a-creature-type.scn",
        "614/as-it-enters-choose-a-colour.scn",
    ];
    for file in cases {
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}");
        let r = run::run_file(
            &root,
            &path,
            &inputs.pin,
            &mut run::CoreEngine::mutant(M::EntryChoiceSkipped),
        );
        let msg = format!("{:?}", r.outcome);
        assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
        assert!(msg.contains("Decision"), "{file}: {msg}");
    }
}
