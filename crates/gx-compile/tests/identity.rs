//! Colour identity computed by the designed compiler from the typed IR (CR
//! 903.4, 903.4c, 903.4d): the mana cost's colours, the mana symbols the
//! rules text prints (abilities' mana costs and the mana they add), never a
//! basic land type's intrinsic ability, and the union over faces; the deck
//! check reads it through `DeckFacts` (903.5c). Ported from the parked
//! proof-of-concept test.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, deck_facts, identity, identity_of};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange, Mode};
use gx_ir::change::Change;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Colour, Supertype};
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::card::Identity;
use gx_prog::table::NameId;

fn card(types: Vec<CardType>, pips: [u8; 6], adds: Vec<Mana>) -> Card {
    let abilities = adds
        .into_iter()
        .map(|m| Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::AddMana(vec![(m, 1)])],
                ..Default::default()
            },
        })
        .collect();
    Card {
        types,
        cost: Some(ManaCost {
            pips,
            generic: 1,
            ..ManaCost::default()
        }),
        pt: Some((1, 1)),
        abilities,
        ..Card::default()
    }
}

/// CR 903.4: the mana cost's coloured symbols; generic adds none.
#[test]
fn cost_colours_are_the_identity() {
    let c = card(vec![CardType::Creature], [1, 0, 0, 2, 0, 0], vec![]);
    assert_eq!(identity(&c), 0b0_1001, "W and R");
}

/// CR 903.4: a printed mana symbol in the rules text counts; colourless
/// mana adds no colour.
#[test]
fn rules_text_mana_symbols_count() {
    let c = card(
        vec![CardType::Creature],
        [0, 0, 0, 0, 1, 0],
        vec![Mana::B, Mana::C],
    );
    assert_eq!(identity(&c), 0b1_0100, "G cost, B in text");
    let mut a = card(vec![CardType::Artifact], [0; 6], vec![]);
    a.abilities.push(Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(ManaCost {
                pips: [0, 1, 0, 0, 0, 0],
                generic: 2,
                ..ManaCost::default()
            })],
        },
        limits: Limits::default(),
        body: Body::default(),
    });
    assert_eq!(identity(&a), 0b0_0010, "U in an activation cost");
}

/// CR 903.4c: a basic land's intrinsic ability is reminder text: a Forest is
/// colourless in identity though it taps for green.
#[test]
fn basic_land_type_adds_no_identity() {
    let mut c = card(vec![CardType::Land], [0; 6], vec![Mana::G]);
    c.cost = None;
    c.pt = None;
    c.supertypes = vec![Supertype::Basic];
    c.subtypes = vec!["Forest".into()];
    assert_eq!(identity(&c), 0);
    let f = deck_facts(NameId(1), &[&c]);
    assert_eq!(f.identity, Identity::NONE);
    assert_eq!(f.land_types.bits(), 1 << 4, "Forest");
}

/// CR 903.4d: a card's identity is the union over its faces, and the deck
/// check's facts carry it.
#[test]
fn identity_is_the_union_over_faces() {
    let front = card(vec![CardType::Creature], [0, 1, 0, 0, 0, 0], vec![]);
    let back = card(vec![CardType::Creature], [0; 6], vec![Mana::R]);
    assert_eq!(
        identity_of(&[&front, &back]),
        0b0_1010,
        "U front, R on the back"
    );
    let f = deck_facts(NameId(7), &[&front, &back]);
    assert_eq!(f.identity, Identity::U.or(Identity::R));
    assert_eq!(f.produces, Identity::R);
}

/// A spell (instant or sorcery) whose effect adds `adds`.
fn spell(ty: CardType, adds: Vec<Mana>, choice: Option<Vec<Mana>>) -> Card {
    let mut effects = vec![Effect::AddMana(adds.into_iter().map(|m| (m, 1)).collect())];
    if let Some(colours) = choice {
        effects = vec![Effect::AddManaChoice {
            colours,
            amount: 1,
            identity: false,
        }];
    }
    Card {
        types: vec![ty],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// CR 903.4: a mana symbol printed in a spell's own effect counts; an
/// instant adding one of each colour has a five-colour identity.
#[test]
fn spell_text_mana_symbols_count() {
    use Mana::*;
    let prism = spell(CardType::Instant, vec![W, U, B, R, G], None);
    assert_eq!(identity(&prism), 0b1_1111, "Stub Prism Burst");
    let f = deck_facts(NameId(2), &[&prism]);
    assert_eq!(f.produces, Identity::from_bits(0b1_1111));
    let spark = spell(CardType::Sorcery, vec![R], None);
    assert_eq!(identity(&spark), 0b0_1000, "red from a sorcery");
}

/// CR 903.4: colourless mana adds no colour, and a choice of every colour
/// prints no symbol, from a spell as from an ability.
#[test]
fn spell_colourless_and_any_colour_add_none() {
    use Mana::*;
    let c = spell(CardType::Instant, vec![C], None);
    assert_eq!(identity(&c), 0);
    let any = spell(CardType::Sorcery, vec![], Some(vec![W, U, B, R, G]));
    assert_eq!(identity(&any), 0, "a choice of every colour");
}

/// "[This card] is `colours`" as a characteristic-defining ability (CR 604.3).
fn sets_its_colours(pips: [u8; 6], colours: Vec<Colour>) -> Card {
    let mut c = card(vec![CardType::Creature], pips, vec![]);
    c.abilities.push(Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Cda(Box::new(Cda {
            change: CdaChange::Colors {
                mode: Mode::Set,
                colours,
            },
            cda: true,
        }))],
        cond: None,
    }));
    c
}

/// CR 604.3, 105.2, 903.4: the colours a card sets for itself replace its
/// cost's as the face's colours, leave no layer part behind, and join the
/// identity beside the cost's symbols.
#[test]
fn colours_a_card_sets_for_itself_are_its_faces_and_its_identitys() {
    let all = vec![Colour::W, Colour::U, Colour::B, Colour::R, Colour::G];
    let red = [0, 0, 0, 1, 0, 0];
    const MULTICOLOURED: u8 = 1 << 6;
    // The byte says too that an ability gives them (CR 604.3a), for a merged permanent that has the face below.
    const OWN: u8 = gx_prog::cda::COLOURS_BY_ABILITY;
    for (c, face, id) in [
        (sets_its_colours([0; 6], all), 0x1F | MULTICOLOURED, 0x1F),
        (sets_its_colours(red, vec![]), 0, 0b0_1000),
        (sets_its_colours(red, vec![Colour::G]), 0b1_0000, 0b1_1000),
    ] {
        let row = compile(&c, &Subtypes::default()).expect("the card compiles");
        assert_eq!((row.colours, row.statics.len()), (face | OWN, 0));
        assert_eq!(identity(&c), id);
    }
}
