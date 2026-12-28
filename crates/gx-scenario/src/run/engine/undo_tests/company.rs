//! Creatures that attack or block only with others, or only so many together: every step of the
//! declaration is undone, saved and loaded (CR 506.5, 508.1, 509.1).

#[test]
fn a_declaration_judged_as_one_set_is_undone_saved_and_loaded() {
    for name in [
        "506/a-real-creature-that-can-only-attack-alone-attacks-alone",
        "506/a-real-creature-that-can-only-attack-alone-keeps-the-others-home",
        "506/a-real-creature-that-cannot-attack-alone-attacks-with-another",
        "508/a-declaration-that-lacks-the-mana-for-its-company-starts-again",
        "508/a-limit-of-one-attacker-keeps-home-a-real-creature-that-cannot-attack-alone",
        "508/a-payable-attack-is-found-after-two-that-were-taken-back",
        "508/a-real-creature-needs-a-creature-of-two-colours-to-attack-with-it",
        "508/a-real-creature-needs-a-stronger-one-to-attack-with-it",
        "508/a-real-creature-needs-two-others-to-attack-with-it",
        "508/a-real-creature-that-cannot-attack-alone-stays-home-though-it-must-attack",
        "508/a-real-creature-that-must-attack-and-cannot-alone-brings-another",
        "508/a-real-creature-with-a-counter-may-attack-alone",
        "508/a-real-creature-without-its-counter-may-not-attack-alone",
        "508/a-second-combat-counts-declarations-taken-back-anew",
        "508/sixteen-real-creatures-that-cannot-attack-alone-leave-a-limit-of-one-in-force",
        "508/the-tax-on-both-real-creatures-is-paid-and-both-attack",
        "508/the-tax-on-both-real-creatures-is-paid-or-neither-attacks",
        "508/three-real-creatures-that-must-attack-under-a-limit-of-two",
        "509/a-limit-on-blockers-and-an-attacker-that-all-must-block",
        "509/no-more-than-two-real-creatures-block-for-each-player",
        "802/a-real-creature-that-cannot-block-alone-counts-only-its-own-players-blockers",
    ] {
        super::each_action_undone_and_forked(name);
    }
}
