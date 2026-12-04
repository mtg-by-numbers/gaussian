//! Statics whose scope reads an input that moves, or that only the final
//! values of a walk decide (CR 611.3a, 613.11): "untapped creatures you
//! control", "your commander" and "creatures with power 3 or greater" all
//! reach a program filter the walk tests each refresh, so they compile. A
//! power or toughness compare in a part of a layer 1 to 7 stays refused: that
//! part's own layer reads it, and a dependency orders it (CR 613.8). All four
//! refused before: `engine:static filter tapped`, `commander` and `compare`.
//! Invented statics only (no card data).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{Op, row};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, ObjSet, Prop, Relation, Zone};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::{Cmp, Value};
use gx_prog::op::spec::chars_field as cf;

/// A battlefield set filtered by the words of `all`.
fn set(all: impl IntoIterator<Item = Filter>) -> Scope {
    Scope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(all.into_iter().collect()),
    })
}

fn pump() -> Change {
    Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    }
}

fn rule() -> Change {
    Change::Rule(Box::new(Rule::CantUntap))
}

/// "Creatures with power 3 or greater don't untap": a rules-layer part's
/// scope may compare power, since the rules layer applies after every other
/// continuous effect and reads the final values (CR 613.11).
#[test]
fn a_rules_part_may_compare_final_power() {
    let s = StaticAbility {
        scope: set([
            Filter::Type(CardType::Creature),
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(3)),
        ]),
        changes: vec![rule()],
        cond: None,
    };
    let r = row(&s, &Subtypes::default(), &mut Vec::new()).expect("compiles");
    assert_eq!(r.parts.len(), 1);
    assert_eq!(r.parts[0].op, Op::Rule(gx_compile::rule::CANT_UNTAP));
    let pf = r.parts[0].scope.prog.expect("a program filter");
    assert_ne!(pf.chars_reads & cf::CHARS_PT, 0, "the scope reads power");
}

/// CR 613.8: a layer-7c pump whose scope compares power keeps refusing,
/// because the pump itself writes the value its scope reads.
#[test]
fn a_layer_7c_pump_scoped_by_power_still_refuses() {
    let s = StaticAbility {
        scope: set([
            Filter::Type(CardType::Creature),
            Filter::Compare(Prop::Power, Cmp::Ge, Value::Fixed(3)),
        ]),
        changes: vec![pump()],
        cond: None,
    };
    let e = row(&s, &Subtypes::default(), &mut Vec::new()).expect_err("refused");
    assert_eq!(e, "engine:static filter compare");
}

/// CR 613.11: one rules part beside a layer part is the layer part's static
/// too, so the compare refuses.
#[test]
fn a_rules_part_beside_a_pump_refuses_the_compare() {
    let s = StaticAbility {
        scope: set([
            Filter::Type(CardType::Creature),
            Filter::Compare(Prop::Toughness, Cmp::Le, Value::Fixed(1)),
        ]),
        changes: vec![rule(), pump()],
        cond: None,
    };
    let e = row(&s, &Subtypes::default(), &mut Vec::new()).expect_err("refused");
    assert_eq!(e, "engine:static filter compare");
}

/// CR 611.3a, 110.5: "untapped creatures you control" is a program filter
/// whose clause wants the tapped status bit clear; `chars` walks a slot whose
/// status alone moved while such a filter is live.
#[test]
fn untapped_creatures_you_control_is_a_program_scope() {
    let s = StaticAbility {
        scope: set([
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::Tapped)),
            Filter::Controller(Relation::You),
        ]),
        changes: vec![pump()],
        cond: None,
    };
    let r = row(&s, &Subtypes::default(), &mut Vec::new()).expect("compiles");
    let pf = r.parts[0].scope.prog.expect("a program filter");
    assert_ne!(pf.self_reads & gx_prog::op::spec::facet::TAPPED, 0);
}

/// CR 611.3a, 903.3: "commander creatures you control" is a program filter
/// whose atom reads the slot's commander marker, which never moves without a
/// walk.
#[test]
fn commander_creatures_you_control_is_a_program_scope() {
    let s = StaticAbility {
        scope: set([
            Filter::Type(CardType::Creature),
            Filter::Commander,
            Filter::Controller(Relation::You),
        ]),
        changes: vec![pump()],
        cond: None,
    };
    let r = row(&s, &Subtypes::default(), &mut Vec::new()).expect("compiles");
    let pf = r.parts[0].scope.prog.expect("a program filter");
    assert!(pf.reads_commander());
}
