//! Undo and fork where tokens enter with counters: as many tokens as an effect on the creation says, each
//! with the counters of its own (CR 122.6, 614.1a, 616.1g).

use super::each_action_undone_and_forked;

#[test]
fn tokens_that_enter_with_counters_are_undone_and_forked() {
    each_action_undone_and_forked("614/a-real-token-that-enters-with-a-counter-is-doubled-with-it");
    each_action_undone_and_forked(
        "616/each-of-four-real-doubled-tokens-asks-in-which-order-its-counters-change",
    );
    each_action_undone_and_forked(
        "603/a-real-delayed-copy-enters-with-half-the-counters-each-dead-one-had",
    );
    each_action_undone_and_forked(
        "603/each-of-two-real-dead-cards-returns-by-its-own-number-of-counters",
    );
}
