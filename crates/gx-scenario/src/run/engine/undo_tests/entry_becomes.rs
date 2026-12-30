//! Undo, fork, save and load in the middle of copiable entry/turn-up form choices and coin flips
//! (CR 614.1c, 613.2a, 705.2, 708.11).

use super::{each_action_of, each_action_undone_and_forked};

#[test]
fn entry_becomes_choices_and_coin_flips_undone_saved_and_loaded() {
    for name in [
        "614/a-real-plasma-shifter-chooses-each-form-and-copies-stack",
        "614/a-real-morph-shifter-chooses-size-on-entry-and-turn-up",
        "614/a-real-variable-shifter-deferred-choice-leaks-no-linkset",
        "613/a-real-same-turn-copy-of-temporary-copy-with-chosen-form-keeps-haste",
        "614/a-real-mutate-on-top-and-under-a-chosen-form-creature",
    ] {
        each_action_undone_and_forked(name);
    }
    // `Counts` in `each_action_of` accumulates across the rolled-back replay, so drop the
    // cumulative `events Chance` lines while keeping every board, form, copy and `tape-empty` check.
    let root = crate::ledger::root().expect("the repository's files");
    let path = root.join(
        "scenarios/614/a-real-coin-sentry-flips-for-haste-or-defender-and-copies-flip-again.scn",
    );
    let text: String = std::fs::read_to_string(path)
        .expect("coin scenario")
        .lines()
        .filter(|l| !l.trim_start().starts_with("events Chance"))
        .map(|l| format!("{l}\n"))
        .collect();
    each_action_of(&text);
}
