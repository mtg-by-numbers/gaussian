//! Undo, save and load between the questions about numbers of counters for several objects, which wait in set
//! registers for the one event (CR 608.2d, 608.2f), and while a player leaves among them (CR 800.4a).

use super::{each_action_undone_and_forked, four, game};
use crate::dsl;
use crate::run::Engine as _;
use gx_core::control::choose;
use gx_state::event::EmitStore;

#[test]
fn numbers_chosen_for_several_are_undone_and_forked() {
    for name in [
        "122/a-real-entry-takes-counters-off-each-permanent-as-chosen",
        "107/a-real-spell-shares-four-counters-among-what-a-player-controls",
        "107/a-real-entry-shares-x-among-itself-and-the-commanders",
        "800/a-real-player-who-leaves-among-the-questions-takes-no-counter",
        "800/a-real-share-goes-to-the-last-who-is-left",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 608.2d: each question of a move onto three creatures is about the one it is asked for, and says how many come
/// after it. Once the owner of the second has left, the question that is open is about nothing.
#[test]
fn each_question_names_the_object_it_is_about() {
    let root = crate::ledger::root().expect("the repository's files");
    let file = "scenarios/800/a-real-player-who-leaves-among-the-questions-takes-no-counter.scn";
    let text = std::fs::read_to_string(root.join(file)).expect("the scenario file");
    let sc = dsl::parse(&text).expect("the scenario parses");
    let Some((mut e, acts, _)) = game(&sc) else {
        return;
    };
    let mut asked = Vec::new();
    for a in acts {
        e.apply(a).expect("the action");
        let g = four(&mut e);
        let prog = &g.prog;
        let slots = ["a", "c", "d"].map(|h| g.handles[h].obj.slot);
        let r = g.g.regions();
        if let Some(n) = choose::number_for(prog, r.frames, r.control.used, r.slots, r.control.top)
        {
            asked.push((slots.iter().position(|&s| s == n.object.slot), n.later));
        }
    }
    assert_eq!(
        asked,
        [(Some(0), Some(2)), (Some(1), Some(1)), (Some(2), Some(0))]
    );
}
