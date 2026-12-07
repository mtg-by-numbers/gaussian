//! Seam NOREGEN (#2146): `Effect::DestroyNoRegen`, "destroy ... it can't be
//! regenerated" (CR 701.8, 701.19c), is built (#2146): it compiles to
//! `DESTROY_NO_REGEN`, the destroy no regeneration shield replaces. A
//! compile arm stubbed to nothing (`{}`) compiles to no such op and fails
//! here.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_prog::op::disassemble;

/// The disassembled ops of `body`, or its refusal.
fn compiled(body: &Body) -> Result<String, String> {
    let c = compile(body, &Subtypes::default()).map_err(|e| e.to_string())?;
    let mut text = String::new();
    disassemble(&c.ops, &mut text).expect("the ops disassemble");
    Ok(text)
}

/// "Destroy target creature. It can't be regenerated."
fn body() -> Body {
    Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        }],
        effects: vec![Effect::DestroyNoRegen(ObjSet::One(ObjRef::Target(0)))],
        ..Default::default()
    }
}

#[test]
fn destroy_no_regen_compiles_to_its_op() {
    let ops = compiled(&body()).unwrap_or_else(|e| panic!("refused: {e}"));
    assert!(
        ops.lines().any(|l| l.starts_with("DESTROY_NO_REGEN ")),
        "a can't-be-regenerated destroy compiles to no DESTROY_NO_REGEN:\n{ops}"
    );
}
