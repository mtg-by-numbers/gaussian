//! `gx-front::lower::picks`: an `Optional` over one pick is the pick with a done
//! (CR 608.2d, 700.2, [`up_to`]). Which picks lower is not asked here: `lanes::pick_set` lists
//! `Operation::ChooseObjects` and refuses by name a pick no run of `ability::instructions`
//! takes. Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use crate::toggle;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;

/// The one effect an `Optional` of `who` (`None`: the controller) whose body is
/// `steps` stands for, when that body is a single choice with the answers none
/// to all: no yes or no comes before it (CR 608.2d).
pub(crate) fn up_to(who: Option<PlayerRef>, steps: &mut Vec<Effect>) -> Option<Effect> {
    let chooser = who.unwrap_or(PlayerRef::You);
    match steps.as_slice() {
        // CR 121.2: "may draw up to N" is the one question with the answers 0 to N.
        [Effect::DrawUpTo { player, .. }] if *player == chooser => steps.pop(),
        // CR 109.5: "that player may put a card from their hand ...": the pick
        // list of that player's hand with a done.
        [Effect::ChooseCards(pick)]
            if who.is_some()
                && pick.player == chooser
                && pick.n == 1
                && !pick.upto
                // Wrong lowering (rule-wide scenario mutant `MayForced`): the
                // yes or no comes back before the list.
                && !toggle::on("split-found-choice-skipped") =>
        {
            let mut pick = pick.clone();
            // Wrong lowering (scenario mutant): the pick is compulsory.
            pick.upto = !toggle::on("that-player-pick-forced");
            Some(Effect::ChooseCards(pick))
        }
        _ => None,
    }
}
