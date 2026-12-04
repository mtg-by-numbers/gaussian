//! Statics that read combat status (CR 611.3a, 506.4): "this has first strike
//! as long as it's attacking" keeps its condition as code 10, and "attacking
//! creatures you control get +1/+0" keeps its scope as a program filter on the
//! attacking status bit. Both refused (`engine:static cond`,
//! `engine:static filter attacking`) before `gx-view` walked a slot whose
//! combat status alone moved. Invented statics only (no card data).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{cond, row};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_prog::filter::{sig, status};

fn pump() -> Change {
    Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(0),
    }
}

/// CR 611.3a, 506.4: "as long as it's attacking" is code 10, no argument.
#[test]
fn source_attacking_is_code_ten() {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![pump()],
        cond: Some(StaticCond::SourceAttacking),
    };
    let r = row(&s, &Subtypes::default(), &mut Vec::new()).expect("compiles");
    assert_eq!(r.cond, cond::SOURCE_ATTACKING);
    assert_eq!(r.cond, 10);
    assert_eq!(r.arg, (0, 0));
    assert_eq!(r.parts.len(), 1);
}

/// CR 611.3a, 506.4: "attacking creatures you control" is a program filter
/// whose clause wants the attacking status bit.
#[test]
fn attacking_creatures_you_control_is_a_program_scope() {
    let s = StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Attacking,
                Filter::Controller(Relation::You),
            ]),
        }),
        changes: vec![pump()],
        cond: None,
    };
    let r = row(&s, &Subtypes::default(), &mut Vec::new()).expect("compiles");
    let pf = r.parts[0].scope.prog.expect("a program filter");
    let bit = 1u128 << (sig::STATUS + status::ATTACKING);
    assert_eq!(pf.n, 1);
    assert_eq!(pf.clauses[0].mask & bit, bit);
    assert_eq!(pf.clauses[0].want & bit, bit);
}
