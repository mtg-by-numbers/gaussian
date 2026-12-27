//! Undo, fork, save and load with a player's emblem (CR 114.4): the creature type chosen as it was
//! made (CR 607.2d) and its activated ability (CR 602.2). The games are the scenario files'.

use super::*;

/// Plays the scenario file; each action is taken back, forked, saved, loaded and given again, and
/// each fact stands in the game that was loaded.
fn each_action_undone_and_forked(name: &str) {
    let root = crate::ledger::root().expect("the repository's files");
    let text = std::fs::read_to_string(root.join(format!("scenarios/{name}.scn")));
    let sc = dsl::parse(&text.expect("the scenario file")).expect("the scenario parses");
    let Some((mut e, ..)) = game(&sc) else {
        return;
    };
    for s in &sc.steps {
        let a = match &s.item {
            dsl::Step::Act(a) => a,
            dsl::Step::Expect(x) => {
                let seen = e.observe(x);
                assert!(matches!(seen, Observed::Holds), "{x:?} {seen:?}");
                continue;
            }
            _ => continue,
        };
        let g = four(&mut e);
        if g.g.regions().mb.is_open() {
            // An answer inside an activation: the engine's own mark, open until the costs are paid
            // (CR 602.2b), is the newest. The activation is taken back as a whole at its start.
            e.apply(a).expect("the answer");
            continue;
        }
        let before = held(&mut g.g);
        let h = open_mark::<Full, Counts, _>(&mut *g.g, &g.log).expect("mark");
        e.apply(a).expect("the action to take back");
        let g = four(&mut e);
        rollback::<Full, Counts, _>(&mut *g.g, &mut *g.d, &mut g.log, h, &mut [], &[])
            .expect("rollback");
        assert!(
            held(&mut g.g) == before,
            "the store after the undo of {a:?}"
        );
        let saved = save(&mut e);
        e.apply(a).expect("the fork's action");
        let fork = save(&mut e);
        load(&mut e, &saved);
        e.apply(a).expect("the action");
        let after = save(&mut e);
        let d = differences(&fork, &after);
        assert!(d.is_empty(), "{a:?} played on and loaded differ: {d}");
        load(&mut e, &after);
    }
}

#[test]
fn an_emblem_with_a_chosen_type_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "607/a-real-emblem-keeps-the-creature-type-chosen-as-it-was-made",
    );
}

#[test]
fn an_emblem_s_activated_ability_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "109/a-real-emblem-s-activated-ability-is-its-owner-s-from-the-command-zone",
    );
}
