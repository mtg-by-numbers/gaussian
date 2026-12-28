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
            let mut view = vec![0; <n4::Store as gx_blob::StoreCodec>::MAX_BYTES];
            let n = gx_blob::redact::redact(&gx_blob::redact::N4, &whole, seat, &mut view);
            view.truncate(n.expect("a view"));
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
