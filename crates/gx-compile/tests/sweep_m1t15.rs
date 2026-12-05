//! The M1T-15 compiles: `Effect::SacrificeAny` (CR 701.21a, 608.2d: the
//! controller chooses any number of their permanents as it resolves, all
//! sacrificed at once, and a later count reads those sacrificed, CR 608.2c)
//! and the tap of the object the source is or was last attached to
//! (`Effect::Tap(One(AttachedToSourceLki))`, CR 608.2h, 303.4).
//!
//! The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, Compiled};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

/// "Sacrifice any number of other permanents."
fn any(players: PlayerSet) -> Effect {
    Effect::SacrificeAny {
        players,
        set: battlefield(Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ])),
    }
}

/// "Draw that many cards."
fn draw_that_many() -> Effect {
    Effect::Draw(
        PlayerSet::One(PlayerRef::You),
        Value::Count(Box::new(ObjSet::Moved(0))),
    )
}

fn compile(effects: Vec<Effect>) -> Result<Compiled, String> {
    routine::compile(
        &Body {
            targets: Vec::new(),
            effects,
        },
        &Subtypes::default(),
    )
}

fn ops(c: &Compiled) -> Vec<Opcode> {
    c.ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes").op)
        .collect()
}

fn index(ops: &[Opcode], op: Opcode) -> usize {
    ops.iter()
        .position(|o| *o == op)
        .unwrap_or_else(|| panic!("{op:?} missing from {ops:?}"))
}

/// CR 701.21a, 608.2d: one question per permanent, each yes added to a set
/// that one move then sacrifices; "that many" counts the set the move left
/// (CR 608.2c), after the move.
#[test]
fn any_number_is_asked_per_permanent_then_sacrificed_at_once() {
    let c = compile(vec![any(PlayerSet::One(PlayerRef::You)), draw_that_many()])
        .expect("a sacrifice of any number then a draw of that many compiles");
    let o = ops(&c);
    let (clear, each, ask, add, mv, count, draw) = (
        index(&o, Opcode::SetOp),
        index(&o, Opcode::ForEachObj),
        index(&o, Opcode::ChooseMay),
        index(&o, Opcode::SetAdd),
        index(&o, Opcode::MoveSet),
        index(&o, Opcode::CountSet),
        index(&o, Opcode::Draw),
    );
    assert!(
        clear < each && each < ask && ask < add && add < mv && mv < count && count < draw,
        "{o:?}"
    );
    assert_eq!(o.iter().filter(|&&x| x == Opcode::MoveSet).count(), 1);
    assert!(!o.contains(&Opcode::BatchOpen), "{o:?}");
}

/// The loop offers only the controller's permanents, never the source (CR
/// 701.21a: a player sacrifices only a permanent they control): its filter
/// words are those of a loop over "permanents you control" with the source
/// split off as a skip, and the whole routine is the one the scenario
/// `sacrifice-any-number-then-draw-that-many` runs.
#[test]
fn the_loop_filter_is_the_controllers_other_permanents() {
    let c = compile(vec![any(PlayerSet::One(PlayerRef::You)), draw_that_many()]).expect("compiles");
    let own = compile(vec![Effect::Tap(battlefield(Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ])))])
    .expect("a tap loop compiles");
    assert_eq!(c.words, own.words, "the loop's filter");
    let mut text = String::new();
    gx_prog::op::disassemble(&c.ops, &mut text).expect("disassembles");
    let want = "SET_OP #0, #0, #0\nFOR_EACH_OBJ r0, #0, #9\nEQ r2, r0, ctx.self\n\
JUMP_IF_NOT r2, #5\nJUMP #8\nCHOOSE_MAY r1, ctx.controller\nJUMP_IF_NOT r1, #8\n\
SET_ADD #0, r0, #0\nNEXT #1\nMOVE_SET #0, #3, #2\nCOUNT_SET r3, #0, #0\n\
DRAW ctx.controller, r3\nRET\nRET\n";
    assert_eq!(text, want);
}

/// Any chooser but the ability's controller, or a set that is not a
/// battlefield zone set, refuses by name.
#[test]
fn another_chooser_or_set_refuses_by_name() {
    for players in [
        PlayerSet::All,
        PlayerSet::Opponents(PlayerRef::You),
        PlayerSet::One(PlayerRef::Target(0)),
    ] {
        assert_eq!(
            compile(vec![any(players)]).expect_err("refuses"),
            "engine:sacrifice any players"
        );
    }
    let e = Effect::SacrificeAny {
        players: PlayerSet::One(PlayerRef::You),
        set: ObjSet::One(ObjRef::Source),
    };
    assert_eq!(
        compile(vec![e]).expect_err("refuses"),
        "engine:sacrifice any set"
    );
    let hand = Effect::SacrificeAny {
        players: PlayerSet::One(PlayerRef::You),
        set: ObjSet::Zone {
            zone: Zone::Hand,
            players: None,
            filter: Filter::Type(CardType::Land),
        },
    };
    assert_eq!(
        compile(vec![hand]).expect_err("refuses"),
        "engine:sacrifice any set"
    );
}

/// CR 608.2h, 303.4: the tap reads the source's attached object (its last
/// known one once the source left) and taps it; the read comes first.
#[test]
fn tap_of_the_last_known_host_reads_it_then_taps() {
    let c = compile(vec![Effect::Tap(ObjSet::One(ObjRef::AttachedToSourceLki))])
        .expect("a tap of the last-known host compiles");
    let o = ops(&c);
    assert!(index(&o, Opcode::Get) < index(&o, Opcode::Tap), "{o:?}");
}

/// Every other use of the reference reads the host first too (CR 608.2h,
/// 303.4): an untap, a destroy, a regeneration shield.
#[test]
fn every_other_use_of_the_last_known_host_reads_it_first() {
    let host = ObjSet::One(ObjRef::AttachedToSourceLki);
    for e in [
        Effect::Untap(host.clone()),
        Effect::Destroy(host.clone()),
        Effect::Regenerate(host),
    ] {
        let c = compile(vec![e.clone()]).unwrap_or_else(|w| panic!("{e:?}: {w}"));
        let o = ops(&c);
        assert_eq!(index(&o, Opcode::Get), 0, "{e:?}: {o:?}");
    }
}
