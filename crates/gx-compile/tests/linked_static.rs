//! A static of the cards exiled with its source (CR 607.2a, 611.3a, 613.4b,
//! 613.1d): `LinkedCreatureCard(n)` compiles to the `LINKED_CREATURE_CARD` code
//! with `n` as its argument, and the two linked changes to parts that name
//! their link; another scope refuses by name. Invented statics only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::{Op, StaticRow, cond, row};
use gx_ir::change::Change;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

fn compile(scope: Scope, c: Option<StaticCond>, changes: Vec<Change>) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope,
        changes,
        cond: c,
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

#[test]
fn the_condition_and_both_changes_keep_their_links() {
    let c = Some(StaticCond::LinkedCreatureCard(3));
    let changes = vec![Change::SetPtFromLinked(1), Change::AddTypesFromLinked(2)];
    let r = compile(Scope::This, c, changes).expect("compiles");
    assert_eq!((r.cond, r.arg), (cond::LINKED_CREATURE_CARD, (0, 3)));
    let ops: Vec<Op> = r.parts.iter().map(|p| p.op).collect();
    assert_eq!(ops, [Op::SetPtLinked(1), Op::AddTypesLinked(2)]);
}

#[test]
fn another_scope_refuses() {
    let got = compile(Scope::Attached, None, vec![Change::AddTypesFromLinked(0)]);
    assert_eq!(got.err().as_deref(), Some("engine:linked part scope"));
}
