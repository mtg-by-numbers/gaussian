//! The two host-controller monarch conditions compile to their codes, 12 and
//! 13, with no argument (CR 726, 611.3a). The codes match
//! `gx_view::ce::part::static_cond`; this crate has no `gx-view` edge, so the
//! table is asserted here by value.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::change::Change;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

fn compile_one(c: StaticCond) -> StaticRow {
    let s = StaticAbility {
        scope: Scope::Attached,
        changes: vec![Change::Rule(Box::new(Rule::CantUntap))],
        cond: Some(c),
    };
    row(&s, &Subtypes::default(), &mut Vec::new()).expect("the static compiles")
}

/// CR 726.2, 611.3a: "while the host's controller is the monarch" is code 12.
#[test]
fn host_controller_is_monarch_is_code_twelve() {
    let r = compile_one(StaticCond::HostControllerIsMonarch);
    assert_eq!(r.cond, cond::HOST_CONTROLLER_MONARCH);
    assert_eq!(r.cond, 12);
    assert_eq!(r.arg, (0, 0));
    assert_eq!(r.parts.len(), 1);
}

/// "Unless that player is the monarch" is code 13.
#[test]
fn host_controller_not_monarch_is_code_thirteen() {
    let r = compile_one(StaticCond::HostControllerNotMonarch);
    assert_eq!(r.cond, cond::HOST_CONTROLLER_NOT_MONARCH);
    assert_eq!(r.cond, 13);
    assert_eq!(r.arg, (0, 0));
}
