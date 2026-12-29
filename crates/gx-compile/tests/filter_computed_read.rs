//! A filter that compares with a value read from the game once per scan
//! (CR 601.2c, 602.2b, 603.3d, 608.2b, 509.1b): a count, a property of the
//! source, the greatest value over a battlefield set, the controller's life
//! total, the total over the trigger's event group. Each is a stored operand;
//! a sum with a constant folds the constant into the atom; every other shape,
//! and every site that does not fill operands, still refuses
//! `engine:filter number`. Invented filters only (no card data).

gx_alloc::install!();

use gx_compile::count::REL_YOU;
use gx_compile::filter::{Site, Subtypes, compile, compile_with, fills};
use gx_ir::arith::Expr;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Prop, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::operand::kind;
use gx_prog::filter::{Filter as Compiled, atom, cmp, needs};

const NUMBER: &str = "engine:filter number";

fn creature_with(p: Prop, c: Cmp, v: Value) -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Compare(p, c, v),
    ])
}

fn expr(e: Expr) -> Value {
    Value::Expr(Box::new(e))
}

fn lands_you_control() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Controller(gx_ir::filter::Relation::You),
        ]),
    }
}

fn at_target(v: Value) -> Result<Compiled, String> {
    compile_with(
        &creature_with(Prop::Power, Cmp::Le, v),
        Site::SpellTarget,
        &Subtypes::default(),
        fills::TARGET,
    )
}

fn ok(v: Value) -> Compiled {
    at_target(v).expect("compiles")
}

fn refused(v: Value) -> String {
    at_target(v).expect_err("refused")
}

/// The one residual atom: its kind, comparison and constant.
fn atom_of(f: &Compiled) -> (u8, u8, i16) {
    assert_eq!(f.atoms_n, 1, "one atom");
    let a = f.atoms[0];
    (a.kind, a.cmp, a.value)
}

/// CR 107.1a: a count is a `COUNT` operand packed as the walk packs it.
#[test]
fn a_count_is_a_count_operand() {
    let v = Value::Count(Box::new(lands_you_control()));
    let want = gx_compile::count::arg(&v, &Subtypes::default()).expect("packs");
    let f = ok(v);
    assert_eq!(atom_of(&f), (atom::POWER, cmp::LE | cmp::OPND0, 0));
    assert_eq!(f.ops_n, 1);
    let o = f.ops[0];
    assert_eq!((o.kind, o.arg), (kind::COUNT, want));
    assert!(want & REL_YOU != 0);
    assert!(f.needs & needs::OPERANDS != 0 && f.needs & needs::X == 0);
}

/// CR 113.7a: the source's characteristic is a `PROP_OF` operand of
/// reference 0, for each of power, toughness and mana value.
#[test]
fn a_property_of_the_source_is_a_prop_of_operand() {
    for (p, a) in [
        (Prop::Power, atom::POWER),
        (Prop::Toughness, atom::TOUGHNESS),
        (Prop::ManaValue, atom::MANA_VALUE),
    ] {
        let f = ok(expr(Expr::Of(p, ObjRef::Source)));
        let o = f.ops[0];
        assert_eq!((o.kind, o.prop, o.reg, o.arg), (kind::PROP_OF, a, 0, 0));
    }
}

/// CR 115.3, 601.2c: an earlier target's characteristic is a `PROP_OF` operand of reference `1 + place`, for a
/// target alone: elsewhere no earlier target is known.
#[test]
fn a_property_of_an_earlier_target_is_read_by_a_target_alone() {
    let of = || expr(Expr::Of(Prop::Power, ObjRef::Target(1)));
    let o = ok(of()).ops[0];
    assert_eq!((o.kind, o.prop, o.reg), (kind::PROP_OF, atom::POWER, 2));
    assert_eq!(o.of_target(), Some(1));
    let f = creature_with(Prop::Power, Cmp::Le, of());
    for (site, fills) in [(Site::Other, fills::ROUTINE), (Site::Cost, fills::COST)] {
        assert!(compile_with(&f, site, &Subtypes::default(), fills).is_err());
    }
}

/// CR 608.2f: the greatest value over a battlefield set is a `MOST` operand
/// whose set is packed as a count's.
#[test]
fn the_greatest_value_is_a_most_operand() {
    let set = lands_you_control();
    let want = gx_compile::count::arg(&Value::Count(Box::new(set.clone())), &Subtypes::default())
        .expect("packs");
    let f = ok(expr(Expr::Most(Prop::ManaValue, set)));
    let o = f.ops[0];
    assert_eq!(
        (o.kind, o.prop, o.arg),
        (kind::MOST, atom::MANA_VALUE, want)
    );
}

/// CR 119.1: "your life total" is a `LIFE` operand of argument 0.
#[test]
fn a_life_total_is_a_life_operand() {
    let f = ok(expr(Expr::Life(PlayerRef::You)));
    let o = f.ops[0];
    assert_eq!((o.kind, o.arg), (kind::LIFE, 0));
}

/// "N plus a read" folds N into the atom's constant, either order.
#[test]
fn a_constant_added_to_a_read_folds_into_the_atom() {
    let count = Value::Count(Box::new(lands_you_control()));
    for v in [
        expr(Expr::Add(Value::Fixed(2), count.clone())),
        expr(Expr::Add(count.clone(), Value::Fixed(2))),
    ] {
        let f = ok(v);
        assert_eq!(atom_of(&f), (atom::POWER, cmp::LE | cmp::OPND0, 2));
        assert_eq!(f.ops[0].kind, kind::COUNT);
    }
    let f = ok(expr(Expr::Add(
        Value::Fixed(-1),
        expr(Expr::Of(Prop::Power, ObjRef::Source)),
    )));
    assert_eq!(atom_of(&f), (atom::POWER, cmp::LE | cmp::OPND0, -1));
    assert_eq!(f.ops[0].kind, kind::PROP_OF);
}

/// Two different reads take operand slots 0 and 1; one read twice shares its slot.
#[test]
fn two_reads_take_two_slots() {
    let count = Value::Count(Box::new(lands_you_control()));
    let life = expr(Expr::Life(PlayerRef::You));
    let f = compile_with(
        &Filter::AllOf(vec![
            Filter::Compare(Prop::Power, Cmp::Le, count.clone()),
            Filter::Compare(Prop::Toughness, Cmp::Le, life),
            Filter::Compare(Prop::ManaValue, Cmp::Le, count),
        ]),
        Site::SpellTarget,
        &Subtypes::default(),
        fills::TARGET,
    )
    .expect("compiles");
    assert_eq!(f.ops_n, 2);
    assert_eq!((f.ops[0].kind, f.ops[1].kind), (kind::COUNT, kind::LIFE));
}

/// CR 509.1b: a blocking restriction fills operands too.
#[test]
fn a_blocking_restriction_reads_the_source() {
    let f = compile_with(
        &creature_with(
            Prop::Power,
            Cmp::Gt,
            expr(Expr::Of(Prop::Power, ObjRef::Source)),
        ),
        Site::Combat,
        &Subtypes::default(),
        fills::COMBAT,
    )
    .expect("compiles");
    assert_eq!(f.ops[0].kind, kind::PROP_OF);
    assert_eq!(atom_of(&f).1, cmp::GT | cmp::OPND0);
}

/// A site that does not fill operands keeps refusing: a plain `compile`, a
/// cost leg's filter, a routine op's (its registers are another lane's).
#[test]
fn a_site_that_fills_nothing_refuses() {
    let v = Value::Count(Box::new(lands_you_control()));
    let f = creature_with(Prop::Power, Cmp::Le, v);
    let st = Subtypes::default();
    for site in [Site::SpellTarget, Site::Other, Site::Combat, Site::Static] {
        assert_eq!(compile(&f, site, &st).expect_err("no"), NUMBER, "{site:?}");
    }
    assert_eq!(
        compile_with(&f, Site::Cost, &st, fills::COST).expect_err("no"),
        NUMBER
    );
    assert_eq!(
        compile_with(&f, Site::Routine, &st, fills::ROUTINE).expect_err("no"),
        NUMBER
    );
}

/// Every shape not built keeps its refusal, one test line per shape.
#[test]
fn every_other_shape_refuses() {
    let count = || Value::Count(Box::new(lands_you_control()));
    let graveyard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: None,
        filter: Filter::Type(CardType::Land),
    };
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(gx_ir::filter::PlayerSet::One(PlayerRef::You)),
        filter: Filter::Card,
    };
    for (name, v) in [
        // A count of a set the walk cannot pack.
        (
            "count of the event group",
            Value::Count(Box::new(ObjSet::EventGroup)),
        ),
        // The greatest value over a graveyard or a hand, a union (not the battlefield).
        (
            "most over a graveyard",
            expr(Expr::Most(Prop::Power, graveyard)),
        ),
        ("most over a hand", expr(Expr::Most(Prop::Power, hand))),
        (
            "most over a set the walk cannot pack",
            expr(Expr::Most(Prop::Power, ObjSet::EventGroup)),
        ),
        // A property of another reference.
        (
            "the host's power",
            expr(Expr::Of(Prop::Power, ObjRef::AttachedToSource)),
        ),
        // A life total of another player.
        ("an opponent's life", expr(Expr::Life(PlayerRef::Target(0)))),
        (
            "the event subject's life",
            expr(Expr::Life(PlayerRef::EventSubject)),
        ),
        // A total over the event group at a site with no event (a spell's target).
        (
            "the event group's total at a spell",
            expr(Expr::Sum(Prop::Power, ObjSet::EventGroup)),
        ),
        // A total over any other set.
        (
            "sum over a zone",
            expr(Expr::Sum(Prop::Power, lands_you_control())),
        ),
        // Arithmetic other than adding a constant.
        ("a product", expr(Expr::Mul(Value::Fixed(2), count()))),
        ("a difference", expr(Expr::Sub(count(), Value::Fixed(1)))),
        (
            "a sum of two reads",
            expr(Expr::Add(count(), expr(Expr::Life(PlayerRef::You)))),
        ),
        (
            "two constants",
            expr(Expr::Add(Value::Fixed(1), Value::Fixed(2))),
        ),
        (
            "a player count",
            expr(Expr::Players(gx_ir::filter::PlayerSet::All)),
        ),
        ("the event amount", expr(Expr::EventAmount)),
        // Other value kinds.
        ("a bound value", Value::Bound(0)),
        ("kicks", Value::Kicks),
        ("a share", Value::Share(0)),
    ] {
        assert_eq!(refused(v), NUMBER, "{name}");
    }
}

/// A folded constant outside the atom's range refuses by name.
#[test]
fn a_folded_constant_out_of_range_refuses() {
    let count = Value::Count(Box::new(lands_you_control()));
    assert_eq!(
        refused(expr(Expr::Add(Value::Fixed(70_000), count))),
        "compile:filter constant"
    );
}

/// CR 603.2c, 608.2h: at a trigger's target the total over the event group is a
/// `SUM_GROUP` operand of the property, the group read from the stack object;
/// no other site stores one, and a total of a colour count has no atom.
#[test]
fn a_trigger_target_reads_the_event_groups_total() {
    let at = |p: Prop, site: Site| {
        compile_with(
            &creature_with(Prop::ManaValue, Cmp::Le, expr(Expr::Sum(p, ObjSet::EventGroup))),
            site,
            &Subtypes::default(),
            fills::TARGET,
        )
    };
    let f = at(Prop::Power, Site::TriggerTarget).expect("compiles");
    assert_eq!(atom_of(&f), (atom::MANA_VALUE, cmp::LE | cmp::OPND0, 0));
    assert_eq!((f.ops_n, f.ops[0].kind, f.ops[0].prop), (1, kind::SUM_GROUP, atom::POWER));
    assert!(f.reads_group_sum() && f.needs & needs::OPERANDS != 0);
    let t = at(Prop::ManaValue, Site::TriggerTarget).expect("compiles");
    assert_eq!(t.ops[0].prop, atom::MANA_VALUE);
    assert_eq!(at(Prop::Power, Site::Other).expect_err("refused"), NUMBER);
    assert_eq!(at(Prop::Power, Site::SpellTarget).expect_err("refused"), NUMBER);
    assert_eq!(
        at(Prop::ColorCount, Site::TriggerTarget).expect_err("refused"),
        "engine:colour count filter"
    );
}
