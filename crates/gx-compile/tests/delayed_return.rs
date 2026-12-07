//! `Effect::ReturnAtNextEndStep` compiles onto the delayed-record machinery
//! (CR 603.7, 603.7a, 610.3): the exile it reads writes `LINK` and a `DELAY`
//! of the engine's return routine at the next end step, and a return that
//! reads anything else refuses by name. Hand-built IR.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_prog::op::Opcode;

fn exile(o: ObjRef) -> Effect {
    Effect::Move(ObjSet::One(o), Destination::Exile)
}

fn back(set: ObjSet, under_owner: bool) -> Effect {
    Effect::ReturnAtNextEndStep { set, under_owner }
}

fn compiled(effects: Vec<Effect>) -> Result<Vec<u8>, String> {
    let body = Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).map(|c| c.ops.iter().map(|o| o.opcode).collect())
}

/// CR 603.7a, 610.3: the exile, then a delayed record naming it.
#[test]
fn the_exile_makes_one_delayed_record() {
    let ops = compiled(vec![exile(ObjRef::Target(0)), back(ObjSet::Moved(0), true)])
        .expect("the pair compiles");
    let count = |x: Opcode| ops.iter().filter(|&&o| o == x as u8).count();
    assert_eq!(count(Opcode::Exile), 1);
    assert_eq!(count(Opcode::Link), 1);
    assert_eq!(count(Opcode::Delay), 1);
}

/// CR 400.7: nothing the return names is guessed: a return with no exile of
/// its own before it, one of the source, or one not under the owner refuses.
#[test]
fn a_return_of_anything_else_refuses() {
    let why = "compile:return at next end step";
    let lone = compiled(vec![back(ObjSet::Moved(0), true)]);
    assert_eq!(lone, Err(why.to_owned()));
    let this = compiled(vec![
        exile(ObjRef::Target(0)),
        back(ObjSet::One(ObjRef::Source), true),
    ]);
    assert_eq!(this, Err(why.to_owned()));
    let theirs = compiled(vec![
        exile(ObjRef::Target(0)),
        back(ObjSet::Moved(0), false),
    ]);
    assert_eq!(theirs, Err(why.to_owned()));
}
