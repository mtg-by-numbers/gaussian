//! Edge forms of a battlefield set's filter in the static compiler (CR 611.3a,
//! 613.6): an empty any-of and contradictory controllers refuse, never
//! compiling to a match-everything scope; a repeated equal type is accepted.
//! Invented filters only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

fn lord(filter: Filter) -> Result<StaticRow, String> {
    let pump = Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    };
    row(
        &StaticAbility {
            scope: Scope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            }),
            changes: vec![pump],
            cond: None,
        },
        &Subtypes::default(),
        &mut Vec::new(),
    )
}

#[test]
fn an_empty_any_of_refuses() {
    let e = lord(Filter::AnyOf(vec![]));
    assert_eq!(e.expect_err("refused"), "engine:static filter empty any of");
}

#[test]
fn contradictory_controllers_refuse() {
    let f = Filter::AllOf(vec![
        Filter::Controller(Relation::You),
        Filter::Controller(Relation::Opponent),
    ]);
    assert_eq!(
        lord(f).expect_err("refused"),
        "engine:static filter contradictory controllers"
    );
}

#[test]
fn a_repeated_controller_is_accepted() {
    let f = Filter::AllOf(vec![
        Filter::Controller(Relation::You),
        Filter::Controller(Relation::You),
    ]);
    assert!(lord(f).is_ok());
}

#[test]
fn a_repeated_equal_type_compiles_to_one_bit() {
    let f = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Type(CardType::Creature),
    ]);
    let r = lord(f).expect("accepted");
    assert_eq!(r.parts[0].scope.types_any, types::CREATURE);
}

/// `conjunct` still refuses "two types"; the set then goes to the program
/// filter, which tests both types, so no match-everything scope results.
#[test]
fn two_different_types_use_the_program_filter() {
    let f = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Type(CardType::Land),
    ]);
    let sc = lord(f).expect("program scope").parts[0].scope;
    assert_eq!(sc.types_any, 0);
    assert!(sc.prog.is_some());
}

/// CR 726.5: `StaticCond::Monarch` compiles to `cond::MONARCH` (1), `None` to
/// `cond::NONE` (0), and `StaticAbility`'s `Ord` and `Hash` distinguish them.
#[test]
fn monarch_static_cond_compiles_and_keys() {
    let pump = Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    };
    let plain = StaticAbility {
        scope: Scope::This,
        changes: vec![pump.clone()],
        cond: None,
    };
    let monarch = StaticAbility {
        scope: Scope::This,
        changes: vec![pump],
        cond: Some(StaticCond::Monarch),
    };
    assert_ne!(plain, monarch);
    assert!(plain < monarch);
    let r_plain = row(&plain, &Subtypes::default(), &mut Vec::new()).expect("plain");
    let r_monarch = row(&monarch, &Subtypes::default(), &mut Vec::new()).expect("monarch");
    assert_eq!(r_plain.cond, cond::NONE);
    assert_eq!(r_monarch.cond, cond::MONARCH);
    assert!(!r_plain.ascend && !r_monarch.ascend);
}

/// CR 702.131b: `StaticCond::TenPermanents` with an empty change list compiles
/// to `cond::TEN_PERMANENTS` (2) with `ascend: true`, and `layout::compile`
/// records `row.ascend`.
#[test]
fn ten_permanents_static_cond_compiles_as_ascend() {
    use gx_compile::layout::compile;
    use gx_ir::ability::Ability;
    use gx_ir::card::Card;

    let ascend = StaticAbility {
        scope: Scope::This,
        changes: vec![],
        cond: Some(StaticCond::TenPermanents),
    };
    let monarch = StaticAbility {
        scope: Scope::This,
        changes: vec![],
        cond: Some(StaticCond::Monarch),
    };
    assert!(monarch < ascend);
    let r = row(&ascend, &Subtypes::default(), &mut Vec::new()).expect("ascend static");
    assert!(r.parts.is_empty());
    assert_eq!(r.cond, cond::TEN_PERMANENTS);
    assert!(r.ascend);

    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Static(ascend)],
        ..Card::default()
    };
    let compiled = compile(&card, &Subtypes::default()).expect("compile ascend card");
    assert!(compiled.ascend);
    assert_eq!(compiled.statics.len(), 1);
    assert_eq!(compiled.statics[0].cond, cond::TEN_PERMANENTS);
    assert!(compiled.statics[0].ascend);
}
