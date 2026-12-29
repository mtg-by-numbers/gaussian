//! Compiling "this ability costs {1} less to activate for each other artifact
//! you control" (CR 601.2f, 118.7): the `gx_ir::cost::CostPart::ManaChange`
//! part becomes one `gx_prog::spell::leg::REDUCE_EACH` leg in
//! `gx_compile::layout`, carrying the per-object amount and the counted
//! filter, and the ability's mana part stays whole (the engine reduces it).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::leg;

fn body() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

/// "Other artifacts": every artifact except the source.
fn other_artifacts() -> Vec<Filter> {
    vec![
        Filter::Type(CardType::Artifact),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]
}

/// {1} less for each permanent the activator controls that is what `of` says.
fn less_for_each(of: Vec<Filter>) -> CostPart {
    let mut all = vec![Filter::Controller(Relation::You)];
    all.extend(of);
    CostPart::ManaChange {
        more: false,
        by: Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(all),
        })),
    }
}

fn cost() -> Cost {
    Cost {
        parts: vec![
            CostPart::Mana(ManaCost {
                pips: [0, 1, 0, 0, 0, 0],
                generic: 5,
                ..ManaCost::default()
            }),
            CostPart::Tap,
            less_for_each(other_artifacts()),
        ],
    }
}

/// CR 601.2f, 118.7: the reduction part compiles to one `REDUCE_EACH` leg
/// with the per-object amount, and the mana part is untouched.
#[test]
fn a_reduce_each_part_compiles_to_one_reduce_each_leg() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: cost(),
            limits: Limits::default(),
            body: body(),
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(row.abilities.len(), 1);
    let ab = &row.abilities[0];
    assert_eq!(ab.legs.len(), 1, "one leg, the reduction");
    assert_eq!(ab.legs[0].kind, leg::REDUCE_EACH);
    assert_eq!(ab.legs[0].n, 1);
    assert_ne!(
        ab.legs[0].filter,
        ProgFilter::ANY,
        "the counted filter compiles"
    );
    assert_eq!(ab.cost[gx_prog::spell::GENERIC], 5);
    assert_eq!(ab.cost[Colour::U as usize], 1);
}

/// A number the engine has no count for yet refuses by one name (CR 601.2f): a sum, a cost that goes up,
/// and the permanents of every player.
#[test]
fn another_number_refuses() {
    let two = Value::Fixed(2);
    let everyones = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Artifact),
    }));
    let CostPart::ManaChange { by: mine, .. } = less_for_each(other_artifacts()) else {
        unreachable!()
    };
    for (more, by) in [(false, two), (false, everyones), (true, mine)] {
        let mut cost = cost();
        cost.parts[2] = CostPart::ManaChange { more, by };
        let card = Card {
            types: vec![CardType::Artifact],
            abilities: vec![Ability::Activated {
                cost,
                limits: Limits::default(),
                body: body(),
            }],
            ..Card::default()
        };
        let why = compile(&card, &Subtypes::default()).err();
        assert_eq!(why.as_deref(), Some("engine:activation cost number"));
    }
}
