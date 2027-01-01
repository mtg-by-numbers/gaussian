//! "The objects can't block objects that pass the filter" (CR 509.1b), the
//! mirror of "can't be blocked by", compiles to the same combat check read
//! from the attacker's side: the printed filter is the attacker side and the
//! static's own subject is the `by`. The source itself is a `by` of the
//! source atom, the object it is attached to a `by` of the attached atom, and
//! a battlefield set its own filter (which may read the source's power as
//! blockers are declared). An attacker side of the source is a `SelfOnly`
//! check with no `who`; any other attacker side is an `AllCreatures` check
//! whose `who` reads only the attacker. An attacker side reading the source
//! refuses `engine:cant block who`, another subject `engine:cant block
//! scope`, a game-state condition `engine:blocked by condition` and an
//! effect `engine:cant block by effect`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_front::ir::change::Change;
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Prop, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope as IrScope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value};
use gx_prog::combat::{Check, Kind, Scope};
use gx_prog::filter::{atom, cmp};

fn row(scope: IrScope, what: Filter, cond: Option<StaticCond>) -> Result<Vec<Check>, String> {
    let s = StaticAbility {
        scope,
        changes: vec![Change::Rule(Box::new(Rule::CantBlockMatching(what)))],
        cond,
    };
    let mut combat = Vec::new();
    gx_compile::statics::row(&s, &Subtypes::default(), &mut combat)?;
    Ok(combat)
}

/// The `(kind, cmp, value)` atoms of a compiled filter.
fn atoms(f: &gx_prog::filter::Filter) -> Vec<(u8, u8, i16)> {
    f.atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .map(|a| (a.kind, a.cmp, a.value))
        .collect()
}

/// "Can block only creatures with flying": can't block creatures without it.
fn without_flying() -> Filter {
    Filter::Not(Box::new(Filter::Keyword(Keyword::Flying)))
}

fn creatures(filter: Filter) -> IrScope {
    IrScope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    })
}

#[test]
fn the_source_as_blocker_is_the_source_atom_over_every_attacker() {
    let c = row(IrScope::This, without_flying(), None).expect("compiles");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].kind, Kind::CantBeBlockedBy);
    assert_eq!(c[0].scope, Scope::AllCreatures);
    assert!(!c[0].who.is_any(), "who is the attackers it can't block");
    assert_eq!(atoms(&c[0].by), vec![(atom::SOURCE, cmp::EQ, 1)]);
}

#[test]
fn the_attached_object_as_blocker_is_the_attached_atom() {
    let c = row(IrScope::Attached, without_flying(), None).expect("compiles");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].scope, Scope::AllCreatures);
    assert_eq!(atoms(&c[0].by), vec![(atom::ATTACHED, cmp::EQ, 1)]);
}

#[test]
fn a_set_that_cant_block_the_source_is_a_self_only_check() {
    // "Creatures with power less than this creature's power can't block it."
    let smaller = Filter::Compare(
        Prop::Power,
        Cmp::Lt,
        Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source))),
    );
    let c = row(creatures(smaller), Filter::SameObject(ObjRef::Source), None).expect("compiles");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].scope, Scope::SelfOnly);
    assert!(c[0].who.is_any(), "the scope names the only attacker");
    let by = atoms(&c[0].by);
    assert_eq!(by.len(), 1);
    assert_eq!(by[0].0, atom::POWER);
}

#[test]
fn an_attacker_side_is_compared_with_the_source() {
    let bigger = Filter::Compare(
        Prop::Power,
        Cmp::Gt,
        Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source))),
    );
    let c = row(IrScope::This, bigger, None).expect("compiles");
    assert_eq!(atoms(&c[0].who)[0].0, atom::POWER);
    // CR 611.2a: nothing says what another creature than the source is compared with.
    let hosts = Filter::Compare(
        Prop::Power,
        Cmp::Gt,
        Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::AttachedToSource))),
    );
    assert_eq!(
        row(IrScope::This, hosts, None).err().as_deref(),
        Some("engine:combat host number")
    );
}

#[test]
fn a_condition_refuses() {
    assert_eq!(
        row(IrScope::This, without_flying(), Some(StaticCond::Monarch))
            .err()
            .as_deref(),
        Some("engine:blocked by condition")
    );
}
