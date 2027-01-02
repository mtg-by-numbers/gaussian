//! Undo, fork, save, load and each seat's view of a choice that leaves out what can't be done (CR
//! 608.2d). The games are the scenario files'.

use super::*;

const TAP: &str = "701/a-real-tap-or-untap-offers-only-what-can-be-done";
const REMOVE: &str = "101/a-real-choice-to-remove-a-counter-is-not-offered-where-there-is-none";

#[test]
fn a_choice_without_its_impossible_option_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(TAP);
    each_action_undone_and_forked(REMOVE);
}

/// What is left out comes from what every player can see, so the open question reads the same in
/// each seat's view of the game.
#[test]
fn each_seat_sees_the_same_options_of_an_open_choice() {
    let root = crate::ledger::root().expect("the repository's files");
    let text = std::fs::read_to_string(root.join(format!("scenarios/{TAP}.scn")));
    let sc = dsl::parse(&text.expect("the scenario file")).expect("the scenario parses");
    let Some((mut e, ..)) = game(&sc) else {
        return;
    };
    let mut seen = 0;
    for s in &sc.steps {
        let x = match &s.item {
            dsl::Step::Act(a) => {
                e.apply(a).expect("the action");
                continue;
            }
            dsl::Step::Expect(x) => x,
            _ => continue,
        };
        let whole = save(&mut e);
        let count = four(&mut e).g.regions().control.count;
        for seat in 0..4 {
            let view = seat_copy::copy_of(&whole, seat);
            load_view(&mut e, &view);
            // How many answers there are is told only to who answers (CR 402.3); the answers
            // themselves are read off the frame.
            four(&mut e).g.regions().control.count = count;
            let o = e.observe(x);
            assert!(matches!(o, Observed::Holds), "seat {seat}: {x:?} {o:?}");
            seen += 1;
        }
        load(&mut e, &whole);
    }
    assert!(
        seen >= 32,
        "the options were read in the four views: {seen}"
    );
}

/// Nobody is asked who gains control of what has gone (CR 608.2d, 400.7).
#[test]
fn a_new_controller_of_nothing_is_not_asked_for_after_an_undo_or_a_load() {
    for name in [
        "603/a-real-land-replayed-before-the-end-step-asks-for-no-new-controller",
        "400/a-real-creature-back-in-hand-asks-for-no-new-controller",
        "400/a-real-source-that-left-returns-under-nobody-and-asks-for-no-opponent",
        "608/a-real-token-that-exiles-itself-cannot-return-and-asks-for-no-opponent",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A step that can't be done is not asked about, and one that still can is (CR 608.2d).
#[test]
fn an_optional_step_that_cannot_be_done_is_undone_saved_and_loaded() {
    for name in [
        "608/a-real-equipment-that-has-left-gives-the-creature-nothing",
        "303/a-real-aura-is-not-asked-to-return-when-its-creature-has-left",
        "608/a-real-counter-for-a-creature-that-entered-is-not-asked-when-it-has-left",
        "608/a-real-copy-of-a-creature-that-has-left-is-still-asked-for",
        "608/a-real-division-of-counters-is-asked-for-while-one-target-is-left",
        "608/a-real-untapped-blocked-attacker-may-still-be-removed-from-combat",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// An Aura whose card is gone or finds nothing to enchant as its trigger resolves.
#[test]
fn an_aura_that_cannot_return_is_undone_forked_and_saved() {
    for board in [
        "608/a-real-aura-is-not-returned-with-no-creature-of-the-type-that-died",
        "608/a-real-aura-is-not-returned-to-a-creature-it-cannot-enchant",
        "303/a-real-aura-in-a-graveyard-is-not-returned-to-a-guarded-creature-3535",
    ] {
        each_action_undone_and_forked(board);
    }
}

/// A card that can't be manifested goes from the library to the graveyard (CR 701.40f, 701.62a).
#[test]
fn a_card_that_cannot_be_manifested_is_undone_forked_and_saved() {
    each_action_undone_and_forked(
        "701/a-real-card-that-cannot-be-manifested-goes-to-the-graveyard-with-the-other",
    );
}
