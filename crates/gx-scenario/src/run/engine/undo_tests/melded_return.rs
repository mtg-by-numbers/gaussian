//! Undo, fork, save and load over the two cards of an exiled melded permanent that one return record holds
//! (CR 713.8c, 603.7c, 610.3). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn both_cards_of_a_melded_permanent_that_wait_to_return_are_undone_saved_and_loaded() {
    for name in [
        "713/a-real-attacker-returns-both-cards-of-the-melded-permanent-it-exiled",
        "713/a-real-exile-of-a-melded-commander-returns-the-card-that-stayed-in-exile",
        "713/a-real-exile-of-a-melded-permanent-that-comes-back-is-exiled-again-as-both-cards",
        "713/a-real-exile-of-a-stolen-melded-permanent-returns-both-cards-to-their-owner",
        "713/a-real-exile-until-its-source-leaves-returns-both-cards-of-a-melded-permanent",
        "713/a-real-exile-until-the-next-end-step-returns-both-cards-of-a-melded-permanent",
        "713/a-real-return-at-the-next-end-step-takes-both-cards-of-a-melded-permanent-that-died",
        "713/a-real-return-to-the-hand-takes-both-cards-of-a-melded-permanent-that-died",
        "713/the-second-card-of-a-melded-permanent-returns-though-the-first-has-gone",
        "713/a-melded-permanent-with-undying-returns-both-cards-with-a-counter-each",
        "713/a-real-equipment-returns-both-cards-of-a-melded-permanent-and-asks-which-to-attach-to",
        "713/a-real-linked-exile-exiles-and-returns-both-cards-of-a-melded-permanent",
        "713/a-real-paid-return-to-hand-takes-both-cards-of-a-melded-permanent",
        "713/a-real-return-unless-opponent-pays-life-takes-both-cards-of-a-melded-permanent",
        "713/a-real-opponent-may-pay-life-or-return-takes-both-cards-of-a-melded-permanent",
        "713/a-real-return-with-role-token-creates-one-attached-to-each-card-of-a-melded-permanent",
    ] {
        each_action_undone_and_forked(name);
    }
}
