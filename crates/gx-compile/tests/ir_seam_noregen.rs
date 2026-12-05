//! Seam NOREGEN (#2146): `Effect::DestroyNoRegen`, "destroy ... it can't be
//! regenerated" (CR 701.8, 701.19c), is reachable and never compiles to a
//! routine that drops the destroy. Until its lane builds it, it refuses by
//! name; once built, it must compile to a destroy op (`DESTROY` or the op
//! its lane adds that skips the regeneration shield). A compile arm stubbed
//! to nothing (`{}`) compiles to no destroy op and fails here.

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
    }
}

#[test]
fn destroy_no_regen_refuses_or_destroys() {
    match compiled(&body()) {
        Err(e) if e.ends_with(" not built") => {
            assert_eq!(e, "engine:destroy no regen not built");
        }
        Err(e) => panic!("refused for another reason: {e}"),
        Ok(ops) => assert!(
            ops.lines().any(|l| l.starts_with("DESTROY")),
            "a can't-be-regenerated destroy compiles to no destroy op:\n{ops}"
        ),
    }
}
