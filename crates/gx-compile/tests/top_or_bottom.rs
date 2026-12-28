//! Compiling "its owner puts it on the top or bottom of their library" (CR
//! 401.4, 400.3, 608.2d, 608.2b).
//!
//! One target: the owner's seat is read, one `CHOOSE_VALUE` of two options is
//! posed to that seat, then one of the two existing moves runs. A set refuses
//! by name. The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, Compiled};
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_prog::op::Opcode;

/// "Target creature."
fn creature() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn compile(s: ObjSet) -> Result<Compiled, String> {
    let b = Body {
        targets: vec![creature()],
        effects: vec![Effect::Move(s, Destination::LibraryTopOrBottom)],
        ..Default::default()
    };
    routine::compile(&b, &Subtypes::default())
}

fn codes(c: &Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

/// CR 401.4: the owner is read, then asked, then the card moves one way.
#[test]
fn one_target_reads_its_owner_asks_it_and_moves() {
    let c = compile(ObjSet::One(ObjRef::Target(0))).expect("one target compiles");
    let k = codes(&c);
    let at = |op: Opcode| k.iter().position(|&x| x == op as u16);
    let (get, choose) = (at(Opcode::Get), at(Opcode::ChooseValue));
    assert!(get.is_some() && choose.is_some(), "{:?}", c.ops);
    assert!(get < choose, "the owner is read before it is asked");
    let moves = k.iter().filter(|&&x| x == Opcode::Move as u16).count();
    assert_eq!(moves, 2, "a move to the top and one to the bottom");
    // The chooser is the owner's register, never the controller.
    let ask = &c.ops[choose.unwrap_or(0)];
    let owner = &c.ops[get.unwrap_or(0)];
    assert_eq!(ask.c, owner.a, "{:?}", c.ops);
}

/// A set of objects keeps a refusal by name.
#[test]
fn a_set_refuses() {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        filter: Filter::Any,
        players: None,
    };
    let e = compile(set).expect_err("a set refuses");
    assert!(e.contains("top or bottom"), "{e}");
}

/// CR 608.2d: the controller's own choice reads no owner.
#[test]
fn the_controllers_choice_asks_the_controller() {
    let b = Body {
        targets: vec![creature()],
        effects: vec![Effect::Move(
            ObjSet::One(ObjRef::Target(0)),
            Destination::LibraryTopOrBottomYours,
        )],
        ..Default::default()
    };
    let k = codes(&routine::compile(&b, &Subtypes::default()).expect("compiles"));
    assert!(k.contains(&(Opcode::ChooseValue as u16)));
    assert!(!k.contains(&(Opcode::Get as u16)));
}

/// CR 401.7: the position names the register of the number bound before; with none bound it refuses.
#[test]
fn a_move_beneath_a_number_names_its_register() {
    use gx_ir::effect::BENEATH;
    use gx_ir::value::Value;
    let mv = Effect::Move(
        ObjSet::One(ObjRef::Target(0)),
        Destination::LibraryBeneath(BENEATH),
    );
    let of = |effects: Vec<Effect>| {
        let b = Body {
            targets: vec![creature()],
            effects,
            ..Default::default()
        };
        routine::compile(&b, &Subtypes::default())
    };
    let c = of(vec![Effect::BindValue(BENEATH, Value::X), mv.clone()]).expect("compiles");
    let op = (c.ops.iter().find(|o| o.code() == Opcode::Move as u16)).expect("a move");
    assert_eq!((op.b >> 8) & 0xC0, 0x40, "{:?}", c.ops);
    assert!(of(vec![mv]).is_err());
}
