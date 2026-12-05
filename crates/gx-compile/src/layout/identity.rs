//! `gx-compile::layout::identity`: a face's colour identity, the colours it
//! could produce and its basic land types (CR 903.4, 903.5d, 305.6), split out
//! of the parent module.

use gx_ir::ability::Ability;
use gx_ir::card::Card;

use super::ability_colours;

/// Basic land types among a face's subtypes, WUBRG bits (CR 205.3i, 305.6).
fn land_types(c: &Card) -> u8 {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .iter()
        .enumerate()
        .filter(|(_, t)| c.subtypes.iter().any(|s| s == *t))
        .fold(0, |m, (i, _)| m | 1 << i)
}

/// The WUBRG bits of a mana cost's coloured symbols (fixed pips + side-list).
pub(super) fn cost_colours(m: &gx_ir::cost::ManaCost) -> u8 {
    super::colours::cost_mask(m)
}

/// The mana colours a face's abilities and spell effect could add, WUBRG bits, past its
/// basic land types' intrinsic abilities (the deck check's `produces`, CR
/// 903.5d). `choices` also counts a choice of every colour ("one mana of
/// any color"), which prints no symbol (CR 903.4), so identity leaves it
/// out; a choice among fewer colours ("{W} or {U}") prints its symbols and
/// always counts.
fn produced(c: &Card, choices: bool) -> u8 {
    use gx_ir::effect::{Effect, Mana};
    let lands = land_types(c);
    let mut out = 0u8;
    for a in c
        .abilities
        .iter()
        .filter(|a| !super::colours::intrinsic(a, lands))
    {
        if let Ability::Activated { body, .. }
        | Ability::Triggered { body, .. }
        | Ability::Spell(body) = a
        {
            for e in crate::walk::all(&body.effects) {
                let types: Vec<Mana> = match e {
                    Effect::AddMana(v) => v.iter().map(|(m, _)| *m).collect(),
                    Effect::AddManaChoice { colours, .. } if choices || colours.len() < 5 => {
                        colours.clone()
                    }
                    // A restricted production still prints its symbol (CR
                    // 106.6, 903.4): "{T}: add {W}, spend only on Angel
                    // spells" puts W in its commander's identity.
                    Effect::AddManaMore(x) => x.mana.iter().map(|(m, _)| *m).collect(),
                    Effect::AddManaCounted { mana, .. } => vec![*mana],
                    _ => continue,
                };
                out |= types
                    .iter()
                    .filter(|m| (**m as u8) < 5)
                    .fold(0, |b, m| b | 1 << (*m as u8));
            }
        }
    }
    out
}

/// One face's colour identity, WUBRG bits (CR 903.4): its mana cost and
/// printed mana symbols in rules text, never a basic land's intrinsic ability
/// (903.4c). Faces with colour indicators are refused at lowering.
pub fn identity(c: &Card) -> u8 {
    let mut id = c.cost.as_ref().map_or(0, cost_colours);
    for a in &c.abilities {
        id |= ability_colours(a);
    }
    id | produced(c, false)
}

/// A card's colour identity over its faces (CR 903.4d): their union.
pub fn identity_of(faces: &[&Card]) -> u8 {
    if crate::toggle::on("identity-first-face-only") {
        return faces.first().map_or(0, |c| identity(c));
    }
    faces.iter().fold(0, |m, c| m | identity(c))
}

/// The deck check's facts of a card from its faces (CR 903.4, 903.5d):
/// identity, the colours it could produce and its basic land types; the
/// rest is left as [`gx_prog::card::DeckFacts::new`] sets it.
pub fn deck_facts(name: gx_prog::table::NameId, faces: &[&Card]) -> gx_prog::card::DeckFacts {
    use gx_prog::card::{DeckFacts, Identity, LandTypes};
    let mut f = DeckFacts::new(name);
    f.identity = Identity::from_bits(identity_of(faces));
    f.produces = Identity::from_bits(faces.iter().fold(0, |m, c| m | produced(c, true)));
    f.land_types = LandTypes::from_bits(faces.iter().fold(0, |m, c| m | land_types(c)));
    f
}
