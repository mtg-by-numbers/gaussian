//! One cause, one refusal name for `gx_compile::mech::keyword` (CR 702.6a
//! equip, 702.67a fortify). Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{MAX_ABILITIES, Row};
use gx_compile::mech::keyword;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::filter::{CardType, Filter};
use gx_ir::keyword::Keyword;

fn artifact(subtype: &str) -> Card {
    Card {
        types: vec![CardType::Artifact],
        subtypes: vec![subtype.to_owned()],
        ..Card::default()
    }
}

/// CR 702.67a: fortify on a card that is no Fortification.
#[test]
fn fortify_on_a_non_fortification_refuses_fortify_variant() {
    let e = keyword(
        Keyword::Fortify(ManaCost::default()),
        &artifact("Equipment"),
        &mut Row::default(),
        &Subtypes::default(),
    );
    assert_eq!(e, Err("engine:fortify variant".to_owned()));
}

/// CR 702.6a: equip on a card that is no Equipment.
#[test]
fn equip_on_a_non_equipment_refuses_equip_variant() {
    let e = keyword(
        Keyword::Equip(ManaCost::default()),
        &artifact("Fortification"),
        &mut Row::default(),
        &Subtypes::default(),
    );
    assert_eq!(e, Err("engine:equip variant".to_owned()));
}

/// CR 702.6a: a face already full refuses with the shared count name.
#[test]
fn a_full_face_refuses_ability_count() {
    let mut row = Row::default();
    row.abilities.resize_with(MAX_ABILITIES, Default::default);
    let e = keyword(
        Keyword::Equip(ManaCost::default()),
        &artifact("Equipment"),
        &mut row,
        &Subtypes::default(),
    );
    assert_eq!(e, Err("engine:ability count".to_owned()));
}

fn equip_where(parts: Vec<CostPart>, limit: Filter) -> Keyword {
    Keyword::EquipWhere {
        cost: Cost { parts },
        target: Box::new(limit),
    }
}

fn row_of(k: Keyword) -> Result<Row, String> {
    let mut row = Row::default();
    keyword(k, &artifact("Equipment"), &mut row, &Subtypes::default())?;
    Ok(row)
}

/// CR 702.6a, 702.6c: a limit on the target is one more condition on the
/// target of the one ability row, which stays sorcery speed; the Equipment's
/// face is an Equipment all the same.
#[test]
fn an_equip_limit_is_a_condition_on_the_one_target() {
    let mana = CostPart::Mana(ManaCost {
        generic: 3,
        ..ManaCost::default()
    });
    let limited = row_of(equip_where(vec![mana.clone()], Filter::Subtype("Hero".into()))).unwrap();
    let anyone = row_of(equip_where(vec![mana], Filter::AllOf(vec![]))).unwrap();
    assert_eq!(limited.mech.attach, gx_compile::mech::attach::EQUIPMENT);
    let [l] = limited.abilities.as_slice() else {
        panic!("one ability row");
    };
    let [a] = anyone.abilities.as_slice() else {
        panic!("one ability row");
    };
    assert!(l.sorcery && l.targets.len() == 1 && l.legs.is_empty());
    assert_eq!(l.cost, a.cost, "the mana is the same");
    assert_ne!(l.targets[0].filter, a.targets[0].filter, "the limit is read");
}

/// CR 702.6a, 602.2b, 118.3: a cost with more than mana has a leg for each part.
#[test]
fn an_equip_cost_with_life_or_a_sacrifice_has_its_legs() {
    let life = row_of(equip_where(
        vec![CostPart::PayLife(gx_ir::value::Value::Fixed(3))],
        Filter::AllOf(vec![]),
    ))
    .unwrap();
    assert_eq!(life.abilities[0].legs.len(), 1);
    let sac = row_of(equip_where(
        vec![CostPart::Sacrifice {
            set: gx_ir::filter::ObjSet::Zone {
                zone: gx_ir::filter::Zone::Battlefield,
                filter: Filter::Type(CardType::Creature),
                players: None,
            },
            count: 1,
        }],
        Filter::AllOf(vec![]),
    ));
    assert!(sac.is_ok_and(|r| r.abilities[0].legs.len() == 1));
}

/// CR 702.6a: an `{X}` in the cost and a face that is no Equipment refuse by name.
#[test]
fn an_equip_variant_with_x_or_off_an_equipment_refuses() {
    let x = CostPart::Mana(ManaCost {
        x: 1,
        ..ManaCost::default()
    });
    assert_eq!(
        row_of(equip_where(vec![x], Filter::AllOf(vec![]))).err(),
        Some("engine:equip variant".to_owned())
    );
    let e = keyword(
        equip_where(vec![], Filter::AllOf(vec![])),
        &artifact("Fortification"),
        &mut Row::default(),
        &Subtypes::default(),
    );
    assert_eq!(e, Err("engine:equip variant".to_owned()));
}
