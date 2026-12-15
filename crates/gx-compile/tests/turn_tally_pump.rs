//! A static pump over the controller's own this-turn tally (CR 613.4c, 121.2,
//! 603.6a: "+1/+1 for each card you've drawn this turn") counts it with
//! `COUNT_TURN_TALLY` under the commander-casts word, the tally id in the low
//! byte; a gated tally, another seat's or every seat's refuses, and the
//! opponents' total of a tally (CR 102.2, 119.3) is every seat's less the
//! controller's own. Hand-built IR.

gx_alloc::install!();

use gx_compile::count::{COUNT_CMDR_CASTS, COUNT_CMDR_MV, COUNT_TURN_TALLY};
use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_compile::statics::{Op, PartRow, Scope, row};
use gx_ir::arith::{Expr, History};
use gx_ir::change::Change;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_ir::value::Value;
use gx_prog::spell::tally;

fn read(who: PlayerSet, h: History) -> Value {
    Value::Expr(Box::new(Expr::TurnHistory(who, h)))
}

/// The one layer part of the static pump `n`/`n` on its source.
fn part(n: Value) -> Result<PartRow, String> {
    let s = StaticAbility {
        scope: IrScope::This,
        changes: vec![Change::PumpExpr {
            power: n.clone(),
            toughness: n,
        }],
        cond: None,
    };
    let row = row(&s, &Subtypes::default(), &mut Vec::new())?;
    let [p] = row.parts.as_slice() else {
        panic!("expected one part, got {}", row.parts.len());
    };
    Ok(*p)
}

fn counting(id: u16) -> Result<PartRow, String> {
    Ok(PartRow {
        ext: 0,
        op: Op::ModPtCount(
            COUNT_CMDR_MV | COUNT_CMDR_CASTS | COUNT_TURN_TALLY | u64::from(id),
        ),
        scope: Scope {
            self_only: true,
            ..Scope::default()
        },
    })
}

#[test]
fn a_static_pump_counts_the_cards_drawn_and_the_creatures_entered() {
    let you = || PlayerSet::One(PlayerRef::You);
    assert_eq!(part(read(you(), History::Draws)), counting(tally::DRAWS));
    assert_eq!(
        part(read(you(), History::CreatureEntered)),
        counting(tally::CREATURE_ENTERED)
    );
    assert_eq!(
        part(read(you(), History::LifeLost)),
        counting(tally::LIFE_LOST)
    );
}

/// A tally `act` writes only for a program that reads it, another seat's, the
/// sum of every seat and a mask of seats are no amount a static pump reads.
#[test]
fn every_other_tally_refuses() {
    let you = PlayerSet::One(PlayerRef::You);
    for n in [
        read(you, History::TokensCreated),
        read(you, History::Attacked),
        read(PlayerSet::All, History::Draws),
        read(PlayerSet::One(PlayerRef::Target(0)), History::Draws),
    ] {
        assert!(part(n).is_err());
    }
}

/// CR 102.2, 119.3: the life lost by the opponents is every seat's tally less
/// the controller's.
#[test]
fn the_opponents_total_is_every_seat_less_the_controllers() {
    let total = |who| Box::new(read(who, History::LifeLost));
    let opp = Value::Expr(Box::new(Expr::Sub(
        *total(PlayerSet::All),
        *total(PlayerSet::One(PlayerRef::You)),
    )));
    let b = Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), opp)],
        ..Default::default()
    };
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let gets = |c6: u16| c.ops.iter().filter(|o| o.code() == 0x2D && o.c == c6).count();
    // `GET_TALLY` of `LIFE_LOST` twice: once with `EVERY_SEAT`, once for the seat.
    assert_eq!(gets(tally::LIFE_LOST | tally::EVERY_SEAT), 1, "{:?}", c.ops);
    assert_eq!(gets(tally::LIFE_LOST), 1, "{:?}", c.ops);
}
