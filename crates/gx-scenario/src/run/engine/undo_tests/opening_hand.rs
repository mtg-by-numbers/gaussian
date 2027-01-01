//! Undo, fork, save and load while the players act with their opening hands (CR 103.6): between two
//! picks of one player and while a revealed card's ability waits for the first upkeep; and what the
//! stage leaves in the frame. The games are the scenario files'.

use core::mem::offset_of;

use super::{each_action_undone_and_forked, four, game};
use crate::dsl;
use crate::run::Engine as _;
use gx_core::control::choose::{self, PickRole};
use gx_state::event::EmitStore;
use gx_state::store::d04_control_stack::FrameGame;

#[test]
fn two_cards_a_player_begins_with_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "103/a-real-permanent-sees-the-creature-its-player-begins-with-after-it",
    );
}

#[test]
fn a_card_revealed_from_an_opening_hand_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "103/a-real-card-revealed-from-an-opening-hand-acts-at-its-player-s-first-upkeep",
    );
}

#[test]
fn a_card_that_left_after_it_was_revealed_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "103/a-real-card-revealed-from-an-opening-hand-acts-though-it-has-left-the-hand",
    );
}

/// CR 103.6: a question of the stage takes a card for its player and finds the pick before it carried
/// out and gone from the `Game` frame. The count of the seats done is gone as the first turn begins:
/// the same byte then holds only the mark that a turn was pushed (04-frame-game.toml).
#[test]
fn the_first_turn_finds_the_frame_as_after_the_mulligans() {
    let root = crate::ledger::root().expect("the repository's files");
    let name = "real-opening-hands-are-acted-with-in-turn-order-from-the-starting-player";
    let text = std::fs::read_to_string(root.join(format!("scenarios/103/{name}.scn")));
    let sc = dsl::parse(&text.expect("the scenario file")).expect("the scenario parses");
    let Some((mut e, ..)) = game(&sc) else {
        return;
    };
    let mut questions = Vec::new();
    let mut last = Vec::new();
    for s in &sc.steps {
        if let dsl::Step::Act(a) = &s.item {
            e.apply(a).expect("the action");
            let r = four(&mut e).g.regions();
            let bytes = |at: usize, n: usize| r.frames[at..at + n].to_vec();
            last = bytes(offset_of!(FrameGame, reserve), 2);
            if choose::role(None, r.frames, r.control.used, r.slots, r.control.top)
                == PickRole::Take
            {
                assert_eq!(bytes(offset_of!(FrameGame, ring), 8), [0; 8], "{a:?}");
                questions.push(last[0]);
            }
        }
    }
    assert_eq!(questions, [0, 0, 1, 2], "p3 twice, p4 and p1 are asked");
    assert_eq!(last, [1, 0]);
}
