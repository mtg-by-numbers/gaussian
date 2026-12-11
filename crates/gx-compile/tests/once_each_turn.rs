//! Compiling "activate only once each turn" (CR 602.5b) into a
//! [`gx_prog::spell::leg::ONCE_PER_TURN`] leg in `gx_compile::layout`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::{Leg, leg};

const ONCE_LEG: Leg = Leg {
    kind: leg::ONCE_PER_TURN,
    n: 1,
    filter: ProgFilter::ANY,
};

fn gain_life_body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

fn generic_one_cost() -> Cost {
    Cost {
        parts: vec![CostPart::Mana(ManaCost {
            generic: 1,
            ..ManaCost::default()
        })],
    }
}

/// CR 602.5b: an activated ability with `once_each_turn: true` compiles and
/// carries exactly one `ONCE_PER_TURN` leg.
#[test]
fn once_each_turn_ability_compiles_with_leg() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: generic_one_cost(),
            limits: Limits {
                any_player: false,
                sorcery: false,
                once_each_turn: true,
                cond: None,
                ..Limits::default()
            },
            body: gain_life_body(),
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    let ab = &row.abilities[0];
    assert!(!ab.sorcery);
    assert!(!ab.mana);
    assert_eq!(ab.legs, vec![ONCE_LEG]);
}

/// CR 602.5b, 602.5d: combining `sorcery: true` and `once_each_turn: true`
/// keeps `sorcery` set alongside the `ONCE_PER_TURN` leg.
#[test]
fn once_each_turn_sorcery_ability_keeps_sorcery() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: generic_one_cost(),
            limits: Limits {
                any_player: false,
                sorcery: true,
                once_each_turn: true,
                cond: None,
                ..Limits::default()
            },
            body: gain_life_body(),
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    let ab = &row.abilities[0];
    assert!(ab.sorcery);
    assert_eq!(ab.legs, vec![ONCE_LEG]);
}

/// CR 602.5b, 605.1a: a mana ability with `once_each_turn: true` stays a mana
/// ability and receives the `ONCE_PER_TURN` leg.
#[test]
fn once_each_turn_mana_ability_gets_leg() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits {
                any_player: false,
                sorcery: false,
                once_each_turn: true,
                cond: None,
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::AddMana(vec![(Mana::G, 1)])],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    let ab = &row.abilities[0];
    assert!(ab.mana);
    assert!(ab.tap);
    assert!(!ab.sorcery);
    assert_eq!(ab.legs, vec![ONCE_LEG]);
}

/// CR 602.5b, 118.3: `ONCE_PER_TURN` appends after any non-mana cost legs.
#[test]
fn once_each_turn_appends_after_cost_legs() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::PayLife(Value::Fixed(2))],
            },
            limits: Limits {
                any_player: false,
                sorcery: false,
                once_each_turn: true,
                cond: None,
                ..Limits::default()
            },
            body: gain_life_body(),
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    assert_eq!(
        row.abilities[0].legs,
        vec![
            Leg {
                kind: leg::LIFE,
                n: 2,
                filter: ProgFilter::ANY,
            },
            ONCE_LEG,
        ]
    );
}

/// CR 602.5b, 605.1a: a split colour-choice mana ability with
/// `once_each_turn: true` assigns the same shared `ONCE_PER_TURN` key (> 1) to
/// every split colour row so activating one colour blocks every other colour
/// for the rest of the turn.
#[test]
fn split_mana_once_each_turn_shares_one_key_across_rows() {
    let card = Card {
        types: vec![CardType::Artifact, CardType::Creature],
        abilities: vec![Ability::Activated {
            cost: generic_one_cost(),
            limits: Limits {
                once_each_turn: true,
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::AddManaChoice {
                    colours: vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G],
                    amount: 1,
                    identity: false,
                }],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 5);
    let keys: Vec<u16> = row
        .abilities
        .iter()
        .map(|a| {
            a.legs
                .iter()
                .find(|l| l.kind == leg::ONCE_PER_TURN)
                .expect("ONCE_PER_TURN leg")
                .n
        })
        .collect();
    assert!(
        keys[0] > 1 && keys.iter().all(|&k| k == keys[0]),
        "split ONCE_PER_TURN rows must share one key > 1, got {keys:?}"
    );
}
