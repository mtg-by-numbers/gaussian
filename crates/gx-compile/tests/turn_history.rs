//! "An opponent was dealt N or more damage this turn" compiles (M1P-5c; CR
//! 102.2, 120.3a, 500.4): `Cond::OpponentHistory` becomes a loop over the
//! controller's opponents reading each seat's damage tally (`GET_TALLY`) and
//! comparing it with the number, 1 when some opponent passes. A this-turn
//! tally over every seat ("a creature died this turn", CR 700.4) and some
//! opponent's life loss compile as branch reads and as trigger rows (CR
//! 603.4); "attacked" keeps the raid lane's refusal by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{compile, trigger_cond};
use gx_ir::arith::{Expr, History};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp as gxcmp;
use gx_prog::spell::{self, tally};

/// A body gaining 1 life when some opponent's tally `h` is at least 7.
fn body(h: History) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::OpponentHistory(h, Cmp::Ge, Value::Fixed(7)),
            then: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: Vec::new(),
        }],
    }
}

/// CR 120.3a, 102.2: the damage tally of each opponent is read.
#[test]
fn the_damage_history_reads_each_opponents_tally() {
    let c = compile(&body(History::DamageTaken), &Subtypes::default()).expect("compiles");
    // `GET_TALLY` (0x2D) of tally id 6, `DAMAGE_TAKEN`, inside the seat loop
    // `FOR_EACH_SEAT` (0x08) over the opponents (`#1`).
    let at = |code: u8, b: Option<u8>, c6: bool| {
        c.ops
            .iter()
            .any(|o| o.opcode == code && b.is_none_or(|b| o.b == b.into()) && (!c6 || o.c == 6))
    };
    assert!(at(0x2D, None, true), "{:?}", c.ops);
    assert!(at(0x08, Some(1), false), "{:?}", c.ops);
}

/// "Attacked" is no tally: it keeps the raid lane's refusal by name.
#[test]
fn the_attacked_history_refuses_by_name() {
    let got = compile(&body(History::Attacked), &Subtypes::default()).err();
    assert_eq!(got.as_deref(), Some("engine:m1p raid not built"));
}

/// A body gaining 1 life when `cond` holds.
fn branch(cond: Cond) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond,
            then: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: Vec::new(),
        }],
    }
}

/// A body whose leading intervening "if" is `cond`, then a gain of 1 life.
fn intervening(cond: Cond) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Intervening(cond),
            Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
        ],
    }
}

/// "A creature died this turn": the died tally over the players `p`, at least one.
fn died(p: PlayerSet) -> Cond {
    let e = Expr::TurnHistory(p, History::CreaturesDied);
    Cond::Compare(Value::Expr(Box::new(e)), Cmp::Ge, Value::Fixed(1))
}

/// Whether some op is `GET_TALLY` (0x2D) with tally id `id`.
fn reads(c: &gx_compile::routine::Compiled, id: u16) -> bool {
    c.ops.iter().any(|o| o.opcode == 0x2D && o.c == id)
}

/// CR 700.4, 800.4a: "a creature died this turn" reads every seat's died
/// tally (`EVERY_SEAT`), as a branch and as an intervening "if"'s row.
#[test]
fn a_death_this_turn_reads_every_seats_tally() {
    let st = Subtypes::default();
    let every = tally::CREATURES_DIED | tally::EVERY_SEAT;
    let c = compile(&branch(died(PlayerSet::All)), &st).expect("compiles");
    assert!(reads(&c, every), "{:?}", c.ops);
    let row = trigger_cond(&intervening(died(PlayerSet::All)), &st).expect("row");
    assert_eq!(row, spell::turn_history(every, gxcmp::GE, 1));
    // CR 700.4: the died tally counts by owner, so one player's read is not built.
    let one = compile(&branch(died(PlayerSet::One(PlayerRef::You))), &st).err();
    assert_eq!(one.as_deref(), Some("engine:creatures died by one player"));
}

/// CR 119.3, 102.2, 800.4a: "an opponent lost life this turn" as an
/// intervening "if" is the row over the opponents still in the game.
#[test]
fn an_opponents_loss_is_an_opponent_row() {
    let k = Cond::OpponentHistory(History::LifeLost, Cmp::Ge, Value::Fixed(1));
    let row = trigger_cond(&intervening(k), &Subtypes::default()).expect("row");
    let id = tally::LIFE_LOST | tally::ANY_OPPONENT;
    assert_eq!(row, spell::turn_history(id, gxcmp::GE, 1));
}
