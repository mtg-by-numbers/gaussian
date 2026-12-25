//! `gx-front::lower::keyword_act::learn`: "learn" (CR 701.48a).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_ir::effect::Effect;
use gx_ir::filter::PlayerSet;

/// "Learn" (CR 701.48a): the player may discard a card, and draws one if they
/// did. The format has no cards from outside the game, so the first choice the
/// rule gives (a Lesson fetched into hand) is never on offer. With an empty
/// hand there is nothing to discard, so the optional pair is not asked.
pub(super) fn lower(who: gx_ir::filter::PlayerRef) -> Vec<Effect> {
    use gx_ir::discard::Discard;
    use gx_ir::value::Value as Num;
    let mut rummage = vec![Effect::Discard(Box::new(Discard::Cards {
        players: PlayerSet::One(who),
        count: Num::Fixed(1),
        random: false,
    }))];
    // Mutant: the discard is made and nothing is drawn for it.
    if !crate::toggle::on("learn-no-draw") {
        rummage.push(Effect::Draw(PlayerSet::One(who), Num::Fixed(1)));
    }
    // Mutant: the rummage is not optional.
    if crate::toggle::on("learn-forced") {
        return rummage;
    }
    vec![Effect::May(rummage)]
}
