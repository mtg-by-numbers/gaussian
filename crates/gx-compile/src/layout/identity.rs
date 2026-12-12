//! `gx-compile::layout::identity`: a face's colour identity, the colours it
//! could produce and its basic land types (CR 903.4, 903.5d, 305.6), split out
//! of the parent module.

use gx_ir::ability::Ability;
use gx_ir::card::Card;

use super::ability_colours;

/// Basic land types among a face's subtypes, WUBRG bits (CR 205.3i, 305.6).
fn land_types(c: &Card) -> u8 {
    subtype_lands(&c.subtypes)
}

/// [`land_types`] of a list of subtype names.
fn subtype_lands(subtypes: &[String]) -> u8 {
    ["Plains", "Island", "Swamp", "Mountain", "Forest"]
        .iter()
        .enumerate()
        .filter(|(_, t)| subtypes.iter().any(|s| s == *t))
        .fold(0, |m, (i, _)| m | 1 << i)
}

/// The WUBRG bits of a mana cost's coloured symbols (fixed pips + side-list).
pub(super) fn cost_colours(m: &gx_ir::cost::ManaCost) -> u8 {
    super::colours::cost_mask(m)
}

/// The types a rider production prints: its symbols, or for one mana of the
/// commander's identity (which prints none, CR 903.4) every colour when `choices`.
fn spent_types(x: &gx_ir::mana::ManaWhenSpent, choices: bool) -> Vec<gx_ir::effect::Mana> {
    use gx_ir::effect::Mana;
    match (x.identity, choices) {
        (false, _) => x.mana.iter().map(|(m, _)| *m).collect(),
        (true, true) => vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G],
        (true, false) => Vec::new(),
    }
}

/// The mana colours a face's abilities and spell effect could add, WUBRG bits, past its
/// basic land types' intrinsic abilities (the deck check's `produces`, CR
/// 903.5d). `choices` also counts a choice of every colour ("one mana of
/// any color"), which prints no symbol (CR 903.4), so identity leaves it
/// out; a choice among fewer colours ("{W} or {U}") prints its symbols and
/// always counts.
fn produced(c: &Card, choices: bool) -> u8 {
    abilities_produced(&c.abilities, land_types(c), choices)
}

/// [`produced`] over `abilities`, a created token's included: its printed
/// mana symbols are part of the card's rules text (CR 903.4).
fn abilities_produced(abilities: &[Ability], lands: u8, choices: bool) -> u8 {
    use gx_ir::effect::{Effect, Mana};
    let mut out = 0u8;
    for a in abilities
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
                    Effect::AddManaRider(x) => x.mana.iter().map(|(m, _)| *m).collect(),
                    Effect::AddManaWhenSpent(x) => spent_types(x, choices),
                    Effect::AddManaCounted { mana, .. } => vec![*mana],
                    Effect::CreateTokens(t) | Effect::CreateTokensTapped(t) => {
                        out |= abilities_produced(
                            &t.face.abilities,
                            subtype_lands(&t.face.subtypes),
                            choices,
                        );
                        continue;
                    }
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
    if let Some(front) = faces.first() {
        f.pairings = pairings(front);
        f.kinds = pair_kinds(front);
    }
    f
}

/// The deck check's pairings of a front face's partner abilities, at most
/// two (CR 702.124a, 702.124g); the rest stay [`Pairing::None`].
fn pairings(c: &Card) -> [gx_prog::card::Pairing; 2] {
    use gx_ir::keyword::Keyword as K;
    use gx_prog::card::Pairing;
    let mut out = [Pairing::None; 2];
    let found = c.abilities.iter().filter_map(|a| match a {
        // CR 702.124h.
        Ability::Keyword(K::Partner) if crate::toggle::on("partner-dropped") => None,
        Ability::Keyword(K::Partner) => Some(Pairing::Partner),
        // CR 702.124i, 702.124f: only the same text pairs.
        Ability::Keyword(K::PartnerText(_)) if crate::toggle::on("partner-text-as-partner") => {
            Some(Pairing::Partner)
        }
        Ability::Keyword(K::PartnerText(t)) => Some(Pairing::PartnerText(*t)),
        // CR 702.124k, 702.124m.
        Ability::Keyword(K::ChooseBackground) => Some(Pairing::ChooseBackground),
        Ability::Keyword(K::DoctorsCompanion) => Some(Pairing::DoctorsCompanion),
        _ => None,
    });
    for (slot, p) in out.iter_mut().zip(found) {
        *slot = p;
    }
    out
}

/// The kinds a pairing reads from a front face's type line: a legendary
/// Background enchantment (CR 702.124k), and a creature whose creature types
/// are Time Lord and Doctor and no others (CR 702.124m); and the face's "can
/// be your commander" ability (CR 903.3a). The callers add the type kinds
/// (legendary, creature, basic).
fn pair_kinds(c: &Card) -> gx_prog::card::Kinds {
    use gx_ir::filter::CardType;
    use gx_prog::card::Kinds;
    let has = |t: &str| c.subtypes.iter().any(|s| s == t);
    let mut k = Kinds(0);
    if c.is(CardType::Enchantment)
        && has("Background")
        && !crate::toggle::on("background-kind-dropped")
    {
        k = k.or(Kinds::BACKGROUND);
    }
    if c.is(CardType::Creature) && has("Time Lord") && has("Doctor") && c.subtypes.len() == 2 {
        k = k.or(Kinds::TIME_LORD_DOCTOR);
    }
    // CR 903.3a: "[this card] can be your commander".
    if c.abilities
        .iter()
        .any(|a| matches!(a, Ability::CanBeCommander))
        && !crate::toggle::on("can-be-commander-dropped")
    {
        k = k.or(Kinds::CAN_BE_COMMANDER);
    }
    k
}
