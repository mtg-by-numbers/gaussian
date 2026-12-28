//! Compiling `Expr::Performed(i)` and `Expr::Devotion(mask)` (CR 608.2c, 119.3,
//! 121.1, 700.5): "you gain life equal to the life lost this way" reads the
//! difference of every seat's life total (a draw: the cards in every hand)
//! before and after effect `i`; devotion sums the colours' mana symbols over
//! the permanents you control with `GET`'s `PIPS` property.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{Filter, Zone};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value;

fn num(e: Expr) -> Value {
    Value::Expr(Box::new(e))
}

fn compile(effects: Vec<Effect>) -> Result<String, String> {
    let b = Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    };
    let c = routine::compile(&b, &Subtypes::default())?;
    let mut out = String::new();
    gx_prog::op::disassemble(&c.ops, &mut out).expect("disassembles");
    Ok(out)
}

fn opponents() -> PlayerSet {
    PlayerSet::Opponents(PlayerRef::You)
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

/// The ops of `want`, one per line, equal to the compiled routine's (the
/// assembler pads one trailing `RET`).
#[track_caller]
fn same(got: &str, want: &[&str]) {
    let got: Vec<&str> = got.lines().collect();
    assert_eq!(got[..want.len()], *want, "{got:#?}");
}

/// "Each opponent loses X life, where X is devotion to black; you gain life
/// equal to the life lost this way": the life before and after, around the
/// loss, and the difference is the gain.
#[test]
fn a_drain_gains_the_difference_of_the_life_totals() {
    let lose = Effect::LoseLife(opponents(), num(Expr::Devotion(4)));
    let gain = Effect::GainLife(you(), num(Expr::Performed(0)));
    let got = compile(vec![lose, gain]).expect("compiles");
    same(
        &got,
        &[
            // Life before: the sum of every seat in the game still.
            "LOAD r0, #0",
            "FOR_EACH_SEAT r1, #0, #5",
            "GET r2, r1, #6",
            "ADD r0, r0, r2",
            "NEXT #1",
            // Devotion to black (mask 4 in the high byte of the property).
            "LOAD r3, #0",
            "FOR_EACH_OBJ r4, #0, #10",
            "GET r5, r4, #1037",
            "ADD r3, r3, r5",
            "NEXT #6",
            "BATCH_OPEN",
            "FOR_EACH_SEAT r6, #1, #14",
            "LOSE_LIFE r6, r3",
            "NEXT #11",
            "BATCH_CLOSE",
            // Life after: what was lost is the decrease.
            "FOR_EACH_SEAT r1, #0, #19",
            "GET r2, r1, #6",
            "SUB r0, r0, r2",
            "NEXT #15",
            "MAX r0, r0, #0",
            "GAIN_LIFE ctx.controller, r0",
        ],
    );
}

/// "Each opponent draws a card; you draw a card for each card drawn this way":
/// the cards each opponent drew this turn, before and after the draws (CR 121.6: a card that a
/// replacement put into a hand was not drawn; CR 614.6: nor was one that you drew in their place).
#[test]
fn a_draw_counts_the_cards_drawn() {
    let draw = Effect::Draw(opponents(), Value::Fixed(1));
    let mine = Effect::Draw(you(), num(Expr::Performed(0)));
    let got = compile(vec![draw, mine]).expect("compiles");
    same(
        &got,
        &[
            "LOAD r0, #0",
            "FOR_EACH_SEAT r1, #1, #5",
            "GET_TALLY r2, r1, #2",
            "SUB r0, r0, r2",
            "NEXT #1",
            "FOR_EACH_SEAT r3, #1, #8",
            "DRAW r3, #1",
            "NEXT #5",
            "FOR_EACH_SEAT r1, #1, #12",
            "GET_TALLY r2, r1, #2",
            "ADD r0, r0, r2",
            "NEXT #8",
            "MAX r0, r0, #0",
            "DRAW ctx.controller, r0",
        ],
    );
}

/// A life gain read by a later instruction rises: after minus before.
#[test]
fn a_gain_is_read_as_the_rise() {
    let gain = Effect::GainLife(you(), Value::Fixed(2));
    let echo = Effect::GainLife(you(), num(Expr::Performed(0)));
    let got = compile(vec![gain, echo]).expect("compiles");
    let ops: Vec<&str> = got.lines().collect();
    assert_eq!(ops[3], "SUB r0, r0, r2", "before: minus the total");
    assert!(
        got.contains("ADD r0, r0, r2\nNEXT"),
        "after: plus the total\n{got}"
    );
}

/// A body nothing reads the amount of compiles as it always did.
#[test]
fn an_unread_effect_adds_no_reads() {
    let got = compile(vec![Effect::LoseLife(opponents(), Value::Fixed(1))]).expect("compiles");
    assert!(!got.contains("GET") && !got.contains("COUNT"), "{got}");
}

/// A read of an effect that is not a life loss, a life gain or a draw, or of
/// none, refuses by name.
#[test]
fn a_read_of_no_amount_refuses() {
    let read = |i| Effect::GainLife(you(), num(Expr::Performed(i)));
    let mill = Effect::Mill(you(), Value::Fixed(1));
    for effects in [
        vec![mill, read(0)],
        vec![read(0)],
        vec![Effect::GainLife(you(), Value::Fixed(1)), read(3)],
    ] {
        assert_eq!(
            compile(effects).expect_err("refuses"),
            "compile:performed amount"
        );
    }
}

/// "Deals 1 damage to each opponent; you gain life equal to the damage dealt
/// this way": a player's damage lowers life, so the drop in every seat's life
/// total is the amount (CR 120.3a, 608.2c).
#[test]
fn damage_to_players_reads_as_the_life_it_took() {
    let hit = Effect::Damage {
        to: gx_ir::effect::Recipient::Players(opponents()),
        amount: Value::Fixed(1),
    };
    let gain = Effect::GainLife(you(), num(Expr::Performed(0)));
    let got = compile(vec![hit, gain]).expect("compiles");
    let ops: Vec<&str> = got.lines().collect();
    assert_eq!(ops[0], "LOAD r0, #0", "{got}");
    assert!(got.contains("DEAL_DAMAGE ctx.self"), "{got}");
    assert!(got.contains("MAX r0, r0, #0"), "{got}");
    assert!(
        got.ends_with("GAIN_LIFE ctx.controller, r0\nRET\n")
            || got.contains("GAIN_LIFE ctx.controller, r0"),
        "{got}"
    );
}

/// Damage to an object is marked damage, not life: its read still refuses.
#[test]
fn damage_to_a_target_refuses_the_read() {
    let hit = Effect::Damage {
        to: gx_ir::effect::Recipient::Target(0),
        amount: Value::Fixed(1),
    };
    let gain = Effect::GainLife(you(), num(Expr::Performed(0)));
    assert_eq!(
        compile(vec![hit, gain]).expect_err("refuses"),
        "compile:performed amount"
    );
}

/// CR 700.8: "you gain life equal to the size of your party" is one `GET` of
/// the seat's `PARTY` property (25) into the amount.
#[test]
fn a_party_size_is_one_get_of_the_seat() {
    let gain = Effect::GainLife(you(), num(Expr::PartySize(PlayerRef::You)));
    let got = compile(vec![gain]).expect("compiles");
    same(&got, &["GET r0, ctx.controller, #25", "GAIN_LIFE ctx.controller, r0"]);
}

/// "Deals 4 damage to target creature; you gain life equal to the damage dealt
/// this way": the damage marked on the target before and after (CR 120.3e).
#[test]
fn damage_to_a_creature_reads_as_the_damage_it_marked() {
    let hit = Effect::Damage {
        to: Recipient::Target(0),
        amount: Value::Fixed(4),
    };
    let gain = Effect::GainLife(you(), num(Expr::Performed(0)));
    let target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Any,
        players: Players::default(),
    };
    let b = Body {
        targets: vec![target],
        effects: vec![hit, gain],
        ..Default::default()
    };
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let mut got = String::new();
    gx_prog::op::disassemble(&c.ops, &mut got).expect("disassembles");
    let get = format!("GET r3, r0, #{}", gx_prog::filter::prop::DAMAGE);
    assert_eq!(got.matches(&get).count(), 2, "{got}");
    assert!(got.contains("SUB r1, r1, r3") && got.contains("ADD r1, r1, r3"), "{got}");
}

/// CR 309.7: the completed-dungeon count is one `GET` of the seat's `DUNGEONS_DONE`
/// property (36) into the amount.
#[test]
fn a_dungeons_completed_count_is_one_get_of_the_seat() {
    let gain = Effect::GainLife(you(), num(Expr::DungeonsCompleted(PlayerRef::You)));
    let got = compile(vec![gain]).expect("compiles");
    same(&got, &["GET r0, ctx.controller, #36", "GAIN_LIFE ctx.controller, r0"]);
}

fn always() -> gx_ir::flow::Cond {
    gx_ir::flow::Cond::Compare(Value::Fixed(1), gx_ir::value::Cmp::Ge, Value::Fixed(1))
}

fn drew_none() -> gx_ir::flow::Cond {
    gx_ir::flow::Cond::Compare(num(Expr::Performed(0)), gx_ir::value::Cmp::Eq, Value::Fixed(0))
}

fn arm(then: Vec<Effect>) -> Effect {
    Effect::If {
        cond: always(),
        then,
        otherwise: Vec::new(),
    }
}

/// "If ..., draw a card. If you drew no card this way, gain 1 life": the read
/// in the arm names the one step of that arm that has an amount (CR 608.2c), measured around that
/// step alone.
#[test]
fn a_read_in_an_arm_is_of_the_step_before_it() {
    let then = vec![
        Effect::Draw(you(), Value::Fixed(1)),
        Effect::If {
            cond: drew_none(),
            then: vec![Effect::GainLife(you(), Value::Fixed(1))],
            otherwise: Vec::new(),
        },
    ];
    let got = compile(vec![arm(then)]).expect("compiles");
    let at = |s: &str| got.lines().filter(|l| l.starts_with(s)).count();
    assert_eq!(at("GET_TALLY"), 2, "read before and after the draw: {got}");
    let pos = |s: &str| got.lines().position(|l| l.starts_with(s));
    assert!(pos("GET_TALLY") < pos("DRAW") && pos("DRAW") < pos("MAX"), "{got}");
}

/// Two steps before the read have an amount: which one it names is not told, so it refuses.
#[test]
fn a_read_after_two_steps_of_an_arm_refuses() {
    let then = vec![
        Effect::Draw(you(), Value::Fixed(1)),
        Effect::GainLife(you(), Value::Fixed(1)),
        Effect::LoseLife(you(), num(Expr::Performed(0))),
    ];
    assert!(compile(vec![arm(then)]).is_err());
}

/// A read outside the arm, of a step beside another one in it, refuses as before.
#[test]
fn a_read_after_an_arm_of_two_steps_refuses() {
    let then = vec![
        Effect::Draw(you(), Value::Fixed(1)),
        Effect::GainLife(you(), Value::Fixed(1)),
    ];
    let read = Effect::LoseLife(you(), num(Expr::Performed(0)));
    assert!(compile(vec![arm(then), read]).is_err());
}

/// "For each opponent, that player loses 2 life. You gain life equal to the life lost this way": the
/// one step of a loop over players is measured around the whole loop (CR 608.2c), and a draw there
/// by the cards drawn, never by life.
#[test]
fn a_step_in_a_loop_over_players_is_measured_around_the_loop() {
    let each = |step: Effect| {
        Effect::ForEachPlayer(Box::new(gx_ir::players::ForEach {
            binding: 0,
            seats: gx_ir::players::Seats::Opponents,
            body: vec![step],
        }))
    };
    let one = || PlayerSet::One(PlayerRef::Bound(0));
    let gain = || Effect::GainLife(you(), num(Expr::Performed(0)));
    let lost = compile(vec![each(Effect::LoseLife(one(), Value::Fixed(2))), gain()]);
    let lost = lost.expect("compiles");
    let at = |s: &str, got: &str| got.lines().filter(|l| l.contains(s)).count();
    assert_eq!((at("#6", &lost), at("GET_TALLY", &lost)), (2, 0), "{lost}");
    let drew = compile(vec![each(Effect::Draw(one(), Value::Fixed(1))), gain()]);
    let drew = drew.expect("compiles");
    assert_eq!(at("GET_TALLY", &drew), 2, "{drew}");
}

/// CR 700.2a: in a mode, "this way" names an effect by its place in that mode.
#[test]
fn a_mode_reads_the_amount_of_its_own_effect() {
    let mode = |n| {
        let draw = Effect::Draw(you(), Value::Fixed(n));
        (0, vec![draw, Effect::LoseLife(you(), num(Expr::Performed(0)))])
    };
    let modal = gx_ir::modal::Modal {
        modes: vec![mode(1), mode(2)],
    };
    let got = compile(vec![Effect::Modal(Box::new(modal))]).expect("compiles");
    let reads = got.lines().filter(|l| l.starts_with("GET_TALLY")).count();
    assert_eq!(reads, 4, "{got}");
}

/// CR 608.2h: "if you sacrificed a Forest this way" is counted before the sacrifice; one that a
/// "may" can skip counts in a register that no line names before, so that a "no" reads 0.
#[test]
fn what_was_sacrificed_is_counted_before_it_goes() {
    use gx_ir::filter::{CardType, ObjSet};
    let give = || Effect::Sacrifice {
        players: you(),
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Any,
        },
        one: true,
    };
    let lands = || ObjSet::MovedWhere(0, Box::new(Filter::Type(CardType::Land)));
    let gain = || Effect::GainLife(you(), Value::Count(Box::new(lands())));
    let got = compile(vec![give(), gain()]).expect("compiles");
    let at = |s: &str| got.lines().position(|l| l.starts_with(s)).expect(s);
    assert!(at("TEST") < at("MOVE_SET"), "{got}");
    let lose = Effect::LoseLife(you(), Value::Fixed(1));
    let may = compile(vec![Effect::May(vec![lose, give()]), gain()]);
    let may = may.expect("compiles");
    let sum = may.lines().find(|l| l.starts_with("ADD")).expect("counts");
    let count = sum.split([' ', ',']).nth(1).expect("a register");
    let first = may.lines().position(|l| l.contains(count));
    let load = format!("LOAD {count}, #0");
    assert!(may.contains("JUMP"), "a no skips the count: {may}");
    assert_eq!(first, may.lines().position(|l| l == load), "{may}");
}

/// The draws of a part of the players that no count reads are refused, not read as everybody's (CR 614.6).
#[test]
fn a_draw_of_some_other_players_is_refused() {
    for who in [
        PlayerSet::Opponents(PlayerRef::EventSubject),
        PlayerSet::OpponentsExcept(PlayerRef::EventSubject),
    ] {
        let draw = Effect::Draw(who, Value::Fixed(1));
        let gain = Effect::GainLife(you(), num(Expr::Performed(0)));
        assert_eq!(
            compile(vec![draw, gain]).expect_err("refused"),
            "engine:cards drawn this way by some players"
        );
    }
}
