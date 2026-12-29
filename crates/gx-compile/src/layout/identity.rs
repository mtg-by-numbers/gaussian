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

/// Whether land `c` prints a `{T}: Add` ability of its own that is the same as the one a basic land type of it gives
/// (CR 305.6). Only the type's goes when the permanent loses the type, and `gx-view::act_sets::printed_lost` knows it
/// by its shape alone, so the two could not be told apart (#7867).
pub(super) fn prints_type_mana(c: &Card) -> bool {
    let lands = u8::from(c.is(gx_ir::filter::CardType::Land)) * land_types(c);
    let given = |bit: u8| {
        c.abilities
            .iter()
            .filter(|a| super::colours::intrinsic(a, bit))
            .count()
    };
    (0..5)
        .map(|i| lands & 1 << i)
        .any(|bit| bit != 0 && given(bit) > 1)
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
    abilities
        .iter()
        .filter(|a| !super::colours::intrinsic(a, lands) && (choices || !firebending(a)))
        .fold(0, |out, a| {
            out | match a {
                Ability::Activated { body, .. }
                | Ability::Triggered { body, .. }
                | Ability::Spell(body) => body_produced(body, choices),
                // An ability this one grants, or has only in some zone, is printed on the card
                // (CR 903.4); another object may be the one that makes the mana (CR 903.5d).
                Ability::Scoped(x) if !choices => {
                    abilities_produced(std::slice::from_ref(&x.ability), 0, false)
                }
                Ability::Static(s) if !choices => granted_produced(&s.changes),
                _ => 0,
            }
        })
}

/// Whether `a` is what firebending means (CR 702.189a): its red symbol stands in reminder text
/// alone, which an identity ignores (CR 903.4c). The census over the pool holds this shape test
/// to the release's identities, so a card that prints the same trigger in full fails there.
fn firebending(a: &Ability) -> bool {
    use gx_ir::ability::TriggerEvent;
    use gx_ir::effect::Effect;
    use gx_ir::filter::{Filter, ObjRef};
    let Ability::Triggered { event, body } = a else {
        return false;
    };
    matches!(
        event,
        TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source))
    ) && matches!(
        body.effects.as_slice(),
        [Effect::AddManaPersists(
            _,
            gx_ir::continuous::Duration::EndOfCombat
        )]
    )
}

/// The mana symbols printed in the abilities `changes` grant (CR 903.4).
fn granted_produced(changes: &[gx_ir::change::Change]) -> u8 {
    changes.iter().fold(0, |out, c| match c {
        gx_ir::change::Change::GrantAbility(a) => {
            out | abilities_produced(std::slice::from_ref(&**a), 0, false)
        }
        _ => out,
    })
}

/// How many effects are nested in `e` when it is a choice of any one colour of mana (CR 106.1):
/// five lists in the order W U B R G, each with one production. What else a list does with its
/// colour, such as ask who pays to stop it, prints no other symbol of its own.
fn any_one_colour(e: &gx_ir::effect::Effect) -> Option<usize> {
    use gx_ir::effect::{Effect, Mana};
    let Effect::ChooseAmong(lists) = e else {
        return None;
    };
    let of = |e: &Effect| match e {
        Effect::AddMana(v) => v.first().map(|(m, _)| *m),
        Effect::AddManaCounted { mana, .. } => Some(*mana),
        Effect::AddManaMore(x) => x.mana.first().map(|(m, _)| *m),
        _ => None,
    };
    let nested: Vec<_> = lists.iter().map(|l| crate::walk::all(l)).collect();
    let made = nested.iter().map(|l| {
        let mut made = l.iter().filter_map(|e| of(e));
        made.next().filter(|_| made.next().is_none())
    });
    let all = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G].map(Some);
    made.eq(all).then(|| nested.iter().map(Vec::len).sum())
}

/// [`abilities_produced`] of the token `face`. The symbols of a token that a rule defines stand in
/// reminder text, so they are no part of an identity (CR 111.10, 903.4c).
fn token_produced(face: &gx_ir::tokens::TokenFace, choices: bool) -> u8 {
    let by_rule = matches!(face.subtypes.as_slice(), [s]
        if gx_ir::tokens::NAMED_ARTIFACT_TOKENS.contains(&s.as_str()));
    if by_rule && !choices {
        return 0;
    }
    abilities_produced(&face.abilities, subtype_lands(&face.subtypes), choices)
}

/// [`abilities_produced`] of one body.
fn body_produced(body: &gx_ir::effect::Body, choices: bool) -> u8 {
    use gx_ir::effect::{Effect, Mana};
    let mut out = 0u8;
    let mut all = crate::walk::all(&body.effects).into_iter();
    while let Some(e) = all.next() {
        // CR 903.4: "choose a color, add that much mana of that color" prints no symbol. Its lists
        // are what the walk gives next.
        if !choices && let Some(nested) = any_one_colour(e) {
            all.by_ref().take(nested).for_each(drop);
            continue;
        }
        let types: Vec<Mana> = match e {
            Effect::AddMana(v) => v.iter().map(|(m, _)| *m).collect(),
            // CR 903.4: "any color" and "any combination of colors" print no symbol.
            Effect::AddManaChoice { colours, .. } | Effect::AddManaCountedEach { colours, .. }
                if choices || colours.len() < 5 =>
            {
                colours.clone()
            }
            // A restricted production still prints its symbol (CR
            // 106.6, 903.4): "{T}: add {W}, spend only on Angel
            // spells" puts W in its commander's identity.
            Effect::AddManaMore(x) => x.mana.iter().map(|(m, _)| *m).collect(),
            Effect::AddManaRider(x) => x.mana.iter().map(|(m, _)| *m).collect(),
            Effect::AddManaWhenSpent(x) => spent_types(x, choices),
            Effect::AddManaCounted { mana, .. } => vec![*mana],
            // Prints no symbol (CR 903.4): any colour, as a choice of every colour.
            Effect::AddManaDifferent(_) | Effect::AddManaDifferentMore(_) if choices => {
                vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G]
            }
            Effect::CreateTokens(t) | Effect::CreateTokensSized(t, ..) => {
                out |= token_produced(&t.face, choices);
                continue;
            }
            // CR 903.4: printed inside this ability's text.
            Effect::DelayedTrigger(d) if !choices => {
                out |= body_produced(&d.body, false);
                continue;
            }
            Effect::Reflexive { body, .. } if !choices => {
                out |= body_produced(body, false);
                continue;
            }
            Effect::Continuous(x) if !choices => {
                out |= granted_produced(&x.changes);
                continue;
            }
            _ => continue,
        };
        out |= types
            .iter()
            .filter(|m| (**m as u8) < 5)
            .fold(0, |b, m| b | 1 << (*m as u8));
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
/// identity, the colours it could produce, its basic land types and its
/// [`kinds_of`] the front face; the rest is left as [`gx_prog::card::DeckFacts::new`] sets it.
pub fn deck_facts(name: gx_prog::table::NameId, faces: &[&Card]) -> gx_prog::card::DeckFacts {
    deck_facts_named(name, faces, &|_| None)
}

/// [`deck_facts`] with the deck's name table: `lookup` gives the id of the card
/// a "partner with" ability names (CR 702.124j); a name it does not know pairs
/// with no card, so that ability is left out.
pub fn deck_facts_named(
    name: gx_prog::table::NameId,
    faces: &[&Card],
    lookup: &dyn Fn(&str) -> Option<gx_prog::table::NameId>,
) -> gx_prog::card::DeckFacts {
    use gx_prog::card::{DeckFacts, Identity, LandTypes};
    let mut f = DeckFacts::new(name);
    f.identity = Identity::from_bits(identity_of(faces));
    f.produces = Identity::from_bits(faces.iter().fold(0, |m, c| m | produced(c, true)));
    f.land_types = LandTypes::from_bits(faces.iter().fold(0, |m, c| m | land_types(c)));
    if let Some(front) = faces.first() {
        f.pairings = pairings(front, lookup);
        f.kinds = kinds_of(front);
        f.copy_limit = copy_limit(front);
    }
    f
}

/// A card's own copy limit (CR 113.6n, 100.2a): the printed "any number" or
/// "up to N" of the front face, else the row's.
fn copy_limit(c: &Card) -> gx_prog::card::CopyLimit {
    use gx_prog::card::CopyLimit;
    if crate::toggle::on("deck-copies-dropped") {
        return CopyLimit::Row;
    }
    c.abilities
        .iter()
        .find_map(|a| match a {
            Ability::DeckCopies(None) => Some(CopyLimit::Any),
            Ability::DeckCopies(Some(n)) => Some(CopyLimit::UpTo(*n)),
            _ => None,
        })
        .unwrap_or_default()
}

/// The deck check's pairings of a front face's partner abilities, at most
/// two (CR 702.124a, 702.124g); the rest stay [`Pairing::None`].
fn pairings(
    c: &Card,
    lookup: &dyn Fn(&str) -> Option<gx_prog::table::NameId>,
) -> [gx_prog::card::Pairing; 2] {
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
        // CR 702.124j: pairs only with the card of that name.
        Ability::Keyword(K::PartnerWith(_)) if crate::toggle::on("partner-with-as-partner") => {
            Some(Pairing::Partner)
        }
        Ability::Keyword(K::PartnerWith(n)) => lookup(n).map(Pairing::PartnerWith),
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

/// All the kinds of a card from its front face: the supertype and type kinds
/// (legendary, basic, creature, planeswalker), a Vehicle or a Spacecraft with
/// its printed power/toughness box (CR 903.3), and [`pair_kinds`].
pub fn kinds_of(c: &Card) -> gx_prog::card::Kinds {
    use gx_ir::filter::{CardType, Supertype};
    use gx_prog::card::Kinds;
    let mut k = pair_kinds(c);
    let has = |t: &str| c.subtypes.iter().any(|s| s == t);
    if c.supertypes.contains(&Supertype::Legendary) {
        k = k.or(Kinds::LEGENDARY);
    }
    if c.lights != 0 {
        k = k.or(Kinds::ATTRACTION);
    }
    // Wrong compile (CR 305.8): a land with a basic land type is basic.
    let land_typed = c.is(CardType::Land)
        && ["Plains", "Island", "Swamp", "Mountain", "Forest"]
            .iter()
            .any(|t| has(t));
    if c.supertypes.contains(&Supertype::Basic)
        || (land_typed && crate::toggle::on("basic-land-type-is-basic"))
    {
        k = k.or(Kinds::BASIC);
    }
    if c.is(CardType::Creature) {
        k = k.or(Kinds::CREATURE);
    }
    if c.is(CardType::Planeswalker) {
        k = k.or(Kinds::PLANESWALKER);
    }
    if c.pt.is_some() {
        if has("Vehicle") {
            k = k.or(Kinds::VEHICLE);
        }
        if has("Spacecraft") {
            k = k.or(Kinds::SPACECRAFT_PT);
        }
    }
    k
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
    // Wrong compile (CR 702.124m): any creature is a Time Lord Doctor.
    if c.is(CardType::Creature)
        && ((has("Time Lord") && has("Doctor") && c.subtypes.len() == 2)
            || crate::toggle::on("doctor-kind-any-creature"))
    {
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

#[cfg(test)]
mod tests {
    use super::kinds_of;
    use gx_ir::ability::Ability;
    use gx_ir::card::Card;
    use gx_ir::filter::{CardType, Supertype};
    use gx_prog::card::Kinds;

    fn card(types: &[CardType], subtypes: &[&str], pt: Option<(i16, i16)>) -> Card {
        Card {
            types: types.to_vec(),
            supertypes: vec![Supertype::Legendary],
            subtypes: subtypes.iter().map(|s| (*s).to_owned()).collect(),
            pt,
            ..Card::default()
        }
    }

    /// CR 903.3: the printed box makes a Vehicle or a Spacecraft a commander kind.
    #[test]
    fn a_vehicle_or_spacecraft_kind_needs_the_printed_box() {
        let k = |c: &Card| kinds_of(c);
        let v = k(&card(&[CardType::Artifact], &["Vehicle"], Some((3, 3))));
        assert!(v.has(Kinds::LEGENDARY.or(Kinds::VEHICLE)) && !v.has(Kinds::SPACECRAFT_PT));
        let s = k(&card(&[CardType::Artifact], &["Spacecraft"], Some((4, 4))));
        assert!(s.has(Kinds::LEGENDARY.or(Kinds::SPACECRAFT_PT)) && !s.has(Kinds::VEHICLE));
        let none = k(&card(&[CardType::Artifact], &["Spacecraft"], None));
        assert!(!none.has(Kinds::SPACECRAFT_PT));
        assert!(!k(&card(&[CardType::Artifact], &["Vehicle"], None)).has(Kinds::VEHICLE));
    }

    /// CR 903.3, 903.12c, 702.124k, 702.124m: the type and pairing kinds join.
    #[test]
    fn the_type_and_pairing_kinds_join() {
        let pw = kinds_of(&card(&[CardType::Planeswalker], &[], None));
        assert!(pw.has(Kinds::PLANESWALKER) && !pw.has(Kinds::CREATURE));
        let bg = kinds_of(&card(&[CardType::Enchantment], &["Background"], None));
        assert!(bg.has(Kinds::LEGENDARY.or(Kinds::BACKGROUND)));
        let d = kinds_of(&card(
            &[CardType::Creature],
            &["Time Lord", "Doctor"],
            Some((2, 2)),
        ));
        assert!(
            d.has(
                Kinds::LEGENDARY
                    .or(Kinds::CREATURE)
                    .or(Kinds::TIME_LORD_DOCTOR)
            )
        );
        let mut says = card(&[CardType::Artifact], &[], None);
        says.abilities.push(Ability::CanBeCommander);
        assert!(kinds_of(&says).has(Kinds::CAN_BE_COMMANDER));
        let mut basic = card(&[CardType::Land], &[], None);
        basic.supertypes = vec![Supertype::Basic];
        assert!(kinds_of(&basic).has(Kinds::BASIC) && !kinds_of(&basic).has(Kinds::LEGENDARY));
    }
}
