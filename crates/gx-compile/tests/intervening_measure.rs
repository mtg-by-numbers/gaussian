//! An intervening "if" that compares a life total or a total power with a
//! number (CR 603.4, 119.1, 208.1) compiles to the trigger row's condition:
//! `cond::LIFE` for "if you have 10 or less life", `cond::EVENT_LIFE` for
//! "if that player has 5 or less life", and `cond::SUM_POWER_AT_LEAST` for
//! "if creatures you control have total power 8 or greater", each with its
//! comparison and number. Another measure (the event amount)
//! still refuses `engine:intervening if Compare`.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp;
use gx_prog::spell::cond;

/// "At the beginning of `players`'s upkeep, if `measure` `op` `n`, you gain 1
/// life."
fn row_of(
    players: PlayerSet,
    measure: Expr,
    op: Cmp,
    n: i32,
) -> Result<gx_prog::spell::Cond, String> {
    let k = Cond::Compare(Value::Expr(Box::new(measure)), op, Value::Fixed(n));
    row_if(players, k)
}

/// The row of the same upkeep trigger under the intervening "if" `k`.
fn row_if(players: PlayerSet, k: Cond) -> Result<gx_prog::spell::Cond, String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::Upkeep,
                players,
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![
                    Effect::Intervening(k),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|r| r.triggers[0].cond)
}

#[test]
fn the_controllers_life_is_a_life_condition() {
    let c = row_of(
        PlayerSet::One(PlayerRef::You),
        Expr::Life(PlayerRef::You),
        Cmp::Le,
        10,
    )
    .expect("compiles");
    assert_eq!((c.kind, c.cmp, c.value), (cond::LIFE, cmp::LE, 10));
}

#[test]
fn that_players_life_is_the_events_seats() {
    let c = row_of(
        PlayerSet::All,
        Expr::Life(PlayerRef::EventSubject),
        Cmp::Le,
        5,
    )
    .expect("compiles");
    assert_eq!((c.kind, c.cmp, c.value), (cond::EVENT_LIFE, cmp::LE, 5));
}

#[test]
fn a_total_power_is_a_power_sum_condition() {
    let yours = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
        ]),
    };
    let c = row_of(
        PlayerSet::One(PlayerRef::You),
        Expr::Sum(Prop::Power, yours),
        Cmp::Ge,
        8,
    )
    .expect("compiles");
    assert_eq!(
        (c.kind, c.cmp, c.value),
        (cond::SUM_POWER_AT_LEAST, cmp::GE, 8)
    );
}

#[test]
fn the_events_amount_still_refuses() {
    assert_eq!(
        row_of(
            PlayerSet::One(PlayerRef::You),
            Expr::EventAmount,
            Cmp::Ge,
            3,
        )
        .err(),
        Some("engine:intervening if reads Le".to_owned())
    );
}

/// CR 119.1, 800.4a, 603.4: "if a player has 13 or less life" is the lowest
/// life total among the players in the game, a row of its own with its
/// comparison and number; its negation, "unless", turns the comparison round.
#[test]
fn the_lowest_life_total_is_its_own_row() {
    let c = row_of(PlayerSet::All, Expr::LowestLife, Cmp::Le, 13).expect("compiles");
    assert_eq!((c.kind, c.cmp, c.value), (cond::LOWEST_LIFE, cmp::LE, 13));
    let c = row_of(PlayerSet::All, Expr::LowestLife, Cmp::Gt, 13).expect("compiles");
    assert_eq!((c.kind, c.cmp, c.value), (cond::LOWEST_LIFE, cmp::GT, 13));
}

/// CR 102.2, 402.3, 800.4a, 603.4: "if an opponent has N or more cards in their
/// graveyard" is a row of its own with the filter read for each opponent, its
/// comparison and number; it compiles as the trigger's "if" and as the
/// routine that tests it again on resolution.
#[test]
fn one_opponents_count_is_its_own_row() {
    let yard = Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), Filter::Owner(Relation::You)]);
    for op in [Cmp::Ge, Cmp::Le, Cmp::Eq] {
        let k = Cond::OpponentCount(yard.clone(), op, Value::Fixed(7));
        let c = row_if(PlayerSet::One(PlayerRef::You), k).expect("compiles");
        assert_eq!((c.kind, c.value), (cond::OPP_COUNT, 7), "{op:?}");
    }
    let mine = Cond::Compare(
        Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter: Filter::Card,
        })),
        Cmp::Le,
        Value::Fixed(1),
    );
    let hand = Filter::AllOf(vec![Filter::Zone(Zone::Hand), Filter::Owner(Relation::You)]);
    let k = Cond::Any(vec![mine, Cond::OpponentCount(hand, Cmp::Le, Value::Fixed(1))]);
    row_if(PlayerSet::One(PlayerRef::You), k).expect("both members compile");
}
