//! A filter that compares against the announced X (CR 107.3a, 601.2b):
//! "target creature with power X or less", "a card with mana value X or
//! less" in a search. The atom carries `cmp::X` and value 0, so the engine
//! reads the X through the filter context. Refused as `engine:filter number`
//! before. Invented filters only (no card data).

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile_x as compile};
use gx_ir::filter::{CardType, Filter, Prop};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{Candidate, FilterCx, X_UNANNOUNCED, atom, cmp, test};

fn creature_with(p: Prop, c: Cmp) -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Compare(p, c, Value::X),
    ])
}

/// CR 107.3a: power X or less is a `POWER` atom, `LE` flagged `X`, value 0.
#[test]
fn power_x_or_less_is_an_x_atom() {
    let f = compile(
        &creature_with(Prop::Power, Cmp::Le),
        Site::SpellTarget,
        &Subtypes::default(),
    )
    .expect("compiles");
    assert!(f.reads_x());
    let a = f.atoms[0];
    assert_eq!((a.kind, a.cmp, a.value), (atom::POWER, cmp::LE | cmp::X, 0));
}

/// The atom reads the context's X; unannounced, it holds (a castability
/// check before CR 601.2b); a negated compare inverts the code.
#[test]
fn the_atom_reads_the_context_x() {
    let f = compile(
        &Filter::Not(Box::new(Filter::Compare(
            Prop::ManaValue,
            Cmp::Gt,
            Value::X,
        ))),
        Site::Other,
        &Subtypes::default(),
    )
    .expect("compiles");
    let c = Candidate {
        mana_value: 3,
        ..Candidate::default()
    };
    let at = |x| {
        test(
            &f,
            &c,
            &FilterCx {
                x,
                ..FilterCx::default()
            },
        )
    };
    assert!(at(3) && at(5) && !at(2));
    assert!(at(X_UNANNOUNCED));
}

/// Where no X is announced (a static, a protection quality) the compare
/// still refuses.
#[test]
fn a_compare_against_x_elsewhere_refuses() {
    let e = gx_compile::filter::compile(
        &creature_with(Prop::ManaValue, Cmp::Le),
        Site::Other,
        &Subtypes::default(),
    )
    .expect_err("refused");
    assert_eq!(e, "engine:filter number");
}
