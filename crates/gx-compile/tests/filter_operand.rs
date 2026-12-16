//! Operands and "another target" at the filter compiler: every shape that
//! needs an operand slot or a relation atom still refuses with the string it
//! had before the record gained the slots (no card changes), and a routine's X
//! filter compiles to the words it always did. Invented filters only.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile, compile_x};
use gx_ir::arith::Expr;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, Prop, Zone};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{atom, cmp, needs};

fn creature_with(v: Value) -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Compare(Prop::Power, Cmp::Le, v),
    ])
}

fn refusal(f: &Filter, site: Site) -> String {
    compile(f, site, &Subtypes::default()).expect_err("refused")
}

const NUMBER: &str = "engine:filter number";

/// One shape per value kind: X at a spell target, a count, a source's power,
/// a life total, and a bound value all refuse as `engine:filter number`.
#[test]
fn every_value_kind_refuses_as_before() {
    let count = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Land),
    }));
    let source_power = Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::Source)));
    let life = Value::Expr(Box::new(Expr::Life(PlayerRef::You)));
    for site in [Site::SpellTarget, Site::Other, Site::Routine, Site::Cost] {
        for v in [
            &count,
            &source_power,
            &life,
            &Value::Bound(0),
            &Value::Kicks,
        ] {
            assert_eq!(refusal(&creature_with(v.clone()), site), NUMBER, "{v:?}");
        }
    }
    // X refuses where no X is announced, through `compile` and at the new sites.
    for site in [
        Site::SpellTarget,
        Site::Other,
        Site::Static,
        Site::Combat,
    ] {
        assert_eq!(refusal(&creature_with(Value::X), site), NUMBER, "{site:?}");
    }
    assert_eq!(
        refusal(&creature_with(Value::X), Site::TriggerSubject),
        NUMBER
    );
    // `compile_x` at a new site that has no announced X refuses too.
    assert_eq!(
        compile_x(&creature_with(Value::X), Site::Combat, &Subtypes::default()).expect_err("no"),
        NUMBER
    );
    // A cost leg reads the announced X (CR 107.3a, 602.2b).
    assert!(compile_x(&creature_with(Value::X), Site::Cost, &Subtypes::default()).is_ok());
}

/// "Another target" (CR 115.3) refuses as before, negated or not, at every site
/// that fills no earlier targets (a routine's `compile_x` does, CR 608.2b).
#[test]
fn another_target_refuses_as_before() {
    let same = Filter::SameObject(ObjRef::Target(0));
    let other = Filter::Not(Box::new(same.clone()));
    for site in [Site::SpellTarget, Site::Other, Site::Routine, Site::Combat] {
        for f in [&same, &other] {
            assert_eq!(refusal(f, site), "engine:filter same object site");
        }
    }
}

/// A routine's X filter (CR 107.3a) is the words it was: one `LE | OPND0` atom
/// with no operand stored.
#[test]
fn a_routine_x_filter_is_unchanged() {
    let f = compile_x(
        &creature_with(Value::X),
        Site::Routine,
        &Subtypes::default(),
    )
    .expect("compiles");
    assert_eq!((f.atoms_n, f.ops_n), (1, 0));
    let a = f.atoms[0];
    assert_eq!(
        (a.kind, a.cmp, a.value),
        (atom::POWER, cmp::LE | cmp::OPND0, 0)
    );
    assert!(f.reads_x() && f.needs & needs::OPERANDS == 0);
    let mut buf = [0u32; gx_prog::filter::MAX_WORDS];
    let n = f.encode(&mut buf);
    // Count word (no operand byte), clause, one atom: as on main.
    assert_eq!(buf[0] >> 24, 0);
    assert_eq!(n, 1 + 9 + 2);
}
