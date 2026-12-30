//! Undo, fork, save and load with the mark of a "for as long as" duration that ended while its ability was
//! on the stack (CR 611.2b): written, read and freed, the loaded game plays the same.

use super::each_action_undone_and_forked;

#[test]
fn a_duration_that_is_over_is_undone_saved_and_loaded() {
    for name in [
        "611/a-real-effect-while-its-source-remains-tapped-is-lost-when-the-source-untaps-and-taps-again",
        "611/a-real-control-effect-while-you-control-its-source-is-lost-when-the-source-is-taken-and-returned",
        "611/a-real-enters-control-effect-does-nothing-when-its-source-is-taken-and-comes-back",
        "611/a-real-control-effect-is-lost-when-its-source-phases-out-and-in-before-it-begins",
        "611/a-real-untap-ban-begins-when-its-own-ability-taps-the-source-that-was-untapped",
        "611/a-real-untap-ban-never-begins-when-something-else-tapped-the-source-again",
        "707/a-real-copy-of-an-ability-whose-duration-is-over-has-a-duration-of-its-own",
        "611/a-real-control-effect-ends-between-the-two-sentences-of-the-spell-that-destroys-its-source",
        "611/a-real-control-effect-ends-as-a-spell-untaps-its-source-before-that-spell-goes-on",
        "611/a-real-control-effect-while-you-control-its-tapped-source-ends-when-the-source-changes-hands",
        "611/a-real-control-effect-while-you-control-its-tapped-source-is-lost-when-that-is-taken-first",
        "611/a-real-dragon-stays-taken-while-its-tapped-taker-is-left-tapped",
        "611/a-real-copy-effect-until-the-next-end-step-ends-as-any-players-end-step-begins",
        "611/a-real-copied-end-step-trigger-does-not-trigger-as-the-copy-effect-ends",
        "611/a-real-copy-effect-made-in-an-end-step-lasts-until-the-next-one",
        "611/a-real-artifact-locks-activated-abilities-while-target-remains-tapped",
        "611/a-real-while-tapped-lock-does-not-return-when-target-taps-again",
    ] {
        each_action_undone_and_forked(name);
    }
}
