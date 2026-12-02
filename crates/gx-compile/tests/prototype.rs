//! Compiling a `Layout::prototype` card into `Row::proto` while keeping its
//! normal printed face values (CR 719.1, 719.2, 719.5; colour identity CR 903.4).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{compile, keyword_bit, types};
use gx_compile::proto::Proto;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;

fn mana(generic: u8, pips: [u8; 6]) -> ManaCost {
    ManaCost {
        pips,
        generic,
        ..ManaCost::default()
    }
}

fn stub_prototype_card() -> Card {
    Card {
        types: vec![CardType::Artifact, CardType::Creature],
        subtypes: vec!["Construct".into()],
        cost: Some(mana(6, [0; 6])),
        pt: Some((5, 4)),
        abilities: vec![
            Ability::Prototype {
                cost: mana(1, [0, 0, 1, 0, 0, 0]), // {1}{B}
                power: 1,
                toughness: 1,
            },
            Ability::Keyword(Keyword::Deathtouch),
        ],
        ..Card::default()
    }
}

#[test]
fn compile_prototype_populates_proto_and_keeps_printed_face() {
    let st = Subtypes::default();
    let card = stub_prototype_card();
    let row = compile(&card, &st).expect("prototype card compiles");

    // Prototype inset characteristics (CR 719.2).
    assert_eq!(
        row.proto,
        Some(Proto {
            cost: [0, 0, 1, 0, 0, 0, 0, 1],
            mana_value: 2,
            colours: 1 << 2, // Black
            power: 1,
            toughness: 1,
            flex: Vec::new(),
        })
    );

    // Main face values remain the printed ones (CR 719.2, 719.5).
    assert_eq!(row.cost, [0, 0, 0, 0, 0, 0, 0, 6]);
    assert_eq!(row.mana_value, 6);
    assert_eq!(row.colours, 0);
    assert_eq!(row.power, 5);
    assert_eq!(row.toughness, 4);
    assert_eq!(row.types, types::ARTIFACT | types::CREATURE);
    assert_ne!(row.keywords & keyword_bit(Keyword::Deathtouch), 0);
    assert!(row.abilities.is_empty());

    // Prototype mana symbols count toward Commander colour identity (CR 903.4).
    assert_eq!(row.identity, 1 << 2);
}

#[test]
fn compile_two_prototype_abilities_refuses() {
    let st = Subtypes::default();
    let mut card = stub_prototype_card();
    card.abilities.push(Ability::Prototype {
        cost: mana(2, [0, 0, 0, 1, 0, 0]),
        power: 2,
        toughness: 2,
    });
    assert_eq!(compile(&card, &st).unwrap_err(), "engine:prototype twice");
}

#[test]
fn compile_normal_card_has_no_proto() {
    let st = Subtypes::default();
    let card = Card {
        types: vec![CardType::Creature],
        cost: Some(mana(2, [0, 0, 0, 0, 1, 0])),
        pt: Some((2, 2)),
        ..Card::default()
    };
    let row = compile(&card, &st).expect("normal creature compiles");
    assert_eq!(row.proto, None);
}

#[test]
fn compile_multicolour_prototype_sets_multicoloured_bit() {
    let st = Subtypes::default();
    let card = Card {
        types: vec![CardType::Artifact, CardType::Creature],
        cost: Some(mana(7, [0; 6])),
        pt: Some((5, 5)),
        abilities: vec![Ability::Prototype {
            cost: mana(1, [1, 0, 1, 0, 0, 0]), // {1}{W}{B}
            power: 2,
            toughness: 2,
        }],
        ..Card::default()
    };
    let row = compile(&card, &st).expect("multicolour prototype compiles");
    let proto = row.proto.expect("proto present");
    assert_eq!(proto.mana_value, 3);
    assert_eq!(proto.colours, (1 << 0) | (1 << 2) | (1 << 6));
    assert_eq!(row.identity, (1 << 0) | (1 << 2));
}
