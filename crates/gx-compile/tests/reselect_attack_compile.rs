//! `Effect::ReselectAttack` (CR 508.7) compiles to one `RESELECT` op naming the
//! creature (M1Z-7). No card lowers to it yet: M1Z-8 lowers the first.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::ObjRef;
use gx_prog::op::{Opcode, disassemble};

fn ops(o: ObjRef) -> Vec<String> {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::ReselectAttack(o, false)],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("compiles");
    let mut text = String::new();
    disassemble(&c.ops, &mut text).expect("the routine disassembles");
    text.lines().map(|l| l.trim().to_owned()).collect()
}

/// The target creature is the operand: `RESELECT r0`.
#[test]
fn a_target_creature_is_the_operand() {
    let text = ops(ObjRef::Target(0));
    assert!(text[1..].iter().all(|l| l == "RET"), "{text:?}");
    assert_eq!(text[0], "RESELECT r0, #0");
    assert_eq!(Opcode::from_name("RESELECT"), Some(Opcode::Reselect));
}

/// The source itself is `ctx.self`.
#[test]
fn the_source_is_ctx_self() {
    assert_eq!(ops(ObjRef::Source)[0], "RESELECT ctx.self, #0");
}

/// An object the engine cannot name as an operand still refuses, never
/// dropping the clause.
#[test]
fn an_unnameable_object_still_refuses() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::ReselectAttack(ObjRef::SourceCard, false)],
        ..Default::default()
    };
    assert_eq!(
        compile(&body, &Subtypes::default()).err().as_deref(),
        Some("compile:source card as an object")
    );
}
