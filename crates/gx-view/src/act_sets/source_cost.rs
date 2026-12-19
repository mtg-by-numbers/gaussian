//! An activation cost that is its source's mana cost (CR 118.6, 202.1, 602.2b;
//! leg [`MANA_COST_OF_SOURCE`]), decoded with the granted ability that has it.
//!
//! The ability's source is the object it was granted to, so the cost is known
//! only per object: [`with_source_cost`] adds the printed mana cost of the face
//! the decode names to the ability's own mana part. Every reader of a granted
//! ability ([`super::ability_at`], [`super::Reader`]) and the `Activate` frame
//! see the one sum, so reductions and increases apply after it (CR 601.2f).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#total-cost-6012f).

use crate::derive::Program;
use gx_prog::spell::Ability;
use gx_prog::spell_legs::MANA_COST_OF_SOURCE;

/// Whether `ab`'s cost includes its source's mana cost.
pub fn has_source_cost(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| l.kind == MANA_COST_OF_SOURCE)
}

/// `ab`, with the mana cost of face `face` added to its own when its cost
/// includes its source's (CR 602.2b). That face is the object's printed one:
/// a graveyard card's (CR 712.6a: a double-faced card's front; CR 719.2: a
/// prototype card's full cost; a split card's combined face 0, CR 709.4b).
/// `{X}` in it is 0 (CR 107.3g: [`gx_prog::spell::Pips`] holds no X), and its
/// hybrid and Phyrexian symbols are the engine's to announce (CR 107.4e). No
/// face (face down, CR 708.2) or no mana cost adds nothing: the engine refuses
/// such an ability (CR 118.6). Any other ability is returned as it is.
pub fn with_source_cost<'p>(
    prog: &dyn Program,
    face: Option<(u16, u8)>,
    mut ab: Ability<'p>,
) -> Ability<'p> {
    if !has_source_cost(&ab) {
        return ab;
    }
    // Engine points (CR 712.6a, 719.2): the cost is read from the other face.
    let other = gx_state::mutant::on("source-cost-reads-back-face")
        || gx_state::mutant::on("source-cost-reads-prototype");
    let face = face.map(|(c, f)| (c, f | u8::from(other)));
    if let Some(s) = face.and_then(|(card, f)| prog.spell(card, f)) {
        for (p, add) in ab.cost.iter_mut().zip(s.cost) {
            *p = p.saturating_add(add);
        }
        // Engine point (CR 107.3g): each {X} of the source's cost counts as 2.
        if gx_state::mutant::on("source-cost-x-counts-two") {
            ab.cost[7] = ab.cost[7].saturating_add(s.x.saturating_mul(2));
        }
    }
    ab
}
