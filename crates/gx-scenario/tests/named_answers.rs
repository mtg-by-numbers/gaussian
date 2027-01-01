//! A question for a player, an object or a target is answered by a name (16 "choose"): `yes`, `no` and a bare
//! number are refused, and the refusal says whom the number stood for.

gx_alloc::install!();

use gx_scenario::{dsl, ledger, run};

/// What the scenario `file` comes to with `to` in place of `from`.
fn with(file: &str, from: &str, to: &str) -> run::Outcome {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let text = std::fs::read_to_string(root.join("scenarios").join(file)).expect("readable");
    assert!(text.contains(from), "{from:?} in {file}");
    let sc = dsl::parse(&text.replacen(from, to, 1)).expect("scenario parses");
    run::run(&sc, &inputs.pin, &mut run::CoreEngine::new())
}

#[test]
fn a_question_for_a_player_refuses_yes_no_and_a_number() {
    let new_target = "603/a-copy-aimed-anew-at-the-second-player-is-heard-by-that-player-alone.scn";
    let search = "701/a-real-split-of-found-lands-works-in-the-arm-of-a-test.scn";
    let defender = "508/an-attack-moved-back-onto-a-planeswalker-that-changed-hands-names-its-new-controller.scn";
    for (file, from, to, name) in [
        (new_target, "p2 choose p2", "p2 choose no", "p1"),
        (new_target, "p2 choose p2", "p2 choose yes", "p2"),
        (new_target, "p2 choose p2", "p2 choose 3", "p4"),
        (defender, "p2 choose @walker", "p2 choose 0", "p2"),
        // A library search lists its cards by their slots (CR 701.23a).
        (search, "p1 choose @a", "p1 choose yes", ""),
        (search, "p1 choose @a", "p1 choose 0", ""),
    ] {
        let run::Outcome::Fail(ps) = with(file, from, to) else {
            panic!("{to:?} must be refused in {file}");
        };
        let said = ps.first().map_or(String::new(), ToString::to_string);
        assert!(
            said.contains(&format!("name it, here {name}")),
            "{to:?}: {said}"
        );
    }
}

/// The same in an expectation: `offered choose no` would be "the first player is listed".
#[test]
fn an_expectation_at_a_question_for_a_player_refuses_yes_no_and_a_number() {
    let file = "603/a-copy-aimed-anew-at-the-second-player-is-heard-by-that-player-alone.scn";
    for word in ["offered", "not-offered"] {
        for (said, name) in [("no", "p1"), ("yes", "p2"), ("2", "p3")] {
            let to = format!("[expect]\n{word} choose {said}\n\n[actions]\np2 choose p2");
            let run::Outcome::Fail(ps) = with(file, "p2 choose p2", &to) else {
                panic!("{to:?} must be refused");
            };
            let why = ps.first().map_or(String::new(), ToString::to_string);
            assert!(
                why.contains(&format!("name it, here {name}")),
                "{to:?}: {why}"
            );
        }
    }
    let named = "[expect]\noffered choose p1\n\n[actions]\np2 choose p2";
    let played = with(file, "p2 choose p2", named);
    assert!(matches!(played, run::Outcome::Pass), "a name is taken");
}

/// An action that needs a random result the board does not give is refused for that, at its line: not by a
/// number of the engine's that reads as if the engine had stopped.
#[test]
fn a_missing_random_result_is_named_with_the_number_of_choices() {
    let pick = "113/a-real-artifact-discards-at-random-then-draws.scn";
    let die = "706/a-die-roll-is-read-ec8c2927.scn";
    for (file, from, to, want) in [
        (
            pick,
            "tape pick 2 0",
            "",
            "no `tape pick` is left: the action picks 1 of 2 at random",
        ),
        (pick, "tape pick 2 0", "tape pick 3 0", "a `tape pick` of 3"),
        (
            die,
            "tape die 20 5",
            "",
            "no `tape die` is left: the action rolls a die with 20 sides",
        ),
    ] {
        let run::Outcome::Fail(ps) = with(file, from, to) else {
            panic!("{to:?} must be refused in {file}");
        };
        let Some(p) = ps.first() else {
            panic!("{file} fails without a reason");
        };
        let said = p.to_string();
        assert!(p.line > 0 && said.contains(want), "{said}");
        assert!(!said.contains("Exec("), "{said}");
    }
}
