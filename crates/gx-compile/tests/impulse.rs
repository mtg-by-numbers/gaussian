//! `Library::ExilePlayable` compiles to one `IMPULSE_EXILE` (CR 406.1, 601.2,
//! 305.1): the player, the count and the window are the op's operands, and how long and at
//! what price is the permission the window names; any other shape refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::arith::{Expr, WatchEdge};
use gx_ir::effect::{Body, Counter, Effect, GrantCount, GrantPrice, GrantUntil, PlayTerms};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::library::Library;
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::side::{Permit, price, until};
use gx_prog::spell::impulse_bits::window as w;

/// The top `n` cards of `owner`'s library exiled, to be played as `play` says.
fn playable(owner: PlayerRef, n: Value, choose_one: bool, play: PlayTerms) -> Effect {
    Effect::Library(Box::new(Library::ExilePlayable { owner, n, choose_one, play }))
}

fn body(player: PlayerRef, n: Value, choose_one: bool, until: GrantUntil) -> Body {
    Body {
        effects: vec![playable(player, n, choose_one, PlayTerms::plain(player, until))],
        ..Default::default()
    }
}

/// The one `IMPULSE_EXILE` of the compiled body, with its operands.
fn impulse(b: &Body) -> Result<([Arg; 3], bool), String> {
    let c = compile(b, &Subtypes::default())?;
    let ins: Vec<Instr> = c
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok())
        .filter(|i| i.op == Opcode::ImpulseExile)
        .collect();
    assert_eq!(ins.len(), 1, "one IMPULSE_EXILE per instruction");
    Ok((ins[0].args, c.library))
}

/// The window operand of [`impulse`], and the one permission of the routine, which it names.
fn window(b: &Body) -> (u16, Permit) {
    let c = compile(b, &Subtypes::default()).expect("compiles");
    let Arg::Imm(win) = impulse(b).expect("compiles").0[2] else {
        panic!("an immediate window")
    };
    assert_eq!((c.permits.len(), w::PERMIT.get(win)), (1, 0));
    (win, c.permits[0])
}

/// CR 601.2, 305.1: the window names a permission that lasts as long as the text says.
#[test]
fn the_permission_lasts_as_long_as_the_text_says() {
    for (until, row) in [
        (GrantUntil::EndOfTurn, until::END_OF_TURN),
        (GrantUntil::EndOfNextTurn, until::END_OF_YOUR_NEXT_TURN),
        (GrantUntil::NextEndStep, until::YOUR_NEXT_END_STEP),
    ] {
        let b = body(PlayerRef::You, Value::Fixed(2), false, until);
        let (args, library) = impulse(&b).expect("compiles");
        let want = Permit { until: row, ..Permit::PLAIN };
        assert_eq!(window(&b), (0, want), "{until:?}");
        assert_eq!(args[1], Arg::Imm(2), "the count");
        assert!(library, "the top cards leave a library");
    }
}

/// CR 107.3: X rides the operand as the ability's `ctx.x`; a number no
/// routine binds refuses by name.
#[test]
fn a_computed_count_is_an_operand() {
    let b = body(PlayerRef::You, Value::X, false, GrantUntil::EndOfTurn);
    let (args, _) = impulse(&b).expect("compiles");
    assert_ne!(args[1], Arg::Imm(0), "the count is read, not a constant");
    let b = body(PlayerRef::You, Value::Bound(0), false, GrantUntil::EndOfTurn);
    assert_eq!(impulse(&b).err().as_deref(), Some("compile:unbound value"));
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
        GrantUntil::NextEndStep,
    );
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let ops: Vec<Opcode> = c
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok())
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
    let b = body(PlayerRef::You, Value::Fixed(20), false, GrantUntil::EndOfTurn);
    assert!(impulse(&b).is_ok());
}

/// A zero count is still the one op: it exiles nothing at resolution.
#[test]
fn a_zero_count_still_compiles() {
    let b = body(PlayerRef::You, Value::Fixed(0), false, GrantUntil::EndOfTurn);
    assert!(impulse(&b).is_ok());
}

/// The choice of one card (CR 608.2d): the top `n` cards taken into `s1`, a look's
/// `SEARCH` of one among them, then the op with the window's `CHOOSE`.
#[test]
fn choosing_one_picks_before_the_exile_and_marks_the_pick() {
    let b = body(PlayerRef::You, Value::Fixed(2), true, GrantUntil::EndOfNextTurn);
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let ops: Vec<Opcode> = c
        .ops
        .iter()
        .filter_map(|&op| Instr::decode(op).ok())
        .map(|i| i.op)
        .collect();
    let at = ops.iter().position(|o| *o == Opcode::ImpulseExile).expect("the op");
    assert_eq!(&ops[at - 3..at], &[Opcode::TakeTop, Opcode::Load, Opcode::Search], "{ops:?}");
    assert_eq!(window(&b).0, w::CHOOSE.put(1));
}

fn held((owner, player): (PlayerRef, PlayerRef), until: GrantUntil, (cast_only, price): (bool, GrantPrice)) -> Body {
    let play = PlayTerms { cast_only, price, ..PlayTerms::plain(player, until) };
    Body {
        effects: vec![playable(owner, Value::Fixed(2), false, play)],
        ..Default::default()
    }
}

/// `b`, whose one effect is such an exile, with its terms changed by `f`.
fn with(mut b: Body, f: impl FnOnce(&mut PlayTerms)) -> Body {
    let Effect::Library(l) = &mut b.effects[0] else { unreachable!() };
    let Library::ExilePlayable { play, .. } = &mut **l else { unreachable!() };
    f(play);
    b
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

fn held_if(until: GrantUntil, condition: Cond) -> Body {
    let b = held((PlayerRef::You, PlayerRef::You), until, (false, GrantPrice::Own));
    with(b, |p| p.cond = Some(condition))
}

/// #4402: a condition is the permission's, over its watch (routine-local), which the routine lists
/// once with the attack edge; the loop fingerprint keeps its tally.
#[test]
fn a_condition_names_its_watch() {
    let b = held_if(GrantUntil::WhileThere, attacked(Filter::Token, 1));
    let c = compile(&b, &Subtypes::default()).expect("compiles");
    let want = gx_prog::spell::turn_history(gx_prog::spell::tally::watch_local(0), cmp::GE, 1);
    assert_eq!(window(&b).1.cond, want);
    assert_eq!(c.watches.len(), 1);
    assert_eq!(c.watches[0].edge, gx_prog::spell::tally::edge::ATTACKED);
    assert_eq!(c.tally.of(usize::from(gx_prog::spell::tally::WATCH_FROM)), 2);
}

/// CR 400.7: a held permission has no source left to ask, so "another ... entered" refuses by name.
#[test]
fn a_condition_of_anothers_entry_refuses() {
    let mut cond = attacked(Filter::Token, 1);
    if let Cond::Compare(Value::Expr(e), ..) = &mut cond
        && let Expr::Watched { edge, .. } = &mut **e
    {
        *edge = WatchEdge::AnotherEntered;
    }
    let b = held_if(GrantUntil::WhileThere, cond);
    assert_eq!(impulse(&b).err().as_deref(), Some("engine:another entry read without its source"));
}

/// More than one watched attacker, and a condition of numbers alone, refuse by name.
#[test]
fn a_condition_no_cast_asks_refuses() {
    for cond in [attacked(Filter::Token, 2), Cond::Compare(Value::Fixed(1), Cmp::Ge, Value::Fixed(1))] {
        let b = held_if(GrantUntil::WhileThere, cond);
        assert_eq!(impulse(&b).err().as_deref(), Some("engine:play permission condition"));
    }
}

/// CR 601.3: "you may play one of those cards" is one permission over them all, each time it is given
/// another; mana of any type does not tell it apart from another permission.
#[test]
fn one_of_the_cards_has_its_rows() {
    let one = |price| with(body(PlayerRef::You, Value::Fixed(2), false, GrantUntil::NextEndStep), |p| {
        (p.count, p.price) = (GrantCount::One, price);
    });
    let c = compile(&one(GrantPrice::Own), &Subtypes::default()).expect("compiles");
    let row = Permit { until: until::YOUR_NEXT_END_STEP, one: true, ..Permit::PLAIN };
    assert_eq!(c.permits, vec![row; usize::from(gx_prog::side::ONE_ROWS)]);
    let why = impulse(&one(GrantPrice::AnyType)).err();
    assert_eq!(why.as_deref(), Some("engine:permission for one card with other mana"));
}

/// CR 607.2a: "until you exile another card with this" is `PERMIT`'s, never this op's.
#[test]
fn until_another_is_exiled_refuses() {
    for until in [GrantUntil::AnotherExiled, GrantUntil::WhileSourceControlled] {
        let b = body(PlayerRef::You, Value::Fixed(1), false, until);
        assert_eq!(impulse(&b).err().as_deref(), Some("engine:impulse held window"), "{until:?}");
    }
}

/// CR 611.2a, 609.4b: the controller plays while the card stays, cast only, with mana of any type or
/// colour as the text says; the first operand is the library's player.
#[test]
fn a_held_permission_says_how_it_is_cast() {
    use GrantPrice::{AnyColour, AnyType, Own};
    for (terms, price) in [
        ((false, Own), price::OWN),
        ((true, Own), price::OWN),
        ((false, AnyType), price::ANY_TYPE),
        ((true, AnyType), price::ANY_TYPE),
        ((false, AnyColour), price::ANY_COLOUR),
    ] {
        let b = held((PlayerRef::You, PlayerRef::You), GrantUntil::WhileThere, terms.clone());
        let want = Permit { until: until::WHILE_THERE, cast_only: terms.0, price, ..Permit::PLAIN };
        assert_eq!(window(&b), (w::CONTROLLER.put(1), want), "{terms:?}");
        assert!(impulse(&b).expect("compiles").1);
    }
    let b = held((PlayerRef::Target(0), PlayerRef::You), GrantUntil::EndOfTurn, (false, GrantPrice::Own));
    assert_eq!(window(&b), (w::CONTROLLER.put(1), Permit::PLAIN), "another library for a turn");
    let (args, _) = impulse(&b).expect("compiles");
    assert_ne!(args[0], Arg::Imm(0), "the library's player is read");
}

/// Cast only for a turn (CR 601.2, 305.1); the owner may not play: refused by name.
#[test]
fn a_held_part_without_its_window_refuses() {
    let b = held((PlayerRef::You, PlayerRef::You), GrantUntil::EndOfTurn, (true, GrantPrice::Own));
    assert_eq!(window(&b).1, Permit { cast_only: true, ..Permit::PLAIN });
    let b = held((PlayerRef::Target(0), PlayerRef::Target(0)), GrantUntil::WhileThere, (false, GrantPrice::Own));
    assert_eq!(impulse(&b).err().as_deref(), Some("engine:impulse held player"));
}

/// [`held`] of `owner`'s library, face down.
fn hidden(owner: PlayerRef, until: GrantUntil, terms: (bool, GrantPrice)) -> Body {
    with(held((owner, PlayerRef::You), until, terms), |p| p.look = true)
}

/// CR 406.3, 609.4b: face down is the window's, any colour the permission's, and one text may have
/// both. Face down needs a permission that lasts while the card stays.
#[test]
fn face_down_and_any_colour_are_told_apart() {
    let you = PlayerRef::You;
    let (none, colour) = ((false, GrantPrice::Own), (false, GrantPrice::AnyColour));
    for (flags, price) in [(none.clone(), price::OWN), (colour, price::ANY_COLOUR)] {
        for (down, b) in [
            (0, held((you, you), GrantUntil::WhileThere, flags.clone())),
            (1, hidden(you, GrantUntil::WhileThere, flags)),
        ] {
            let (win, p) = window(&b);
            assert_eq!((w::FACE_DOWN.get(win), p.price), (down, price));
        }
    }
    let timed = hidden(you, GrantUntil::EndOfTurn, none);
    assert_eq!(impulse(&timed).err().as_deref(), Some("engine:impulse held window"));
}

/// CR 608.2c, 406.3: a hidden exile from the library of each opponent with enough
/// poison: the loop's player is tested and is whose library it is; the one who may
/// play stays the controller.
#[test]
fn a_loop_over_some_players_reads_each_ones_library() {
    let bound = PlayerRef::Bound(0);
    let one = hidden(bound, GrantUntil::WhileThere, (false, GrantPrice::AnyColour));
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
    let ops: Vec<Instr> = c.ops.iter().filter_map(|&op| Instr::decode(op).ok()).collect();
    let at = |op: Opcode| ops.iter().position(|i| i.op == op).expect("the op is there");
    let (head, get) = (at(Opcode::ForEachSeat), at(Opcode::CountCounters));
    let (exile, next) = (at(Opcode::ImpulseExile), at(Opcode::Next));
    assert!(head < get && get < exile && exile < next, "{ops:?}");
    assert_eq!(ops[get].args[1], ops[head].args[0], "each one's own counters");
    assert_eq!(ops[exile].args[0], ops[head].args[0], "each one's own library");
    assert_eq!(ops[exile].args[2], Arg::Imm(w::CONTROLLER.put(1) | w::FACE_DOWN.put(1)));
}

/// CR 608.2c, 603.7c: a delayed trigger that holds what the exile took (`Moved(0)`, the exile's own
/// effect) makes the op leave the cards in a set register (the window's `RESULT`, the register plus
/// one) and `DELAY` holds that register; with no such reader the window has no result bits.
#[test]
fn a_held_reader_makes_the_exile_leave_its_cards_in_a_set_register() {
    use gx_ir::ability::{DelayedTrigger, Step, TriggerEvent};
    use gx_ir::filter::ObjSet;
    let play = PlayTerms::plain(PlayerRef::You, GrantUntil::NextEndStep);
    let exile = playable(PlayerRef::You, Value::Fixed(2), false, play);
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
        number: None,
        first: false,
        waits: None,
        combat: false,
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
