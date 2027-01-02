//! A player kept by a delayed trigger (CR 603.7c): the creating routine reads it
//! into a register as the trigger is made and `DELAY` keeps it; the body reads
//! it as `ctx.event_a`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile as compile_card;
use gx_compile::routine::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{DelayedTrigger, Followed, Step, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::delayed;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx, Instr, Opcode};

fn decode(ops: &[Op]) -> Vec<Instr> {
    ops.iter().map(|o| Instr::decode(*o).expect("decodes")).collect()
}

fn keeping(player: Option<PlayerRef>, subject: Option<u8>) -> Body {
    let draw = Effect::DrawUpTo { player: PlayerRef::Held, n: Value::Fixed(2) };
    Body {
        effects: vec![Effect::DelayedTrigger(Box::new(DelayedTrigger {
            event: TriggerEvent::Step { step: Step::Upkeep, players: PlayerSet::All },
            body: Body { effects: vec![draw], ..Default::default() },
            subject: subject.map(Followed::Target),
            once: true,
            next: true,
            hold: None,
            player,
            number: None,
            first: false,
            waits: None,
            combat: false,
        }))],
        ..Default::default()
    }
}

#[test]
fn the_kept_player_rides_in_the_delay_key_and_a_named_subject_refuses() {
    let c = compile(&keeping(Some(PlayerRef::You), None), &Subtypes::default()).expect("compiles");
    let key = decode(&c.ops).iter().find(|i| i.op == Opcode::Delay).map(|i| i.args[2]);
    let Some(Arg::Imm(k)) = key else { panic!("a DELAY with a key: {key:?}") };
    assert!(delayed::player_of(k).is_some() && k & delayed::ONCE != 0, "key {k:#x}");
    let e = compile(&keeping(Some(PlayerRef::You), Some(0)), &Subtypes::default()).expect_err("refuses");
    assert_eq!(e, "engine:held player");
}

/// The whole real card compiles: one of its two delayed triggers keeps a
/// player, and that one's row asks `ctx.event_a`.
#[test]
fn the_real_counterspell_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("delayed_player: SKIP: {}", ogram::ABSENT);
        return;
    };
    let idx = Index::open(&Release::open(&dir).expect("release opens")).expect("index opens");
    let card = idx.lower_one("ab1cc360-b9de-48d9-9983-4dfe4a7d2a37").expect("ok").expect("lowers");
    let row = compile_card(&card.card, &Subtypes::default()).expect("compiles");
    let keys: Vec<u16> = decode(&row.ops)
        .iter()
        .filter(|i| i.op == Opcode::Delay)
        .filter_map(|i| if let Arg::Imm(k) = i.args[2] { Some(k) } else { None })
        .collect();
    assert_eq!(keys.len(), 2);
    assert_eq!(keys.iter().filter(|&&k| delayed::player_of(k).is_some()).count(), 1);
    assert!(row.triggers.iter().any(|t| decode(&t.ops)
        .iter()
        .any(|i| i.op == Opcode::ChooseValue && i.args[2] == Arg::Ctx(Ctx::EventA))));
}

/// CR 603.7c, 608.2h: a kept number is read as the trigger is made and rides in the `DELAY` key;
/// only a trigger on a step keeps one, for another event has an amount of its own.
#[test]
fn a_kept_number_rides_in_the_delay_key_of_a_step_alone() {
    let made = |event, player| {
        let mana = Effect::AddManaCounted {
            mana: gx_ir::effect::Mana::C,
            per: 1,
            count: Value::Expr(Box::new(gx_ir::arith::Expr::EventAmount)),
        };
        let body = Body {
            effects: vec![Effect::DelayedTrigger(Box::new(DelayedTrigger {
                event,
                body: Body { effects: vec![mana], ..Default::default() },
                subject: None,
                once: true,
                next: true,
                hold: None,
                player,
                number: Some(Value::Fixed(3)),
                first: false,
                waits: None,
                combat: false,
            }))],
            ..Default::default()
        };
        compile(&body, &Subtypes::default())
    };
    let main = || TriggerEvent::Step { step: Step::NextMain, players: PlayerSet::One(PlayerRef::You) };
    let c = made(main(), None).expect("compiles");
    let delay = decode(&c.ops).into_iter().find(|i| i.op == Opcode::Delay).expect("a DELAY");
    let Arg::Imm(k) = delay.args[2] else { panic!("a key: {delay:?}") };
    assert!(delayed::number_of(k).is_some() && delayed::player_of(k).is_none(), "key {k:#x}");
    assert_eq!(made(main(), Some(PlayerRef::You)).expect_err("refuses"), "engine:held number");
    assert_eq!(made(TriggerEvent::Attacks(gx_ir::filter::Filter::Any), None).expect_err("refuses"), "engine:held number");
}
