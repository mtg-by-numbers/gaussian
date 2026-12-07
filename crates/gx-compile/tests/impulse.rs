//! `Library::ExilePlayable` compiles to one `IMPULSE_EXILE` (CR 406.1, 601.2,
//! 305.1): the player, the count and the window (bit 0 choose one, bits 1 to
//! 2 the `PlayUntil`) are the op's operands; any other shape refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::PlayerRef;
use gx_ir::library::{Library, PlayUntil};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};

fn body(player: PlayerRef, n: Value, choose_one: bool, until: PlayUntil) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Library(Box::new(Library::ExilePlayable {
            player,
            n,
            choose_one,
            until,
        }))],
        ..Default::default()
    }
}

/// The one `IMPULSE_EXILE` of the compiled body, with its operands.
fn impulse(b: &Body) -> Result<([Arg; 3], bool), String> {
    let c = compile(b, &Subtypes::default())?;
    let ins: Vec<Instr> = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .filter(|i| i.op == Opcode::ImpulseExile)
        .collect();
    assert_eq!(ins.len(), 1, "one IMPULSE_EXILE per instruction");
    Ok((ins[0].args, c.library))
}

/// CR 601.2, 305.1: the window rides the third operand.
#[test]
fn the_window_is_the_index_operand() {
    for (until, imm) in [
        (PlayUntil::ThisTurn, 0),
        (PlayUntil::EndOfYourNextTurn, 2),
        (PlayUntil::YourNextEndStep, 4),
    ] {
        let (args, library) =
            impulse(&body(PlayerRef::You, Value::Fixed(2), false, until)).expect("compiles");
        assert_eq!(args[2], Arg::Imm(imm), "{until:?}");
        assert_eq!(args[1], Arg::Imm(2), "the count");
        assert!(library, "the top cards leave a library");
    }
}

/// CR 107.3: X rides the operand as the ability's `ctx.x`; a number no
/// routine binds refuses by name.
#[test]
fn a_computed_count_is_an_operand() {
    let b = body(PlayerRef::You, Value::X, false, PlayUntil::ThisTurn);
    let (args, _) = impulse(&b).expect("compiles");
    assert_ne!(args[1], Arg::Imm(0), "the count is read, not a constant");
    let b = body(PlayerRef::You, Value::Bound(0), false, PlayUntil::ThisTurn);
    assert_eq!(impulse(&b).err().as_deref(), Some("engine:impulse amount"));
}

/// A count of objects is counted into a register before the op, not folded.
#[test]
fn a_count_of_objects_is_counted_first() {
    use gx_ir::filter::Zone;
    use gx_ir::filter::{Filter, ObjSet, PlayerSet};
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: Some(PlayerSet::All),
        filter: Filter::Any,
    };
    let b = body(
        PlayerRef::You,
        Value::Count(Box::new(set)),
        false,
        PlayUntil::YourNextEndStep,
    );
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let ops: Vec<Opcode> = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .map(|i| i.op)
        .collect();
    let at = ops
        .iter()
        .position(|o| *o == Opcode::ImpulseExile)
        .expect("the op");
    assert!(
        ops[..at]
            .iter()
            .any(|o| *o == Opcode::Count || *o == Opcode::ForEachObj),
        "{ops:?}"
    );
}

/// A constant count has no compile bound: the op stages what the batch holds
/// and fails by name past it (`gx-core` `a_count_past_the_batch_fails_by_name`).
#[test]
fn a_large_constant_compiles() {
    let b = body(PlayerRef::You, Value::Fixed(20), false, PlayUntil::ThisTurn);
    assert!(impulse(&b).is_ok());
}

/// A zero count is still the one op: it exiles nothing at resolution.
#[test]
fn a_zero_count_still_compiles() {
    let b = body(PlayerRef::You, Value::Fixed(0), false, PlayUntil::ThisTurn);
    assert!(impulse(&b).is_ok());
}

/// The choice of one card is not built: refused by name, on every path.
#[test]
fn choosing_one_refuses() {
    let b = body(PlayerRef::You, Value::Fixed(2), true, PlayUntil::ThisTurn);
    assert_eq!(
        impulse(&b).err().as_deref(),
        Some("engine:impulse choose one")
    );
}
