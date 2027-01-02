//! Compiling the object a move made (CR 400.7, 400.7e, 603.10a, 608.2c).
//!
//! `ObjRef::TargetBecame(i)` is the register the move of target `i` left: a
//! zone op whose operand is a register leaves the new object there, so the
//! read takes no copy and follows nothing. `ObjRef::SourceBecame` is the
//! source's card after it left, found in its graveyard by the source-card atom
//! (a `FOR_EACH_OBJ` over that zone), since no routine holds a reference to it.
//! That zone is the one the trigger's own event names: exile for the source's
//! own move to exile, else the graveyard. A move into a library `n`th from
//! the top is the `MOVE` of the top move with position `0x80 | (n - 1)` (CR
//! 401.7); a position outside 2 to 128 refuses by name.
//! A read of a target no earlier instruction moved has no object to find and
//! refuses.
//!
//! The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, Compiled};
use gx_ir::ability::TriggerEvent;
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Counter, Destination, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value;
use gx_prog::op::Opcode;

/// "Target card in a graveyard."
fn graveyard_card() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Any,
        players: Players::All,
    }
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: vec![graveyard_card()],
        effects,
        ..Default::default()
    }
}

fn compile(effects: Vec<Effect>) -> Result<Compiled, String> {
    routine::compile(&body(effects), &Subtypes::default())
}

fn text(c: &Compiled) -> String {
    format!("{:?}", c.ops)
}

/// The opcodes of `c`, in order.
fn codes(c: &Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

fn one(o: ObjRef) -> ObjSet {
    ObjSet::One(o)
}

/// "Exile target card."
fn exile() -> Effect {
    Effect::Move(one(ObjRef::Target(0)), Destination::Exile)
}

/// "If `who` is a creature, put a counter on this and gain 1 life."
fn if_creature(who: ObjRef) -> Effect {
    Effect::If {
        cond: Cond::Is(who, Filter::Type(CardType::Creature)),
        then: vec![
            Effect::AddCounters {
                on: one(ObjRef::Source),
                counter: Counter::PlusOne,
                count: Value::Fixed(1),
            },
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
        ],
        otherwise: Vec::new(),
    }
}

/// CR 400.7, 608.2c: "exile target card; if it was a creature card, ..." reads
/// the exiled card in the register the exile left, not a copy of the old one.
#[test]
fn an_exiled_card_is_read_in_the_followed_register() {
    let became = compile(vec![exile(), if_creature(ObjRef::TargetBecame(0))])
        .expect("the read of the object the exile made compiles");
    let before = compile(vec![exile(), if_creature(ObjRef::Target(0))])
        .expect("the read of the target's last-known information compiles");
    // The copy the old read takes before the exile is the one op more.
    assert_eq!(became.ops.len() + 1, before.ops.len(), "{}", text(&became));
}

/// CR 400.7, 603.6: "return target card to the battlefield; if it's an Angel,
/// put two counters on it" reads and acts on the permanent the return made.
#[test]
fn a_returned_permanent_is_read_and_given_counters() {
    let put = Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(one(ObjRef::Target(0))),
        to: Dest::Battlefield,
        tapped: false,
        controller: PlayerRef::OwnerOf(ObjRef::Target(0)),
    }));
    let then = Effect::AddCounters {
        on: one(ObjRef::TargetBecame(0)),
        counter: Counter::PlusOne,
        count: Value::Fixed(2),
    };
    let read = Effect::If {
        cond: Cond::Is(ObjRef::TargetBecame(0), Filter::Subtype("Angel".into())),
        then: vec![then],
        otherwise: Vec::new(),
    };
    let c = compile(vec![put, read]).expect("the return and its read compile");
    let k = codes(&c);
    let at = |op: Opcode| k.iter().position(|&x| x == op as u16);
    let (put, test, add) = (
        at(Opcode::PutOntoBattlefield),
        at(Opcode::Test),
        at(Opcode::AddCounters),
    );
    // The return, then the test of what it made, then the counters on it.
    assert!(put < test && test < add && add.is_some(), "{}", text(&c));
    let counters = &c.ops[add.unwrap_or(0)];
    let returned = &c.ops[put.unwrap_or(0)];
    assert_eq!(counters.a, returned.a, "both name the target's register");
}

/// CR 400.7, 603.10a, 713.8c: "return this to its owner's hand" after the host left
/// follows the card(s) the source became in the graveyard (`FOLLOW_SOURCE_GRAVE`), with
/// its second copy behind `RET` for a melded permanent that left as two cards.
#[test]
fn the_source_became_is_found_in_the_graveyard() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::Move(one(ObjRef::SourceBecame), Destination::Hand)],
        ..Default::default()
    };
    let c = routine::compile_trigger(&b, &Subtypes::default(), Zone::Graveyard)
        .expect("the move compiles");
    let k = codes(&c);
    assert_eq!(
        &k[..3],
        &[Opcode::Follow as u16, Opcode::Move as u16, Opcode::Ret as u16],
        "{}",
        text(&c)
    );
    let first = gx_prog::op::Instr::decode(c.ops[0]).expect("decodes");
    assert_eq!(first.args[1], gx_prog::op::FOLLOW_SOURCE_GRAVE);
    assert!(
        matches!(first.args[2], gx_prog::op::Arg::Imm(pc) if usize::from(pc) >= 3),
        "{}",
        text(&c)
    );
}

/// A target no earlier instruction moved is no object a move made.
#[test]
fn a_read_before_the_move_refuses() {
    let why = compile(vec![if_creature(ObjRef::TargetBecame(0)), exile()])
        .expect_err("nothing moved the target yet");
    assert_eq!(why, "compile:object after a move before the move");
    let why = compile(vec![if_creature(ObjRef::TargetBecame(0))]).expect_err("no move at all");
    assert_eq!(why, "compile:object after a move before the move");
}

/// CR 400.7, 400.7e, 603.6c: the object the event's subject became is read by
/// `FOLLOW` on the resolving trigger's subject (the named operand, no register
/// or slot) before the move that names it; outside a trigger there is no
/// subject, so it refuses.
#[test]
fn the_event_destination_is_read_by_follow() {
    let b = body(vec![Effect::Move(
        one(ObjRef::EventDestination),
        Destination::Hand,
    )]);
    let c = routine::compile_trigger(&b, &Subtypes::default(), Zone::Graveyard)
        .expect("a trigger has a subject to follow");
    let first = c.ops.first().expect("an op").code();
    assert_eq!(first, Opcode::Follow as u16, "{}", text(&c));
    let at = |n: usize| gx_prog::op::Instr::decode(c.ops[n]).expect("decodes");
    assert_eq!(at(0).args[1], gx_prog::op::FOLLOW_SUBJECT);
    let why = routine::compile(&b, &Subtypes::default()).expect_err("no subject outside a trigger");
    assert_eq!(why, "engine:object after a move not built: operand event");
}

/// "Put this card on top of its owner's library", in a trigger whose event
/// is the source's own move to `to`, compiled as `layout::trigger_row` does.
fn self_left_to(to: Zone) -> Result<Compiled, String> {
    let ev = TriggerEvent::ZoneChange {
        from: Some(Zone::Battlefield),
        to,
        objects: Filter::SameObject(ObjRef::Source),
    };
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::Move(
            one(ObjRef::SourceBecame),
            Destination::LibraryTop,
        )],
        ..Default::default()
    };
    routine::compile_trigger(&b, &Subtypes::default(), routine::became_in(&ev))
}

/// The same move, of the source's card in `zone` named outright.
fn source_card_in(zone: Zone) -> Compiled {
    let set = ObjSet::Zone {
        zone,
        players: None,
        filter: Filter::SameObject(ObjRef::SourceCard),
    };
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::Move(set, Destination::LibraryTop)],
        ..Default::default()
    };
    routine::compile_trigger(&b, &Subtypes::default(), Zone::Graveyard).expect("the loop compiles")
}

/// CR 400.7e, 603.6c, 603.10a, 713.8c: in a trigger of the source's own move to
/// exile, the card it became is followed in exile (`FOLLOW_SOURCE_EXILE`); the
/// dying half follows the graveyard (`FOLLOW_SOURCE_GRAVE`).
#[test]
fn the_source_became_is_found_in_the_zone_its_event_names() {
    let exiled = self_left_to(Zone::Exile).expect("the exile half compiles");
    let died = self_left_to(Zone::Graveyard).expect("the dying half compiles");
    let first = |c: &Compiled| gx_prog::op::Instr::decode(c.ops[0]).expect("decodes");
    assert_eq!(first(&exiled).op, Opcode::Follow, "{}", text(&exiled));
    assert_eq!(first(&exiled).args[1], gx_prog::op::FOLLOW_SOURCE_EXILE);
    assert_eq!(first(&died).op, Opcode::Follow, "{}", text(&died));
    assert_eq!(first(&died).args[1], gx_prog::op::FOLLOW_SOURCE_GRAVE);
    assert_ne!(exiled.ops, died.ops, "the two halves follow different zones");
    let _ = source_card_in;
}

/// CR 400.7: a source moved to a hand or a library is no object a trigger can
/// find, so its card refuses by name.
#[test]
fn the_source_became_in_a_hidden_zone_refuses() {
    for (to, why) in [
        (Zone::Hand, "engine:source became Hand"),
        (Zone::Library, "engine:source became Library"),
    ] {
        assert_eq!(self_left_to(to).expect_err("a hidden zone"), why);
    }
}

/// "Put this card into its owner's library `n`th from the top", in a trigger
/// of the source's own death.
fn from_top(n: u8) -> Result<Compiled, String> {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::Move(
            one(ObjRef::SourceBecame),
            Destination::LibraryFromTop(n),
        )],
        ..Default::default()
    };
    routine::compile_trigger(&b, &Subtypes::default(), Zone::Graveyard)
}

/// CR 401.7: "third from the top" is the move to the top with its position
/// operand changed to `0x80 | 2`, two cards above it (gx-core's
/// `exec::codes::position::FROM_TOP`).
#[test]
fn third_from_the_top_moves_with_two_cards_above() {
    let c = from_top(3).expect("third from the top compiles");
    let top = self_left_to(Zone::Graveyard).expect("top compiles");
    assert!(c.library, "the routine moves a card to a library");
    let mv = Opcode::Move as u16;
    let at: Vec<usize> = codes(&c)
        .iter()
        .enumerate()
        .filter_map(|(i, &x)| (x == mv).then_some(i))
        .collect();
    assert!(!at.is_empty(), "at least one MOVE op");
    for &k in &at {
        assert_eq!(c.ops[k].b, 0x82 << 8, "{}", text(&c));
        assert_eq!(top.ops[k].b, 0, "the top move's position is 0");
    }
    let mut same = c.ops.clone();
    for &k in &at {
        same[k].b = 0;
    }
    assert_eq!(same, top.ops, "only the position differs");
    let deep = from_top(128).expect("128th");
    for &k in &at {
        assert_eq!(deep.ops[k].b, 0xFF << 8);
    }
}

/// A position no `MOVE` code holds refuses by name.
#[test]
fn a_library_position_outside_two_to_128_refuses() {
    for n in [0, 1, 129, 255] {
        let why = from_top(n).expect_err("no position code");
        assert_eq!(why, format!("engine:library position {n}"));
    }
}

/// CR 701.24a, 701.24c: "shuffle target card into its owner's library" reads
/// the owner first, moves the card on top of that library, then shuffles the
/// library with `SHUFFLE` (so it is shuffled even when the card went
/// elsewhere).
#[test]
fn a_target_shuffled_into_its_library_moves_then_shuffles_the_owner() {
    let c = compile(vec![Effect::Move(
        one(ObjRef::Target(0)),
        Destination::LibraryShuffled,
    )])
    .expect("a shuffle into a library compiles");
    assert!(c.library, "the routine moves a card to a library");
    let k = codes(&c);
    let at = |op: Opcode| k.iter().position(|&x| x == op as u16);
    let (get, mv, sh) = (at(Opcode::Get), at(Opcode::Move), at(Opcode::Shuffle));
    assert!(get < mv && mv < sh && get.is_some(), "{}", text(&c));
    let m = mv.and_then(|i| c.ops.get(i)).expect("a MOVE op");
    assert_eq!(m.b, 0, "on top, then shuffled: {}", text(&c));
}

/// CR 701.24d: a set of one player's cards shuffled into that player's
/// library ends with one `SHUFFLE` of the library after the loop, which runs
/// even when the set is empty; a set of permanents (several owners) refuses.
#[test]
fn a_set_shuffled_into_a_library_shuffles_it_once_after_the_loop() {
    let yard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Type(CardType::Creature),
    };
    let c = compile(vec![Effect::Move(yard, Destination::LibraryShuffled)])
        .expect("a graveyard shuffled into its library compiles");
    let k = codes(&c);
    let shuffles = k.iter().filter(|&&x| x == Opcode::Shuffle as u16).count();
    assert_eq!(shuffles, 1, "{}", text(&c));
    let last_move = k.iter().rposition(|&x| x == Opcode::Move as u16);
    let shuffle = k.iter().position(|&x| x == Opcode::Shuffle as u16);
    assert!(last_move < shuffle, "{}", text(&c));
    let permanents = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    };
    let e = compile(vec![Effect::Move(permanents, Destination::LibraryShuffled)]);
    assert_eq!(
        e.err().as_deref(),
        Some("engine:shuffle a set of several owners into libraries")
    );
}

/// A shuffled move that is one arm of a simultaneous union batch (the source
/// and a graveyard, CR 608.2f, 701.24a) keeps the moves inside `BATCH_OPEN`..
/// `BATCH_CLOSE` and defers each `SHUFFLE` until after `BATCH_CLOSE`.
#[test]
fn a_shuffled_move_inside_a_batch_defers_shuffle_past_close() {
    let yard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    let batch = Effect::If {
        cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
        then: vec![
            Effect::Move(one(ObjRef::Source), Destination::LibraryShuffled),
            Effect::Move(yard, Destination::LibraryShuffled),
        ],
        otherwise: Vec::new(),
    };
    let c = compile(vec![batch]).expect("compiles");
    let ops: Vec<Opcode> = c
        .ops
        .iter()
        .map(|o| gx_prog::op::Instr::decode(*o).expect("valid op").op)
        .collect();
    let open = ops
        .iter()
        .position(|&o| o == Opcode::BatchOpen)
        .expect("BATCH_OPEN");
    let close = ops
        .iter()
        .position(|&o| o == Opcode::BatchClose)
        .expect("BATCH_CLOSE");
    assert!(
        ops.iter()
            .enumerate()
            .filter(|(_, o)| **o == Opcode::Move)
            .all(|(i, _)| open < i && i < close),
        "moves inside batch: {ops:?}"
    );
    assert!(
        ops.iter()
            .enumerate()
            .filter(|(_, o)| **o == Opcode::Shuffle)
            .all(|(i, _)| i > close),
        "shuffles after BATCH_CLOSE: {ops:?}"
    );
}

/// CR 400.7, 400.7j, 611.2c: "return target creature card from your graveyard
/// to the battlefield; it gains haste until end of turn" puts the continuous
/// effect on the register the return left (`r0`).
#[test]
fn a_returned_permanent_receives_a_continuous_effect() {
    let put = Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(one(ObjRef::Target(0))),
        to: Dest::Battlefield,
        tapped: false,
        controller: PlayerRef::You,
    }));
    let haste = Effect::Continuous(Continuous {
        on: Recipient::Objects(one(ObjRef::TargetBecame(0))),
        changes: vec![Change::GrantKeyword(Keyword::Haste)],
        duration: Duration::EndOfTurn,
    });
    let c = compile(vec![put, haste]).expect("continuous effect on TargetBecame compiles");
    let k = codes(&c);
    let at = |op: Opcode| k.iter().position(|&x| x == op as u16);
    let (put_i, add_i) = (at(Opcode::PutOntoBattlefield), at(Opcode::AddEffect));
    assert!(put_i < add_i && put_i.is_some(), "{}", text(&c));
    let returned = put_i.and_then(|i| c.ops.get(i)).expect("put op");
    let effect = add_i.and_then(|i| c.ops.get(i)).expect("add_effect op");
    assert_eq!(
        effect.b, returned.a,
        "ADD_EFFECT targets the returned register"
    );
}

/// CR 400.7, 400.7j: reading a numeric property of `TargetBecame(0)` after the
/// move emits `GET` on `r0` (the moved object's register).
#[test]
fn a_returned_permanents_power_is_read_after_the_move() {
    let put = Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(one(ObjRef::Target(0))),
        to: Dest::Battlefield,
        tapped: false,
        controller: PlayerRef::You,
    }));
    let gain = Effect::GainLife(
        PlayerSet::One(PlayerRef::You),
        Value::Expr(Box::new(Expr::Of(Prop::Power, ObjRef::TargetBecame(0)))),
    );
    let c = compile(vec![put, gain]).expect("property read of TargetBecame compiles");
    let k = codes(&c);
    let at = |op: Opcode| k.iter().position(|&x| x == op as u16);
    let (put_i, get_i) = (at(Opcode::PutOntoBattlefield), at(Opcode::Get));
    assert!(put_i < get_i && put_i.is_some(), "{}", text(&c));
    let returned = put_i.and_then(|i| c.ops.get(i)).expect("put op");
    let read = get_i.and_then(|i| c.ops.get(i)).expect("get op");
    assert_eq!(read.b, returned.a, "GET reads the returned register");
}

/// CR 400.7: a continuous effect naming `TargetBecame(0)` before target 0
/// moved refuses by name.
#[test]
fn a_continuous_effect_on_target_became_before_the_move_refuses() {
    let haste = Effect::Continuous(Continuous {
        on: Recipient::Objects(one(ObjRef::TargetBecame(0))),
        changes: vec![Change::GrantKeyword(Keyword::Haste)],
        duration: Duration::EndOfTurn,
    });
    let why = compile(vec![haste]).expect_err("no move before continuous effect");
    assert_eq!(why, "compile:object after a move before the move");
}

/// CR 108.3, 400.7e: an object's owner never changes when it moves zones, so
/// `OwnerOf(SourceBecame)` compiles by reading `OWNER` of `ctx.self`;
/// `ControllerOf(SourceBecame)` still refuses.
#[test]
fn owner_of_source_became_compiles_for_dies_trigger() {
    let ret = Body {
        targets: Vec::new(),
        effects: vec![Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(one(ObjRef::SourceBecame)),
            to: Dest::Battlefield,
            tapped: false,
            controller: PlayerRef::OwnerOf(ObjRef::SourceBecame),
        }))],
        ..Default::default()
    };
    let c = routine::compile_trigger(&ret, &Subtypes::default(), Zone::Graveyard)
        .expect("return under owner's control compiles");
    let k = codes(&c);
    assert!(
        k.contains(&(Opcode::Get as u16)) && k.contains(&(Opcode::PutOntoBattlefield as u16)),
        "{}",
        text(&c)
    );

    let shuf = Body {
        targets: Vec::new(),
        effects: vec![Effect::Move(
            one(ObjRef::SourceBecame),
            Destination::LibraryShuffled,
        )],
        ..Default::default()
    };
    let s = routine::compile_trigger(&shuf, &Subtypes::default(), Zone::Graveyard)
        .expect("shuffle into owner's library compiles");
    let sk = codes(&s);
    assert!(
        sk.contains(&(Opcode::Get as u16)) && sk.contains(&(Opcode::Shuffle as u16)),
        "{}",
        text(&s)
    );

    let ctrl = Body {
        targets: Vec::new(),
        effects: vec![Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(one(ObjRef::SourceBecame)),
            to: Dest::Battlefield,
            tapped: false,
            controller: PlayerRef::ControllerOf(ObjRef::SourceBecame),
        }))],
        ..Default::default()
    };
    let why = routine::compile_trigger(&ctrl, &Subtypes::default(), Zone::Graveyard)
        .expect_err("ControllerOf(SourceBecame) stays refused");
    assert_eq!(why, "engine:object after a move not built: operand source");
}

/// CR 611.2e: the IR holds no word of an effect's text, only what it changes,
/// so an effect after a put is not told from one that says the permanent
/// "is" something; none is made part of the entry, and each stays a step after
/// it (the last sentence of the rule: "becomes" and "gains" apply later).
#[test]
fn an_effect_after_a_put_stays_a_step_of_its_own() {
    let put = Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(one(ObjRef::Target(0))),
        to: Dest::Battlefield,
        tapped: false,
        controller: PlayerRef::You,
    }));
    let on_it = |change| {
        Effect::Continuous(Continuous {
            on: Recipient::Objects(one(ObjRef::TargetBecame(0))),
            changes: vec![change],
            duration: Duration::EndOfTurn,
        })
    };
    let c = compile(vec![
        put,
        on_it(Change::GrantKeyword(Keyword::Haste)),
        on_it(Change::LoseKeyword(Keyword::Haste)),
    ])
    .expect("compiles");
    let k = codes(&c);
    let op = |o: Opcode| o as u16;
    assert_eq!(
        k[..k.len() - 2],
        [
            op(Opcode::PutOntoBattlefield),
            op(Opcode::AddEffect),
            op(Opcode::AddEffect)
        ]
    );
}

/// CR 400.7, 608.2c: "when enchanted creature dies, if this card is in your
/// graveyard, you may return it": the condition names the card the source
/// became, found in the graveyard the trigger's event names and counted, and
/// the return after it moves that card.
#[test]
fn a_test_of_the_card_the_source_became_counts_it_in_its_zone() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::Is(
                ObjRef::SourceBecame,
                Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), Filter::Owner(Relation::You)]),
            ),
            then: vec![Effect::May(vec![Effect::Move(
                one(ObjRef::SourceBecame),
                Destination::Hand,
            )])],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    };
    let c = routine::compile_trigger(&b, &Subtypes::default(), Zone::Graveyard)
        .expect("the test of the source's new card compiles");
    let k = codes(&c);
    let at = |op: Opcode| k.iter().position(|&x| x == op as u16);
    let (count, mv) = (at(Opcode::CountSet), at(Opcode::Move));
    assert!(count.is_some() && mv.is_some() && count < mv, "{}", text(&c));
}

/// "Return each other creature card in a graveyard to its owner's hand", with
/// `other` the object the clause leaves out, in a trigger on a move to a
/// graveyard.
fn return_all_but(other: ObjRef) -> Result<Compiled, String> {
    let set = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Not(Box::new(Filter::SameObject(other))),
        ]),
    };
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::Move(set, Destination::Hand)],
        ..Default::default()
    };
    routine::compile_trigger(&b, &Subtypes::default(), Zone::Graveyard)
}

/// CR 400.7e: "each other card than the one the source became" is the
/// source-card atom negated in the zone's filter: no register holds the card,
/// so no skip is emitted.
#[test]
fn a_set_leaves_out_the_card_the_source_became_by_atom() {
    let c = return_all_but(ObjRef::SourceBecame).expect("compiles");
    let k = codes(&c);
    assert!(!k.contains(&(Opcode::Follow as u16)), "{}", text(&c));
    assert!(k.contains(&(Opcode::Move as u16)), "{}", text(&c));
}

/// CR 400.7, 603.6c: "each other card than the one the event moved" follows
/// the event's subject once per card and skips the loop object that equals it.
#[test]
fn a_set_leaves_out_the_object_the_event_made_by_follow() {
    let c = return_all_but(ObjRef::EventDestination).expect("compiles");
    let k = codes(&c);
    let at = |op: Opcode| k.iter().position(|&x| x == op as u16);
    let (follow, eq, mv) = (at(Opcode::Follow), at(Opcode::Eq), at(Opcode::Move));
    assert!(follow < eq && eq < mv && mv.is_some(), "{}", text(&c));
}

/// CR 603.12, 608.2d: the test that the source is still there moves nothing, so the exile of a
/// "you may exile this. When you do, ..." still has the source as its member.
#[test]
fn a_source_asked_about_is_still_the_one_that_is_moved() {
    let you = PlayerSet::One(PlayerRef::You);
    let then = Body {
        effects: vec![Effect::GainLife(you, Value::Fixed(1))],
        ..Default::default()
    };
    let steps = vec![
        Effect::Move(one(ObjRef::Source), Destination::Exile),
        Effect::Reflexive {
            after: 0,
            body: Box::new(then),
        },
    ];
    let c = compile(vec![Effect::May(steps)]).expect("the question and its trigger compile");
    let k = codes(&c);
    let adds = k.iter().filter(|&&x| x == Opcode::SetAdd as u16).count();
    let asked = k.iter().position(|&x| x == Opcode::ChooseMay as u16);
    let last = k.iter().rposition(|&x| x == Opcode::SetAdd as u16);
    // Once for the test before the question, once for the set that is exiled.
    assert_eq!(adds, 2, "{}", text(&c));
    assert!(asked < last && asked.is_some(), "{}", text(&c));
}

/// CR 702.179b: a player has no speed until something sets it, so a reduction with a floor ends with the
/// lower of the speed it read and its own result: who has none is not given the floor.
#[test]
fn a_speed_reduction_never_gives_speed_to_a_player_who_has_none() {
    let cut = Effect::ReduceSpeed(PlayerRef::You, Value::Fixed(1), Value::Fixed(1));
    let c = compile(vec![cut]).expect("compiles");
    let want = [Opcode::Get, Opcode::Sub, Opcode::Max, Opcode::Min, Opcode::Designate];
    let k = codes(&c);
    let steps: Vec<u16> = (k.iter().copied())
        .filter(|x| want.iter().any(|o| *o as u16 == *x))
        .collect();
    assert_eq!(steps, want.map(|o| o as u16), "{}", text(&c));
}
