//! Compilation of battlefield entry grants (`gx_compile::enter`, CR 614.1c, 614.12):
//! `gx_ir::enter::Grant` compiles into `gx_prog::enter::Grant` records on
//! `Rows::grants`, refusing unsupported filters, amounts, or more than two
//! grants per face.

gx_alloc::install!();

use gx_compile::enter::{Rows, row};
use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_compile::routine::counter;
use gx_ir::effect::Counter;
use gx_ir::enter::{Entry, Grant as IrGrant};
use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::enter::{Grant, grant_flags};

fn compile_one(g: IrGrant, st: &Subtypes) -> Result<Grant, String> {
    let mut rows = Rows::default();
    let e = Entry {
        grants: vec![g],
        ..Entry::default()
    };
    row(&e, st, &mut rows)?;
    assert_eq!(rows.grants.len(), 1);
    Ok(rows.grants[0])
}

/// CR 614.1c, 614.12: subtype-per-subtype entry grant compiles to a scaling `Grant`.
#[test]
fn subtype_per_subtype_grant_compiles() {
    let st = Subtypes::default();
    // Matches the nested `AllOf([Permanent, AllOf([Subtype, Controller])])` shape
    // produced by `gx_front::lower::filter::set`.
    let g = IrGrant {
        who: Filter::AllOf(vec![
            Filter::Subtype("Seraph".into()),
            Filter::Controller(Relation::You),
        ]),
        counter: Counter::PlusOne,
        amount: Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Subtype("Seraph".into()),
                    Filter::Controller(Relation::You),
                ]),
            ]),
        })),
    };
    let compiled = compile_one(g, &st).expect("subtype-per-subtype grant compiles");
    let seraph = st.id("Seraph").expect("subtype id");
    assert_eq!(
        compiled,
        Grant {
            types_any: 0,
            subtype: seraph,
            counter: counter::PLUS_ONE,
            n: 1,
            per_types: 0,
            per_subtype: seraph,
            flags: 0,
        }
    );
    assert!(compiled.per());
}

/// CR 614.1c: fixed-amount grant with type and/or subtype compiles in any atom order.
#[test]
fn fixed_grant_compiles() {
    let st = Subtypes::default();
    let g = IrGrant {
        who: Filter::AllOf(vec![
            Filter::Controller(Relation::You),
            Filter::Subtype("Vanguard".into()),
            Filter::Type(CardType::Creature),
        ]),
        counter: Counter::MinusOne,
        amount: Value::Fixed(2),
    };
    let compiled = compile_one(g, &st).expect("fixed grant compiles");
    let vanguard = st.id("Vanguard").expect("subtype id");
    assert_eq!(
        compiled,
        Grant {
            types_any: types::CREATURE,
            subtype: vanguard,
            counter: counter::MINUS_ONE,
            n: 2,
            per_types: 0,
            per_subtype: 0,
            flags: 0,
        }
    );
    assert!(!compiled.per());
}

/// CR 614.1c, 607.2, 205.3m: "other creatures of the chosen type you control
/// enter with a +1/+1 counter" compiles to a grant that names no subtype and
/// reads its granter's chosen-type mark instead.
#[test]
fn chosen_type_grant_compiles() {
    let st = Subtypes::default();
    let g = IrGrant {
        who: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::ChosenType,
            Filter::Controller(Relation::You),
        ]),
        counter: Counter::PlusOne,
        amount: Value::Fixed(1),
    };
    let compiled = compile_one(g, &st).expect("a chosen-type grant compiles");
    assert_eq!(
        compiled,
        Grant {
            types_any: types::CREATURE,
            subtype: 0,
            counter: counter::PLUS_ONE,
            n: 1,
            per_types: 0,
            per_subtype: 0,
            flags: grant_flags::CHOSEN_TYPE,
        }
    );
    assert!(compiled.reads_chosen_type());
    assert!(!compiled.per());
}

/// A grant on the granter's chosen *colour* still refuses by name: the grant
/// record carries a creature type, and a colour is not one (CR 105.1, 607.2).
#[test]
fn chosen_colour_grant_refuses_by_name() {
    let st = Subtypes::default();
    let g = IrGrant {
        who: Filter::AllOf(vec![
            Filter::ChosenColour,
            Filter::Controller(Relation::You),
        ]),
        counter: Counter::PlusOne,
        amount: Value::Fixed(1),
    };
    assert_eq!(
        compile_one(g, &st).unwrap_err(),
        "engine:entry grant chosen"
    );
}

/// Unsupported grant shapes refuse `engine:entry grant`; >2 grants refuse `engine:entry grants`.
#[test]
fn unsupported_grants_and_over_cap_refuse() {
    let st = Subtypes::default();

    // `who` with `Opponent` controller refuses `engine:entry grant`.
    let opp = IrGrant {
        who: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
        ]),
        counter: Counter::PlusOne,
        amount: Value::Fixed(1),
    };
    assert_eq!(compile_one(opp, &st).unwrap_err(), "engine:entry grant");

    // Missing `Controller(You)` refuses `engine:entry grant`.
    let no_ctl = IrGrant {
        who: Filter::AllOf(vec![Filter::Type(CardType::Creature)]),
        counter: Counter::PlusOne,
        amount: Value::Fixed(1),
    };
    assert_eq!(compile_one(no_ctl, &st).unwrap_err(), "engine:entry grant");

    // `Count` with no type or subtype would look non-scaling (`!per()`), so refuses.
    let empty_per = IrGrant {
        who: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
        counter: Counter::PlusOne,
        amount: Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Permanent, Filter::Controller(Relation::You)]),
        })),
    };
    assert_eq!(
        compile_one(empty_per, &st).unwrap_err(),
        "engine:entry grant"
    );

    // Extra atom (`Filter::Token`) refuses `engine:entry grant`.
    let extra_atom = IrGrant {
        who: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            Filter::Token,
        ]),
        counter: Counter::PlusOne,
        amount: Value::Fixed(1),
    };
    assert_eq!(
        compile_one(extra_atom, &st).unwrap_err(),
        "engine:entry grant"
    );

    // More than two grants on one face refuses `engine:entry grants`.
    let base = IrGrant {
        who: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
        counter: Counter::PlusOne,
        amount: Value::Fixed(1),
    };
    let mut rows = Rows::default();
    let e = Entry {
        grants: vec![base.clone(), base.clone(), base],
        ..Entry::default()
    };
    assert_eq!(row(&e, &st, &mut rows).unwrap_err(), "engine:entry grants");
}
