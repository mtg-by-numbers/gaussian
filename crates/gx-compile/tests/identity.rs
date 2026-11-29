//! Colour identity computed by the designed compiler from the typed IR (CR
//! 903.4, 903.4c, 903.4d): the mana cost's colours, the mana symbols the
//! rules text prints (abilities' mana costs and the mana they add), never a
//! basic land type's intrinsic ability, and the union over faces; the deck
//! check reads it through `DeckFacts` (903.5c). Ported from the parked
//! proof-of-concept test.

gx_alloc::install!();

use gx_compile::layout::{deck_facts, identity, identity_of};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Supertype};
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
            },
        })
        .collect();
    Card {
        types,
        cost: Some(ManaCost {
            pips,
            generic: 1,
            x: 0,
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
                x: 0,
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
