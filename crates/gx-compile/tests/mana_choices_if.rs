//! Splitting a conditional mana ability whose `then` and `otherwise` branches
//! offer the same colour choice with different amounts (CR 106.1, 605.1a).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};

fn cond_body(then_colours: Vec<Mana>, else_colours: Vec<Mana>) -> Body {
    let big = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(4)),
        ]),
    };
    Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::Compare(Value::Count(Box::new(big)), Cmp::Ge, Value::Fixed(1)),
            then: vec![Effect::AddManaChoice {
                colours: then_colours,
                amount: 2,
                identity: false,
            }],
            otherwise: vec![Effect::AddManaChoice {
                colours: else_colours,
                amount: 1,
                identity: false,
            }],
        }],
        ..Default::default()
    }
}

#[test]
fn matching_if_branch_mana_choices_split_and_compile() {
    let wubrg = vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];
    let body = cond_body(wubrg.clone(), wubrg);
    let split = routine::mana_choices(&body)
        .expect("matching branches split")
        .expect("five choices");
    assert_eq!(split.len(), 5);

    let card = Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Druid".into()],
        cost: None,
        pt: Some((2, 2)),
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body,
        }],
        paragraphs: Vec::new(),
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("conditional mana dork compiles");
    assert_eq!(row.abilities.len(), 5);
    assert!(row.abilities.iter().all(|a| a.adds.len() == 2));
}

#[test]
fn mismatched_or_sequential_two_mana_choices_still_refuse() {
    let mismatch = cond_body(vec![Mana::W, Mana::U], vec![Mana::R, Mana::G]);
    assert_eq!(
        routine::mana_choices(&mismatch).err().as_deref(),
        Some("engine:two mana choices")
    );

    let sequential = Body {
        targets: Vec::new(),
        effects: vec![
            Effect::AddManaChoice {
                colours: vec![Mana::W, Mana::U],
                amount: 1,
                identity: false,
            },
            Effect::AddManaChoice {
                colours: vec![Mana::W, Mana::U],
                amount: 1,
                identity: false,
            },
        ],
        ..Default::default()
    };
    assert_eq!(
        routine::mana_choices(&sequential).err().as_deref(),
        Some("engine:two mana choices")
    );
}
