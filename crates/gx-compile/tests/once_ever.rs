//! Compiling "activate only once" (CR 602.5b) into a
//! [`gx_prog::spell_legs::ONCE_EVER`] leg in `gx_compile::layout`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::Leg;
use gx_prog::spell_legs::ONCE_EVER;

fn card(limits: Limits) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Mana(ManaCost {
                    generic: 1,
                    ..ManaCost::default()
                })],
            },
            limits,
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// CR 602.5b: `once: true` compiles to exactly one `ONCE_EVER` leg.
#[test]
fn once_ability_compiles_with_leg() {
    let row = compile(
        &card(Limits {
            once: true,
            ..Limits::default()
        }),
        &Subtypes::default(),
    )
    .expect("compiles");
    let want = Leg {
        kind: ONCE_EVER,
        n: 1,
        filter: ProgFilter::ANY,
    };
    assert_eq!(row.abilities[0].legs, vec![want]);
}

/// Without `once` no `ONCE_EVER` leg is pushed.
#[test]
fn an_ability_without_once_has_no_leg() {
    let row = compile(&card(Limits::default()), &Subtypes::default()).expect("compiles");
    assert!(row.abilities[0].legs.is_empty());
}

/// CR 602.5b, 605.1a, 702.178a: a split mana choice with `once: true` assigns
/// the same shared `ONCE_EVER` key (> 1) to every split colour row so using
/// one colour exhausts the whole ability.
#[test]
fn split_mana_once_ever_shares_one_key_across_rows() {
    use gx_ir::effect::Mana;
    let c = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits {
                once: true,
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::AddManaChoice {
                    colours: vec![Mana::W, Mana::U],
                    amount: 1,
                    identity: false,
                }],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 2);
    let keys: Vec<u16> = row
        .abilities
        .iter()
        .map(|a| {
            a.legs
                .iter()
                .find(|l| l.kind == ONCE_EVER)
                .expect("ONCE_EVER leg")
                .n
        })
        .collect();
    assert!(keys[0] > 1 && keys[0] == keys[1], "keys={keys:?}");
}
