//! Routine compilation for objects picked out of a set and kept (CR 608.2c,
//! 608.2d).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{
    Body, Destination, Effect, KEPT, Pick, PickRule, Players, Recipient, Share, Target, TargetKind,
};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Prop, Zone};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::op::choose_hand;

/// Three target cards; `n` of them are picked and moved to hand, then what
/// `rest` keeps is moved to the graveyard.
fn body(n: i32, at_random: bool, rest: Option<u8>) -> Body {
    let card = Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Any,
        players: Players::All,
    };
    let arms = [0, 1, 2].map(|i| ObjSet::One(ObjRef::Target(i))).to_vec();
    let mut effects = vec![
        Effect::Pick(Box::new(Pick {
            by: PlayerRef::You,
            from: ObjSet::Union(arms),
            n: Some(Value::Fixed(n)),
            up_to: false,
            also: Vec::new(),
            share: gx_ir::effect::Share::Apart,
            whole: None,
            at_random,
            rule: None,
            keep: KEPT,
            rest,
            each: None,
            pile: false,
            votes: false,
        })),
        Effect::Move(ObjSet::Moved(KEPT), Destination::Hand),
    ];
    effects.extend(rest.map(|r| Effect::Move(ObjSet::Moved(r), Destination::Graveyard)));
    Body {
        targets: vec![card.clone(), card.clone(), card],
        effects,
        ..Default::default()
    }
}

fn ops(b: &Body) -> Vec<String> {
    let c = compile(b, &Subtypes::default()).expect("compiles");
    c.ops.iter().map(|o| format!("{o:?}")).collect()
}

fn op(text: &str) -> String {
    format!("{:?}", assemble_text(text).expect("assembles")[0])
}

#[test]
fn a_pick_reads_its_set_once_and_keeps_the_rest_only_when_read() {
    let hand = ops(&body(2, false, None));
    let random = ops(&body(2, true, None));
    assert_eq!(hand.len(), random.len());
    let differ = hand.iter().zip(&random).filter(|(a, b)| a != b).count();
    assert_eq!(differ, 1, "only the pick itself differs");
    let clear = op("SET_OP s0, s0, #0");
    assert!(hand.contains(&clear), "{hand:?}");
    let kept = ops(&body(2, true, Some(KEPT + 64)));
    let minus = op("SET_OP s1, s0, #3");
    assert!(kept.contains(&minus), "{kept:?}");
    assert!(!random.contains(&minus));
}

/// CR 609.3: as many as there are is the engine's to find; the least and the
/// most are the number.
#[test]
fn an_exact_number_is_both_bounds() {
    let word = choose_hand::pack(2, 2, choose_hand::AMONG);
    let c = compile(&body(2, false, None), &Subtypes::default()).expect("compiles");
    assert!(c.words.contains(&word), "{word} in {:?}", c.words);
}

/// CR 101.4: every player picks before anything is done with the picks, which the
/// body of a loop over players cannot say.
#[test]
fn a_pick_in_a_loop_over_players_is_refused() {
    let mut b = body(1, false, None);
    let each = ForEach {
        binding: 0,
        seats: Seats::All,
        body: b.effects,
    };
    b.effects = vec![Effect::ForEachPlayer(Box::new(each))];
    let got = compile(&b, &Subtypes::default());
    assert_eq!(got.expect_err("in a loop"), "engine:each player picks");
}

/// CR 608.2c: a pump of a whole set by the number picked reads the picks before the fill of
/// that set takes their register.
#[test]
fn a_pump_by_the_number_picked_is_read_before_the_set_is_filled() {
    let picked = Value::Count(Box::new(ObjSet::Moved(KEPT)));
    let mut b = body(2, false, None);
    b.effects.push(Effect::Continuous(Continuous {
        duration: Duration::EndOfTurn,
        changes: vec![Change::PumpExpr {
            power: picked.clone(),
            toughness: picked,
        }],
        on: Recipient::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Permanent,
        }),
    }));
    compile(&b, &Subtypes::default()).expect("the picks are still there");
}

/// CR 608.2c: two picks kept under one number, as two branches of a condition would keep them:
/// a read of the number could not tell which was made.
#[test]
fn a_second_pick_under_one_number_is_refused() {
    let mut b = body(1, false, None);
    let again = b.effects.clone();
    b.effects.extend(again);
    let got = compile(&b, &Subtypes::default());
    assert_eq!(got.expect_err("one number twice"), "engine:pick in two branches");
}

/// CR 608.2c: an exile kept under a number is read by that number, once and outside a loop: the
/// last pass of a loop would leave its own objects alone.
#[test]
fn a_kept_move_is_read_by_its_number_and_refused_in_a_loop() {
    let target = Target {
        kind: TargetKind::Object(Zone::Graveyard),
        filter: Filter::Any,
        players: Players::All,
    };
    let exile = Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile);
    let kept = Effect::Kept(KEPT + 1, Box::new(exile));
    let read = Effect::Move(ObjSet::Moved(KEPT + 1), Destination::Hand);
    let mut b = Body {
        targets: vec![target],
        effects: vec![kept.clone(), read.clone()],
        ..Default::default()
    };
    compile(&b, &Subtypes::default()).expect("the read finds the set");
    b.effects = vec![read.clone()];
    let why = compile(&b, &Subtypes::default()).expect_err("nothing kept");
    assert_eq!(why, "compile:this way set");
    b.effects = vec![Effect::ForEachPlayer(Box::new(ForEach {
        binding: 0,
        seats: Seats::All,
        body: vec![kept, read],
    }))];
    let why = compile(&b, &Subtypes::default()).expect_err("in a loop");
    assert_eq!(why, "engine:kept move in a loop or batch");
}

/// CR 608.2d: a rule for all the picks is the second operand of the pick, its limit a number or a
/// register. A least number stands beside different powers alone: a pick of another rule could end
/// too short.
#[test]
fn the_rule_of_a_pick_is_an_operand_of_it() {
    let with = |rule: PickRule, up_to: bool| {
        let mut b = body(2, false, None);
        if let Effect::Pick(x) = &mut b.effects[0] {
            (x.rule, x.up_to) = (Some(rule), up_to);
        }
        compile(&b, &Subtypes::default()).map(|c| {
            let hand = gx_prog::op::Opcode::ChooseHand as u8;
            c.ops.iter().find(|o| o.opcode == hand).map(|o| o.b)
        })
    };
    use choose_hand::rule;
    let total = |n| PickRule::TotalAtMost(Prop::ManaValue, n);
    let power = PickRule::Different(Prop::Power);
    let read = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Any,
    }));
    assert_eq!(with(power.clone(), true), Ok(Some(rule::DIFFERENT_POWER)));
    assert_eq!(with(power, false), Ok(Some(rule::DIFFERENT_POWER)));
    let four = rule::pack(rule::TOTAL_MANA_VALUE, 4);
    assert_eq!(with(total(Value::Fixed(4)), true), Ok(Some(four)));
    let w = with(total(read), true).expect("compiles").expect("a pick");
    assert_eq!(w & 15, rule::TOTAL_MANA_VALUE | rule::REG);
    assert!(with(total(Value::Fixed(4)), false).is_err());
    assert!(with(PickRule::DifferentNames, false).is_err());
    assert_eq!(rule::unpack(rule::pack(rule::TOTAL_POWER, -3)), (rule::TOTAL_POWER, -3));
}

/// CR 101.4, 608.2c: a pick each player makes keeps everybody's picks in one set, and what nobody
/// picked in another; it may pick from several sets.
#[test]
fn a_pick_by_each_player_joins_the_picks() {
    let mut b = body(1, false, Some(KEPT + 64));
    let Some(Effect::Pick(x)) = b.effects.first_mut() else {
        panic!("a pick first");
    };
    x.each = Some((Seats::All, 0));
    let got = ops(&b);
    for line in ["SET_OP s0, s2, #2", "SET_OP s1, s0, #3"] {
        assert!(got.contains(&op(line)), "{line} in {got:?}");
    }
    let Some(Effect::Pick(x)) = b.effects.first_mut() else {
        panic!("a pick first");
    };
    x.also = vec![x.from.clone()];
    x.rest = None;
    b.effects.truncate(2);
    // What is picked is offered no more, unless it may be chosen for each kind it is of.
    let gone = op("SET_OP s2, s1, #3");
    assert!(ops(&b).contains(&gone), "{:?}", ops(&b));
    let Some(Effect::Pick(x)) = b.effects.first_mut() else {
        panic!("a pick first");
    };
    x.share = Share::Again;
    assert!(!ops(&b).contains(&gone), "{:?}", ops(&b));
    let Some(Effect::Pick(x)) = b.effects.first_mut() else {
        panic!("a pick first");
    };
    x.share = Share::Most;
    x.also = vec![x.from.clone(), x.from.clone()];
    let got = compile(&b, &Subtypes::default());
    assert_eq!(got.expect_err("three kinds"), "engine:pick of the most of several kinds");
}
