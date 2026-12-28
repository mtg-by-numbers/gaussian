//! Undo, fork, save and load at the price a token asks as it enters, when a token before it was not made
//! (CR 118.12, 614.12a): the frame's place stands behind the marks that are still asked, and behind the last
//! row when none is left. The games are the scenario files'.

use super::each_action_undone_and_forked;

/// The second token's price is open and the first token is gone.
#[test]
fn a_second_tokens_price_after_an_unmade_first_is_undone_saved_and_loaded() {
    for name in [
        "118/a-real-second-token-still-asks-its-price-when-the-first-is-not-made",
        "118/a-real-last-token-is-not-made-when-the-first-took-what-it-asks",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// No token of the instruction is left.
#[test]
fn an_instruction_with_no_token_left_is_undone_saved_and_loaded() {
    for name in [
        "118/two-real-tokens-are-not-made-when-both-prices-are-declined",
        "118/a-real-artifacts-token-copy-is-never-made-when-its-price-is-declined",
        "118/a-real-lands-token-copy-is-never-made-when-its-price-cannot-be-paid",
    ] {
        each_action_undone_and_forked(name);
    }
}
