//! `Library::ExilePlayable` compiles to one `IMPULSE_EXILE` (CR 406.1, 601.2,
//! 305.1): the player, the count and the window (bit 0 choose one, bits 1 to
//! 2 the `PlayUntil`) are the op's operands; any other shape refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::arith::{Expr, WatchEdge};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::library::{HeldUntil, Library, PlayUntil};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::{Cmp, Value};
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

/// The choice of one card (CR 608.2d): the top `n` cards taken into `s1`, a look's
/// `SEARCH` of one among them, then the op with the window's bit 0.
#[test]
fn choosing_one_picks_before_the_exile_and_marks_the_pick() {
    let b = body(PlayerRef::You, Value::Fixed(2), true, PlayUntil::EndOfYourNextTurn);
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let ops: Vec<Opcode> = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok())
        .map(|i| i.op)
        .collect();
    let at = ops.iter().position(|o| *o == Opcode::ImpulseExile).expect("the op");
    assert_eq!(&ops[at - 3..at], &[Opcode::TakeTop, Opcode::Load, Opcode::Search], "{ops:?}");
    let (args, _) = impulse(&b).expect("compiles");
    assert_eq!(args[2], Arg::Imm(1 | 1 << 1), "bit 0 and the next-turn window");
}

fn held(
    (owner, player): (PlayerRef, PlayerRef),
    until: HeldUntil,
    (cast_only, any_mana, any_colour): (bool, bool, bool),
) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Library(Box::new(Library::ExileHeld {
            owner,
            n: Value::Fixed(2),
            player,
            until,
            cast_only,
            any_mana,
            any_colour,
            face_down: false,
            condition: None,
        }))],
        ..Default::default()
    }
}

/// "During any turn you attacked with a token": this turn's watched attackers
/// of the controller, at least 1.
fn attacked(f: Filter, n: i32) -> Cond {
    Cond::Compare(
        Value::Expr(Box::new(Expr::Watched {
            edge: WatchEdge::Attacked,
            filter: Box::new(f),
        })),
        Cmp::Ge,
        Value::Fixed(n),
    )
}

fn held_if(until: HeldUntil, condition: Cond) -> Body {
    let mut b = held((PlayerRef::You, PlayerRef::You), until, (false, false, false));
    let Effect::Library(l) = &mut b.effects[0] else { unreachable!() };
    let Library::ExileHeld { condition: c, .. } = &mut **l else { unreachable!() };
    *c = Some(condition);
    b
}

/// #4402: a condition names its watch (routine-local index plus one) in bits 8
/// to 12 of the window, lists the watch once with the attack edge, and the loop
/// fingerprint keeps its tally; two permissions over the same filter share it.
#[test]
fn a_condition_names_its_watch() {
    let b = held_if(HeldUntil::WhileExiled, attacked(Filter::Token, 1));
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let ins = c.ops.iter().filter_map(|&w| Instr::decode(w).ok()).find(|i| i.op == Opcode::ImpulseExile);
    assert_eq!(ins.map(|i| i.args[2]), Some(Arg::Imm(0b10_0110 | 1 << 8)));
    assert_eq!(c.watches.len(), 1);
    assert_eq!(c.watches[0].edge, gx_prog::spell::tally::edge::ATTACKED);
    assert_eq!(c.tally.of(usize::from(gx_prog::spell::tally::WATCH_FROM)), 2);
}

/// A condition other than at least one watched attacker, or with a window that
/// ends on time, refuses by name.
#[test]
fn a_condition_that_is_not_the_watch_refuses() {
    for cond in [attacked(Filter::Token, 2), Cond::Compare(Value::Fixed(1), Cmp::Ge, Value::Fixed(1))] {
        let b = held_if(HeldUntil::WhileExiled, cond);
        assert_eq!(impulse(&b).err().as_deref(), Some("engine:impulse held condition"));
    }
    let b = held_if(HeldUntil::ThisTurn, attacked(Filter::Token, 1));
    assert_eq!(impulse(&b).err().as_deref(), Some("engine:impulse held condition"));
}

/// CR 611.2a, 609.4b: the held window is `until` 3, bit 3 cast only, bit 4 any
/// type, bit 5 "the controller plays", bit 6 any colour; the first operand is the library's player.
#[test]
fn the_held_window_is_the_index_operand() {
    for (flags, imm) in [
        ((false, false, false), 0b10_0110),
        ((true, false, false), 0b10_1110),
        ((false, true, false), 0b11_0110),
        ((true, true, false), 0b11_1110),
        ((false, false, true), 0b110_0110),
    ] {
        let b = held((PlayerRef::You, PlayerRef::You), HeldUntil::WhileExiled, flags);
        let (args, library) = impulse(&b).expect("compiles");
        assert_eq!(args[2], Arg::Imm(imm), "{flags:?}");
        assert!(library);
    }
    let b = held((PlayerRef::Target(0), PlayerRef::You), HeldUntil::ThisTurn, (false, false, false));
    let (args, _) = impulse(&b).expect("compiles");
    assert_eq!(args[2], Arg::Imm(0b10_0000), "another library for a turn");
    assert_ne!(args[0], Arg::Imm(0), "the library's player is read");
}

/// Cast only for a turn is the window with bit 3 set (CR 601.2, 305.1); the
/// owner may not play: refused by name.
#[test]
fn a_held_part_without_its_window_refuses() {
    let b = held((PlayerRef::You, PlayerRef::You), HeldUntil::ThisTurn, (true, false, false));
    let (args, _) = impulse(&b).expect("compiles");
    assert_eq!(args[2], Arg::Imm(0b10_1000), "cast only for a turn");
    let b = held((PlayerRef::Target(0), PlayerRef::Target(0)), HeldUntil::WhileExiled, (false, false, false));
    assert_eq!(impulse(&b).err().as_deref(), Some("engine:impulse held player"));
}

/// [`held`] of `owner`'s library, face down.
fn hidden(owner: PlayerRef, until: HeldUntil, spend: (bool, bool, bool)) -> Body {
    let mut b = held((owner, PlayerRef::You), until, spend);
    for e in &mut b.effects {
        if let Effect::Library(l) = e
            && let Library::ExileHeld { face_down, .. } = &mut **l
        {
            *face_down = true;
        }
    }
    b
}

/// CR 406.3, 609.4b: face down is bit 7 and any colour bit 6: each alone, and
/// both at once, are different windows. Face down needs the held window.
#[test]
fn face_down_and_any_colour_are_two_bits() {
    let you = PlayerRef::You;
    let window = |b: &Body| match impulse(b).expect("compiles").0[2] {
        Arg::Imm(w) => w,
        other => panic!("an immediate: {other:?}"),
    };
    let (none, colour) = ((false, false, false), (false, false, true));
    let plain = window(&held((you, you), HeldUntil::WhileExiled, none));
    let any_colour = window(&held((you, you), HeldUntil::WhileExiled, colour));
    let down = window(&hidden(you, HeldUntil::WhileExiled, none));
    let both = window(&hidden(you, HeldUntil::WhileExiled, colour));
    assert_eq!((any_colour ^ plain, down ^ plain), (1 << 6, 1 << 7));
    assert_eq!(both, plain | 1 << 6 | 1 << 7);
    let timed = hidden(you, HeldUntil::ThisTurn, none);
    assert_eq!(impulse(&timed).err().as_deref(), Some("engine:impulse held window"));
}

/// CR 608.2c, 406.3: a hidden exile from the library of each opponent with enough
/// poison: the loop's player is tested and is whose library it is; the one who may
/// play stays the controller.
#[test]
fn a_loop_over_some_players_reads_each_ones_library() {
    let bound = PlayerRef::Bound(0);
    let one = hidden(bound, HeldUntil::WhileExiled, (false, false, true));
    let poison = Expr::PlayerCounters(Counter::Poison, PlayerSet::One(bound));
    let b = Body {
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::Opponents,
            body: vec![Effect::If {
                cond: Cond::Compare(Value::Expr(Box::new(poison)), Cmp::Ge, Value::Fixed(3)),
                then: one.effects,
                otherwise: Vec::new(),
            }],
        }))],
        ..Default::default()
    };
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let ops: Vec<Instr> = c.ops.iter().filter_map(|&w| Instr::decode(w).ok()).collect();
    let at = |op: Opcode| ops.iter().position(|i| i.op == op).expect("the op is there");
    let (head, get) = (at(Opcode::ForEachSeat), at(Opcode::CountCounters));
    let (exile, next) = (at(Opcode::ImpulseExile), at(Opcode::Next));
    assert!(head < get && get < exile && exile < next, "{ops:?}");
    assert_eq!(ops[get].args[1], ops[head].args[0], "each one's own counters");
    assert_eq!(ops[exile].args[0], ops[head].args[0], "each one's own library");
    assert_eq!(ops[exile].args[2], Arg::Imm(0b1110_0110));
}

/// CR 608.2c, 603.7c: a delayed trigger that holds what the exile took (`Moved(0)`, the exile's own
/// effect) makes the op leave the cards in a set register (window bits 13 to 15, the register plus
/// one) and `DELAY` holds that register; with no such reader the window has no result bits.
#[test]
fn a_held_reader_makes_the_exile_leave_its_cards_in_a_set_register() {
    use gx_ir::ability::{DelayedTrigger, Step, TriggerEvent};
    use gx_ir::filter::ObjSet;
    use gx_prog::spell::impulse_bits::window as w;
    let exile = Effect::Library(Box::new(Library::ExilePlayable {
        player: PlayerRef::You,
        n: Value::Fixed(2),
        choose_one: false,
        until: PlayUntil::YourNextEndStep,
    }));
    let delayed = Effect::DelayedTrigger(Box::new(DelayedTrigger {
        event: TriggerEvent::Step {
            step: Step::End,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body::default(),
        subject: None,
        once: true,
        next: true,
        hold: Some(ObjSet::Moved(0)),
        player: None,
    }));
    let window = |effects: Vec<Effect>| {
        let b = Body { targets: Vec::new(), effects, ..Default::default() };
        let (args, _) = impulse(&b).expect("compiles");
        let Arg::Imm(win) = args[2] else { panic!("an immediate window") };
        win
    };
    assert_eq!(w::RESULT.get(window(vec![exile.clone(), delayed])), 1, "register 0, plus one");
    assert_eq!(w::RESULT.get(window(vec![exile])), 0);
}
