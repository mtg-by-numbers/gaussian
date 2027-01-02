//! Compilation of `Effect::PutOntoBattlefieldWithCounters` (CR 110.2a, 122.1,
//! 122.6, 400.6, 608.2c). Invented IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::counter as ids;
use gx_compile::routine::put_counter::flag;
use gx_compile::routine::{assemble_text, compile, compile_trigger};
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::keyword::Keyword;
use gx_ir::library::Library;
use gx_ir::effect::{Recipient, Body, Counter, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::op::{Arg, Instr, Opcode};

fn gy_target() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn put(
    set: ObjSet,
    controller: PlayerRef,
    tapped: bool,
    counter: Counter,
    count: Value,
) -> Effect {
    Effect::PutOntoBattlefieldWithCounters { set, controller, tapped, counter, count }
}

fn body_of(targets: Vec<Target>, effects: Vec<Effect>) -> Body {
    Body { targets, effects, ..Body::default() }
}

fn decode(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> Vec<Instr> {
    ops.iter().map(|&o| Instr::decode(o).unwrap()).collect()
}

fn assert_ops(body: &Body, expect: &str) {
    let c = compile(body, &Subtypes::default()).expect("compiles");
    let want = assemble_text(&format!("{expect}\nRET")).expect("expected text assembles");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"), "{expect}");
}

/// CR 110.2a, 122.6, 400.6: target (you / owner tapped) and source with `X`.
#[test]
fn single_target_and_source_shapes() {
    let t0 = ObjSet::One(ObjRef::Target(0));
    let plus = u16::from(ids::PLUS_ONE) | flag::ENTERING;
    let b1 = body_of(vec![gy_target()], vec![put(t0.clone(), PlayerRef::You, false, Counter::PlusOne, Value::Fixed(2))]);
    assert_ops(&b1, &format!("BATCH_OPEN\nPUT_ONTO_BATTLEFIELD r0, ctx.controller, #0\nADD_COUNTERS r0, #{plus}, #2\nBATCH_CLOSE"));

    let minus = u16::from(ids::MINUS_ONE) | flag::ENTERING;
    let owner = prop::OWNER;
    let b2 = body_of(vec![gy_target()], vec![put(t0, PlayerRef::OwnerOf(ObjRef::Target(0)), true, Counter::MinusOne, Value::Fixed(1))]);
    assert_ops(&b2, &format!("GET r1, r0, #{owner}\nBATCH_OPEN\nPUT_ONTO_BATTLEFIELD r0, r1, #1\nADD_COUNTERS r0, #{minus}, #1\nBATCH_CLOSE"));

    let stun = u16::from(ids::STUN) | flag::ENTERING;
    let b3 = body_of(vec![], vec![put(ObjSet::One(ObjRef::Source), PlayerRef::You, true, Counter::Stun, Value::X)]);
    let c = compile(&b3, &Subtypes::default()).expect("source compiles");
    assert!(c.x && c.library);
    let want = assemble_text(&format!("LOAD r0, ctx.self\nBATCH_OPEN\nPUT_ONTO_BATTLEFIELD r0, ctx.controller, #1\nADD_COUNTERS r0, #{stun}, ctx.x\nBATCH_CLOSE\nRET")).unwrap();
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

/// CR 122.1, 122.1b, 122.6, 608.2f: zone sets (named/keyword + computed count),
/// target unions, and trigger `SourceBecame` under owner.
#[test]
fn zone_set_union_named_keyword_and_source_became() {
    let st = Subtypes::default();
    let gy = ObjSet::Zone { zone: Zone::Graveyard, players: Some(PlayerSet::One(PlayerRef::You)), filter: Filter::Type(CardType::Creature) };
    let lands = Value::Count(Box::new(ObjSet::Zone { zone: Zone::Battlefield, players: None, filter: Filter::Type(CardType::Land) }));
    let plain_id = u16::from(ids::of(Counter::Plain(0), &Subtypes::default()).unwrap()) | flag::ENTERING;
    let zops = decode(&compile(&body_of(vec![], vec![put(gy.clone(), PlayerRef::You, true, Counter::Plain(0), lands)]), &st).unwrap().ops);
    assert!(zops.iter().any(|i| i.op == Opcode::Count));
    assert!(zops.iter().any(|i| i.op == Opcode::BatchOpen));
    assert!(zops.iter().any(|i| i.op == Opcode::ForEachObj));
    assert!(zops.iter().any(|i| i.op == Opcode::PutOntoBattlefield && i.args[2] == Arg::Imm(1)));
    assert!(zops.iter().any(|i| i.op == Opcode::AddCounters && i.args[1] == Arg::Imm(plain_id)));
    assert!(zops.iter().any(|i| i.op == Opcode::BatchClose));

    let kw_id = u16::from(ids::of(Counter::Keyword(0), &Subtypes::default()).unwrap()) | flag::ENTERING;
    let kops = decode(&compile(&body_of(vec![], vec![put(gy, PlayerRef::You, false, Counter::Keyword(0), Value::Fixed(1))]), &st).unwrap().ops);
    assert!(kops.iter().any(|i| i.op == Opcode::AddCounters && i.args[1] == Arg::Imm(kw_id)));

    let union = ObjSet::Union(vec![ObjSet::One(ObjRef::Target(0)), ObjSet::One(ObjRef::Target(1))]);
    let ubody = body_of(vec![gy_target(), gy_target()], vec![put(union, PlayerRef::You, false, Counter::Charge, Value::Fixed(2))]);
    let uops = decode(&compile(&ubody, &st).unwrap().ops);
    assert_eq!(uops.iter().filter(|i| i.op == Opcode::BatchOpen).count(), 1);
    assert_eq!(uops.iter().filter(|i| i.op == Opcode::PutOntoBattlefield).count(), 2);
    assert_eq!(uops.iter().filter(|i| i.op == Opcode::AddCounters).count(), 2);

    let sb = put(ObjSet::One(ObjRef::SourceBecame), PlayerRef::OwnerOf(ObjRef::SourceBecame), false, Counter::PlusOne, Value::Fixed(1));
    let tops = decode(&compile_trigger(&body_of(vec![], vec![sb]), &st, Zone::Graveyard).unwrap().ops);
    assert!(tops.iter().any(|i| i.op == Opcode::Follow));
    assert!(tops.iter().any(|i| i.op == Opcode::PutOntoBattlefield));
    assert!(tops.iter().any(|i| i.op == Opcode::AddCounters));
}

/// Refusals (poison, negative count), follow-up `TargetBecame`, `ForEachPlayer`.
#[test]
fn refusals_follow_up_and_for_each_player() {
    let st = Subtypes::default();
    let t0 = ObjSet::One(ObjRef::Target(0));
    assert!(compile(&body_of(vec![gy_target()], vec![put(t0.clone(), PlayerRef::You, false, Counter::Poison, Value::Fixed(1))]), &st).is_err());
    assert!(compile(&body_of(vec![gy_target()], vec![put(t0.clone(), PlayerRef::You, false, Counter::PlusOne, Value::Fixed(-1))]), &st).is_err());

    let follow = body_of(vec![gy_target()], vec![
        put(t0.clone(), PlayerRef::You, false, Counter::PlusOne, Value::Fixed(1)),
        Effect::Tap(ObjSet::One(ObjRef::TargetBecame(0))),
    ]);
    assert!(decode(&compile(&follow, &st).unwrap().ops).iter().any(|i| i.op == Opcode::Tap));

    let each = body_of(vec![gy_target()], vec![Effect::ForEachPlayer(Box::new(ForEach {
        seats: Seats::All,
        binding: 0,
        body: vec![put(t0, PlayerRef::Bound(0), false, Counter::PlusOne, Value::Fixed(1))],
    }))]);
    let eops = decode(&compile(&each, &st).unwrap().ops);
    assert!(eops.iter().any(|i| i.op == Opcode::ForEachSeat) && eops.iter().any(|i| i.op == Opcode::PutOntoBattlefield));
}

/// CR 611.2e, 614.12, 701.23a: a card found by a search, put with counters while an effect
/// holds as it enters: the effect is added to the found card inside the put's own batch.
#[test]
fn a_found_card_put_with_counters_takes_the_effects_that_hold_as_it_enters() {
    let search = Effect::Library(Box::new(Library::SearchUpTo {
        searcher: PlayerRef::You,
        owner: PlayerRef::You,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Zone(Zone::Library),
        ]),
        max: Value::Fixed(1),
        distinct: false,
        into: 0,
    }));
    let haste = Effect::Continuous(Continuous {
        duration: Duration::Indefinite,
        changes: vec![Change::GrantKeyword(Keyword::Haste)],
        on: Recipient::Objects(ObjSet::Entering(1)),
    });
    let counted = put(ObjSet::Found(0), PlayerRef::You, false, Counter::PlusOne, Value::Fixed(1));
    let body = body_of(vec![], vec![search, counted, haste]);
    let ops = decode(&compile(&body, &Subtypes::default()).expect("compiles").ops);
    let at = |op: Opcode| ops.iter().position(|i| i.op == op).expect("the op is there");
    let put_at = at(Opcode::PutOntoBattlefield);
    let effect_at = at(Opcode::AddEffect);
    assert!(at(Opcode::BatchOpen) < put_at && put_at < at(Opcode::AddCounters));
    assert!(at(Opcode::AddCounters) < effect_at && effect_at < at(Opcode::BatchClose));
    assert_eq!(ops[effect_at].args[1], ops[put_at].args[0], "on the object just put");
}
