//! A transforming token (CR 111.10i, 712.1): both faces compile as card rows,
//! the back is part of the key, a back with a back refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::tokens;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, ObjRef, ObjSet, PlayerRef};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

fn pair() -> TokenFace {
    TokenFace {
        types: vec![CardType::Artifact],
        subtypes: vec!["Husk".into()],
        abilities: vec![Ability::Activated {
            cost: Default::default(),
            limits: Default::default(),
            body: Body {
                effects: vec![Effect::Transform(ObjSet::One(ObjRef::Source))],
                ..Default::default()
            },
        }],
        back: Some(Box::new(TokenFace {
            types: vec![CardType::Artifact, CardType::Creature],
            subtypes: vec!["Grafted".into()],
            pt: Some((0, 0)),
            ..TokenFace::default()
        })),
        ..TokenFace::default()
    }
}

fn spell(face: TokenFace) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
                count: Value::Fixed(1),
                who: PlayerRef::You,
                face,
            }))],
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// Both faces are rows of their own, named by their subtypes (CR 111.4).
#[test]
fn a_back_face_compiles_as_its_own_row() {
    let st = Subtypes::default();
    let rows = tokens::rows(&spell(pair()), &st).expect("compiles");
    let [front] = rows.spell.as_slice() else { panic!("one face") };
    let back = front.back.as_ref().expect("a back row");
    assert_eq!((front.name.as_str(), back.name.as_str()), ("Husk Token", "Grafted Token"));
    assert_ne!(front.row.types, back.row.types);
    assert_eq!((back.row.power, back.row.toughness, back.row.mana_value), (0, 0, 0));
    assert!(back.row.abilities.is_empty(), "the ability is the front's only");
    assert_eq!(front.row.abilities.len(), 1);
    assert_eq!(front.key, pair());
    let one = TokenFace { back: None, ..pair() };
    assert!(tokens::face(&one, &st).expect("compiles").back.is_none());
}

/// One back face, never a chain: a back with a back refuses by name.
#[test]
fn a_back_with_a_back_refuses() {
    let mut f = pair();
    f.back.as_mut().expect("back").back = Some(Box::new(TokenFace::default()));
    assert_eq!(
        tokens::face(&f, &Subtypes::default()).expect_err("refuses"),
        "engine:token back face"
    );
}
