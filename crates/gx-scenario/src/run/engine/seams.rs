//! The cr2-seams2 hooks on the engine, each shown wired and, with no lane
//! using it, changing nothing: `op ... may` ([`super::may`]), the index,
//! designation and step operands, `ext_answers` on `cast`, the sideboard
//! pile of the deck check and the start-life hook.

use super::*;
use crate::dsl::Seat;
use gx_prog::op::Arg as OpArg;

fn game(text: &str) -> Game<n4::Store> {
    let sc = dsl::parse(text).expect("parses");
    Game::setup(&sc, Mutation::None).expect("sets up")
}

const PLAIN: &str = "scenario t\ncites 608.2d\nsource cr-rule 608.2d\nseats 2\n\
    def \"Quiet Prayer\" instant cost {W} does \"GAIN_LIFE ctx.controller, #1; RET\"\n\
    [setup]\ncard p1 hand \"Quiet Prayer\" as @p\nmana p1 {W}\nturn p1 main1\npriority p1\n";

fn act(seat: u8, verb: Verb, args: Vec<Arg>) -> Action {
    Action {
        seat: Seat(seat),
        verb,
        args,
    }
}

fn word(w: &str) -> Arg {
    Arg::Word(w.to_string())
}

fn life(g: &mut Game<n4::Store>, seat: usize) -> i32 {
    g.g.regions().seats[seat].life
}

/// `GAIN_LIFE p1 3` as an optional op, held at its choice and then answered.
fn gain_may(g: &mut Game<n4::Store>) {
    let a = act(
        0,
        Verb::Op,
        vec![word("GAIN_LIFE"), Arg::Seat(Seat(0)), Arg::Int(3)],
    );
    let (regs, ops, may) = g.operands(&a, Opcode::GainLife).expect("operands");
    assert!(!may);
    let op = Instr::new(Opcode::GainLife, ops[0], ops[1], ops[2])
        .encode()
        .expect("encodes");
    assert_eq!(g.may_op(0, Opcode::GainLife, regs, op), Ok(1));
}

#[test]
fn op_may_is_not_impl_while_no_lane_takes_the_word() {
    let mut g = game(PLAIN);
    let a = act(
        0,
        Verb::Op,
        vec![
            word("GAIN_LIFE"),
            Arg::Seat(Seat(0)),
            Arg::Int(3),
            word("may"),
        ],
    );
    assert!(matches!(g.op(&a), Err(Refusal::NotImpl(_))));
    assert!(g.may.is_none());
}

#[test]
fn an_optional_op_waits_for_its_choice() {
    let mut g = game(PLAIN);
    gain_may(&mut g);
    assert_eq!(life(&mut g, 0), 20, "nothing happens before the choice");
    assert_eq!(g.may.map(|m| m.seat), Some(0));
    assert!(matches!(
        g.decision(Seat(0), "choose", None),
        Observed::Holds
    ));
    // Only the chooser's `choose yes|no` answers it.
    assert!(g.decide(&act(1, Verb::Choose, vec![word("yes")])).is_err());
    assert!(g.decide(&act(0, Verb::Pass, vec![])).is_err());
    assert_eq!(g.decide(&act(0, Verb::Choose, vec![word("yes")])), Ok(1));
    assert!(g.may.is_none());
    assert_eq!(life(&mut g, 0), 23);
    gain_may(&mut g);
    assert_eq!(g.decide(&act(0, Verb::Choose, vec![word("no")])), Ok(1));
    assert_eq!(life(&mut g, 0), 23, "declined: nothing happens");
}

#[test]
fn designation_step_and_index_operands_are_immediates() {
    let mut g = game(PLAIN);
    let ops = |g: &mut Game<n4::Store>, code: Opcode, args: Vec<Arg>| {
        let mut all = vec![word(code.name())];
        all.extend(args);
        g.operands(&act(0, Verb::Op, all), code).map(|(_, o, _)| o)
    };
    let d = ops(
        &mut g,
        Opcode::Designate,
        vec![Arg::Seat(Seat(0)), word("initiative"), Arg::Int(1)],
    );
    assert_eq!(d.expect("designate")[1], OpArg::Imm(1));
    let d = ops(
        &mut g,
        Opcode::Undesignate,
        vec![Arg::Seat(Seat(0)), word("citys-blessing")],
    );
    assert_eq!(d.expect("undesignate")[1], OpArg::Imm(2));
    let s = ops(
        &mut g,
        Opcode::SkipNext,
        vec![Arg::Seat(Seat(0)), word("draw")],
    );
    assert_eq!(s.expect("skip")[1], OpArg::Imm(2));
    let s = ops(
        &mut g,
        Opcode::AddStep,
        vec![Arg::Int(9 | 8 << 8), Arg::Seat(Seat(0))],
    );
    assert_eq!(s.expect("add step")[0], OpArg::Imm(9 | 8 << 8));
    let h = vec![Arg::Seat(Seat(0)), Arg::Int(1)];
    assert_eq!(
        ops(&mut g, Opcode::BasePt, h).expect("index")[2],
        OpArg::Imm(1)
    );
    let bad = ops(
        &mut g,
        Opcode::Designate,
        vec![Arg::Seat(Seat(0)), word("mayor"), Arg::Int(1)],
    );
    assert!(matches!(bad, Err(Refusal::Refused(_))));
    let bad = ops(
        &mut g,
        Opcode::SkipNext,
        vec![Arg::Seat(Seat(0)), word("lunch")],
    );
    assert!(matches!(bad, Err(Refusal::Refused(_))));
}

#[test]
fn cast_asks_the_lanes_first_and_still_casts() {
    let mut g = game(PLAIN);
    let asked = ext::ASKED.with(std::cell::Cell::get);
    let cast = act(0, Verb::Cast, vec![Arg::Handle("p".into())]);
    assert!(g.decide(&cast).is_ok_and(|n| n > 0));
    assert!(ext::ASKED.with(std::cell::Cell::get) > asked);
    assert_eq!(g.stack_len(), 1);
}

const DECKS: &str = "scenario t\ncites 100.4a\nsource cr-rule 100.4a\nseats 4\nformat commander\n\
    def \"Dawn Regent\" legendary creature 2/2 colour W\ndef \"Wide Field\" basic land\n\
    [setup]\ncommander p1 \"Dawn Regent\"\ncard p1 library \"Wide Field\" x 99\nturn p1 main1\n";

#[test]
fn a_sideboard_fact_is_the_deck_checks_sideboard() {
    let mut sc = dsl::parse(DECKS).expect("parses");
    let row = format_row(&sc.format).expect("a row");
    assert_eq!(deck::verdicts(&sc, row, Mutation::None, None)[0], "legal");
    let side = Setup::Ext(dsl::ExtFact {
        group: "game",
        word: deck::SIDEBOARD,
        args: vec![Arg::Seat(Seat(0)), Arg::Name("Wide Field".into())],
    });
    sc.setup.insert(
        0,
        dsl::Lined {
            line: 0,
            item: side,
        },
    );
    // CR 903.5f: a Commander deck has no sideboard.
    assert_ne!(deck::verdicts(&sc, row, Mutation::None, None)[0], "legal");
    // The game skips the line: the setup still builds.
    assert!(Game::<n4::Store>::setup(&sc, Mutation::None).is_ok());
}

#[test]
fn start_life_is_the_rows_with_no_group_active() {
    assert_eq!(Mutation::None.ext_start_life(0, 4, 40), 40);
    assert_eq!(Mutation::PassIgnored.ext_start_life(0, 4, 25), 25);
}
