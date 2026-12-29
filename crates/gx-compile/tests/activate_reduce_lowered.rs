//! The lowered reduction compiles: an `Ability::Activated` whose cost carries
//! `CostPart::ManaChange` with a count of permanents (built by
//! `gx_front::lower::activators`) compiles to one
//! `gx_prog::spell::leg::REDUCE_EACH` leg with `n` 1 in `gx_compile::layout`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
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

/// CR 601.2f, 118.7: the part the front lowers compiles to one leg, after the
/// mana and `{T}` parts.
#[test]
fn the_lowered_reduction_compiles_to_one_leg() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(ManaCost {
                        pips: [0, 1, 0, 0, 0, 0],
                        generic: 5,
                        ..ManaCost::default()
                    }),
                    CostPart::Tap,
                    less_for_each(vec![
                        Filter::Type(CardType::Artifact),
                        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
                    ]),
                ],
            },
            limits: Limits::default(),
            body: body(),
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("compiles");
    let ab = &row.abilities[0];
    assert_eq!(ab.legs.len(), 1);
    assert_eq!(ab.legs[0].kind, leg::REDUCE_EACH);
    assert_eq!(ab.legs[0].n, 1);
    assert_eq!(ab.cost[gx_prog::spell::GENERIC], 5);
}

/// CR 601.2f, 118.7, 205.3: a per-subtype reduction lowers to one `REDUCE_EACH`
/// leg whose filter carries the subtype atom and reads subtypes.
#[test]
fn a_subtype_reduce_each_compiles_to_one_leg() {
    let subtypes = Subtypes::default();
    let card = Card {
        types: vec![CardType::Land],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(ManaCost {
                        generic: 5,
                        ..ManaCost::default()
                    }),
                    CostPart::Tap,
                    less_for_each(vec![Filter::Subtype("Vampire".to_owned())]),
                ],
            },
            limits: Limits::default(),
            body: body(),
        }],
        ..Card::default()
    };
    let row = compile(&card, &subtypes).expect("compiles");
    let ab = &row.abilities[0];
    assert_eq!(ab.legs.len(), 1);
    assert_eq!(ab.legs[0].kind, leg::REDUCE_EACH);
    assert_eq!(ab.legs[0].n, 1);
    assert_eq!(ab.cost[gx_prog::spell::GENERIC], 5);
    assert_eq!(ab.legs[0].filter.atoms_n, 1);
    assert_eq!(
        ab.legs[0].filter.atoms[0].kind,
        gx_prog::filter::atom::SUBTYPE
    );
    assert_eq!(
        ab.legs[0].filter.atoms[0].value,
        i16::try_from(subtypes.lookup("Vampire")).unwrap()
    );
    assert_ne!(subtypes.lookup("Vampire"), 0);
}
