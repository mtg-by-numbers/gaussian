//! Compiling `Effect::{Tap, Destroy, Move}` over `ObjSet::ChosenUpTo` (CR 608.2d,
//! 608.2c, 400.3, 610.3a): one pick list, one batch, `s0` kept for a later
//! `Moved` read, and an exile until the source leaves. The last test compiles
//! real faces of the pinned release by Oracle id.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Counter, Destination, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, ChosenUpTo, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Opcode, choose_objs};

fn chosen(n: u8) -> ObjSet {
    ObjSet::ChosenUpTo(Box::new(ChosenUpTo {
        player: PlayerRef::You,
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Land)]),
        },
        n,
    }))
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        effects,
        ..Default::default()
    }
}

fn count_moved() -> Effect {
    Effect::Draw(
        PlayerSet::One(PlayerRef::You),
        Value::Count(Box::new(ObjSet::Moved(0))),
    )
}

fn same(b: &Body, want: &str) {
    let got = routine::compile(b, &Subtypes::default()).expect("compiles");
    let want = assemble_text(want).expect("expected text assembles");
    assert_eq!(format!("{:?}", got.ops), format!("{want:?}"));
}

fn refuses(b: &Body, want: &str) {
    let got = routine::compile(b, &Subtypes::default());
    assert_eq!(got.err().as_deref(), Some(want));
}

/// "Return up to two": one `CHOOSE_OBJS`, one `MOVE_SET` to hand.
#[test]
fn move_to_hand_is_one_pick_and_one_move_set() {
    same(
        &body(vec![Effect::Move(chosen(2), Destination::Hand)]),
        "ADD r0, ctx.controller, k10\nCHOOSE_OBJS r1, #0, r0\nMOVE_SET s0, #1, #0\nRET",
    );
}

/// "Any number" is `255 << 8`; the count read after is the set `MOVE_SET` left.
#[test]
fn any_number_move_then_count_reads_the_moved_set() {
    let b = body(vec![
        Effect::Move(chosen(u8::MAX), Destination::Hand),
        count_moved(),
    ]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let text = format!("{:?}", got.ops);
    let want = assemble_text(
        "ADD r0, ctx.controller, k10\nCHOOSE_OBJS r1, #0, r0\nMOVE_SET s0, #1, #8192\n\
         COUNT_SET r0, s0, #1\nDRAW ctx.controller, r0\nRET",
    )
    .expect("assembles");
    assert_eq!(text, format!("{want:?}"));
    assert_eq!(got.words[10], choose_objs::pack(0, u8::MAX, choose_objs::PLAIN));
}

#[test]
fn tap_loops_over_the_pick_in_one_batch() {
    same(
        &body(vec![Effect::Tap(chosen(2))]),
        "ADD r0, ctx.controller, k10\nCHOOSE_OBJS r1, #0, r0\nBATCH_OPEN\n\
         FOR_EACH_IN r2, s0, #6\nTAP r2\nNEXT #3\nBATCH_CLOSE\nRET",
    );
}

#[test]
fn destroy_loops_over_the_pick_in_one_batch() {
    same(
        &body(vec![Effect::Destroy(chosen(2))]),
        "ADD r0, ctx.controller, k10\nCHOOSE_OBJS r1, #0, r0\nBATCH_OPEN\n\
         FOR_EACH_IN r2, s0, #6\nDESTROY r2\nNEXT #3\nBATCH_CLOSE\nRET",
    );
}

/// "You may exile target creature until this leaves" (CR 610.3a, 608.2d): the
/// exile and its return share one `May` whose index is the exile's; the exile
/// is asked first, guarded on the source, and linked to the return routine.
#[test]
fn a_may_exile_until_the_source_leaves_guards_and_links_the_target() {
    let target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let b = Body {
        targets: vec![target],
        effects: vec![Effect::May(vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::ReturnAfter {
                objects: ObjSet::Moved(0),
                until: Box::new(gx_ir::ability::TriggerEvent::source_leaves()),
            },
        ])],
        ..Default::default()
    };
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let text = format!("{:?}", got.ops);
    assert!(text.contains("32572"), "the return routine is linked: {text}");
}

/// Exile any number, return them when the source leaves: nothing is chosen or
/// exiled once the source has left, and one record holds what was exiled.
#[test]
fn exile_until_the_source_leaves_guards_and_holds_the_picks() {
    let b = body(vec![
        Effect::Move(chosen(u8::MAX), Destination::Exile),
        Effect::ReturnAfter {
            objects: ObjSet::Moved(0),
            until: Box::new(gx_ir::ability::TriggerEvent::source_leaves()),
        },
    ]);
    same(
        &b,
        "BASE_PT r0, ctx.self, #2\nADD r0, r0, #1\nJUMP_IF r0, #4\nJUMP #8\n\
         ADD r1, ctx.controller, k10\nCHOOSE_OBJS r2, #0, r1\nMOVE_SET s0, #5, #3\n\
         DELAY #32572, #8, #32896\nRET",
    );
}

/// CR 610.3: a card goes back to the zone it was exiled from, and the return is to the battlefield: the
/// creature cards of a graveyard refuse where the creatures of the battlefield compile.
#[test]
fn a_set_of_a_graveyard_exiled_until_the_source_leaves_refuses() {
    let of = |zone| {
        let set = ObjSet::Zone {
            zone,
            players: None,
            filter: Filter::Type(CardType::Creature),
        };
        let b = body(vec![
            Effect::Move(set, Destination::Exile),
            Effect::ReturnAfter {
                objects: ObjSet::Moved(0),
                until: Box::new(gx_ir::ability::TriggerEvent::source_leaves()),
            },
        ]);
        routine::compile(&b, &Subtypes::default()).map(|_| ())
    };
    assert_eq!(of(Zone::Battlefield), Ok(()));
    assert_eq!(of(Zone::Graveyard), Err("compile:return after".into()));
}

/// "Return any number, creatures you control get +X/+X, X the number returned":
/// the pump reads the moved set before the fill of the creatures reuses `s0`.
#[test]
fn a_pump_by_the_moved_count_is_read_before_s0_is_reused() {
    let amount = Value::Count(Box::new(ObjSet::Moved(0)));
    let b = body(vec![
        Effect::Move(chosen(u8::MAX), Destination::Hand),
        Effect::Continuous(Continuous {
            duration: Duration::EndOfTurn,
            changes: vec![Change::PumpExpr {
                power: amount.clone(),
                toughness: amount,
            }],
            on: Recipient::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
            }),
        }),
    ]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let at = |code: Opcode| {
        got.ops
            .iter()
            .position(|o| o.code() == code as u16)
            .unwrap_or_else(|| panic!("{code:?} missing"))
    };
    let (moved, counted, cleared) = (at(Opcode::MoveSet), at(Opcode::CountSet), at(Opcode::SetOp));
    assert!(moved < counted && counted < cleared, "{moved} {counted} {cleared}");
}

#[test]
fn a_library_move_of_several_cards_refuses() {
    refuses(
        &body(vec![Effect::Move(chosen(2), Destination::LibraryTop)]),
        "engine:chosen up to library order",
    );
}

#[test]
fn a_zero_or_reserved_count_refuses() {
    refuses(&body(vec![Effect::Tap(chosen(0))]), "engine:chosen up to count");
    let got = routine::compile(&body(vec![Effect::Tap(chosen(254))]), &Subtypes::default()).expect("254 compiles");
    assert!(got.words.contains(&choose_objs::pack(0, 254, choose_objs::PLAIN)));
}

#[test]
fn another_chooser_refuses() {
    let ObjSet::ChosenUpTo(mut x) = chosen(2) else {
        unreachable!()
    };
    x.player = PlayerRef::Bound(0);
    refuses(
        &body(vec![Effect::Move(ObjSet::ChosenUpTo(x), Destination::Hand)]),
        "compile:chosen up to player",
    );
}

/// Real faces, by Oracle id, that need these arms.
#[test]
fn real_faces_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("choose_objects_shapes: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release");
    let ix = Index::open(&rel).expect("lowered index");
    let st = Subtypes::default();
    let ids = [
        "b1d43244-38b3-498d-8522-9b4011998a66",
        "cd76e1a4-d6ff-419a-a881-1b77eb6ae581",
        "121f6c96-2911-4ee3-b14e-d3b143eb14c3",
        "d9ecb346-7745-4106-a3e1-c467a3b91ec7",
        "e04f151a-66bb-4bc3-a625-91cd23cb1b18",
        "6bdc4996-f7d9-4dc4-b70a-aa63f6816b1d",
        "cab092f9-b7ff-43b9-935f-310869a4daf8",
    ];
    let mut errs = Vec::new();
    for id in ids {
        let l = ix
            .lower_one(id)
            .expect("read")
            .unwrap_or_else(|| panic!("{id} should lower"));
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        if let Err(e) = gx_compile::layout::compile_lowered(&faces, l.layout, &[], None, &st) {
            errs.push(format!("{id}: {e}"));
        }
    }
    assert!(errs.is_empty(), "compile failures:\n{}", errs.join("\n"));
}

/// "Put a +1/+1 counter on this. When you do, exile target creature until this
/// leaves" (CR 122.1, 603.12, 610.3a): the trigger follows the counter only if
/// one arrived, and its body is a part of its own whose exile is effect 0.
#[test]
fn a_reflexive_exile_until_the_source_leaves_follows_a_counter() {
    let target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let inner = Body {
        targets: vec![target],
        effects: vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::ReturnAfter { objects: ObjSet::Moved(0), until: Box::new(gx_ir::ability::TriggerEvent::source_leaves()) },
        ],
        ..Default::default()
    };
    let part = routine::compile(&inner, &Subtypes::default()).expect("the part compiles");
    assert!(format!("{:?}", part.ops).contains("32572"), "the return routine is linked");
    let b = Body {
        effects: vec![
            Effect::AddCounters {
                on: ObjSet::One(ObjRef::Source),
                counter: Counter::PlusOne,
                count: Value::Fixed(1),
            },
            Effect::Reflexive { after: 0, body: Box::new(inner) },
        ],
        ..Default::default()
    };
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    // COUNT_COUNTERS (34) before and after the counter, then REFLEX (130).
    let n = |code: u16| got.ops.iter().filter(|o| u16::from(o.opcode) == code).count();
    assert_eq!((n(34), n(130)), (2, 1), "{:?}", got.ops);
}

/// CR 603.4, 610.3a: "exile that creature until this leaves" under an
/// intervening "if" (effect 0) exiles each creature of the trigger event's
/// group, guarded on the source, with a return record for each one that reached exile.
#[test]
fn an_event_group_exile_until_the_source_leaves_returns_each_object() {
    use gx_ir::flow::Cond;
    let b = body(vec![
        Effect::Intervening(Cond::All(Vec::new())),
        Effect::Move(ObjSet::EventGroup, Destination::Exile),
        Effect::ReturnAfter { objects: ObjSet::Moved(1), until: Box::new(gx_ir::ability::TriggerEvent::source_leaves()) },
    ]);
    let got = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let text = format!("{:?}", got.ops);
    assert!(text.contains("32572"), "the return routine is linked: {text}");
    let codes: Vec<Opcode> = got
        .ops
        .iter()
        .map(|o| gx_prog::op::Instr::decode(*o).expect("valid op").op)
        .collect();
    for want in [Opcode::ForEachObj, Opcode::CollectNext, Opcode::Exile, Opcode::Delay] {
        assert!(codes.contains(&want), "{want:?} in {codes:?}");
    }
}
