//! The conditions the M1 cards test compile (CR 603.4, 602.5b, 903.7, 202.3):
//! an opponent with more life or more objects and the highest of a set become
//! the trigger row's condition (`cond::OPP_MORE_LIFE`, `OPP_MORE_COUNT`,
//! `HIGHEST_OF`) and, tested again on resolution, a routine of seat and object
//! loops; a count of the opponents with more is an amount; "life at least N
//! over the starting total" is the `REQUIRES_CONTROL` leg with its life flag.
//! The monarch test is a `GET` of the seat's designation (CR 726.2).
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::routine::compile;
use gx_ir::ability::{Ability, ActCond, Limits, Step, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{
    CardType, Filter, PlayerRef, PlayerSet, Prop, Relation, SeatDesignation, Zone,
};
use gx_ir::flow::{Cond, Measure};
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{cond, leg};

/// Creatures on the battlefield "you control".
fn creatures() -> Filter {
    Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::Permanent,
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ])
}

/// Cards in "your" hand.
fn hand() -> Filter {
    Filter::AllOf(vec![
        Filter::Zone(Zone::Hand),
        Filter::Any,
        Filter::Owner(Relation::You),
    ])
}

/// Artifacts on the battlefield, whoever controls them.
fn artifacts() -> Filter {
    Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::Type(CardType::Artifact),
    ])
}

fn gain(v: Value) -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), v)
}

/// A card whose upkeep trigger gains life only if `c` (CR 603.4).
fn trigger_row(c: Cond) -> Result<Row, String> {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::Upkeep,
                players: PlayerSet::One(PlayerRef::You),
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::Intervening(c), gain(Value::Fixed(1))],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn kind_of(c: Cond) -> (u8, i16) {
    let r = trigger_row(c).expect("compiles").triggers[0].cond;
    (r.kind, r.value)
}

#[test]
fn an_opponent_with_more_life_is_a_row_condition() {
    let c = Cond::OpponentHasMore(Measure::Life);
    assert_eq!(kind_of(c), (cond::OPP_MORE_LIFE, 0));
}

#[test]
fn an_opponent_with_more_objects_is_a_row_condition_with_its_filter() {
    let r = trigger_row(Cond::OpponentHasMore(Measure::Count(creatures())))
        .expect("compiles")
        .triggers[0]
        .cond;
    assert_eq!(r.kind, cond::OPP_MORE_COUNT);
    assert_ne!(r.filter, gx_prog::filter::Filter::ANY);
}

#[test]
fn the_highest_of_a_set_is_a_row_condition_with_its_property() {
    let c = Cond::HighestAmong(Prop::ManaValue, artifacts());
    assert_eq!(kind_of(c), (cond::HIGHEST_OF, i16::from(prop::MANA_VALUE)));
}

/// The routine tested again on resolution fits eight registers beside the
/// loops: every count and hand shape compiles.
#[test]
fn the_resolution_routines_compile() {
    for c in [
        Cond::OpponentHasMore(Measure::Life),
        Cond::OpponentHasMore(Measure::Count(creatures())),
        Cond::OpponentHasMore(Measure::Count(hand())),
        Cond::HighestAmong(Prop::ManaValue, artifacts()),
    ] {
        let body = Body {
            targets: Vec::new(),
            effects: vec![Effect::If {
                cond: c.clone(),
                then: vec![gain(Value::Fixed(1))],
                otherwise: Vec::new(),
            }],
            ..Default::default()
        };
        let got = compile(&body, &Subtypes::default());
        assert!(got.is_ok(), "{c:?}: {:?}", got.err());
    }
}

/// A count with no "you" to read for each seat has no player to count for.
#[test]
fn a_measure_with_no_owner_refuses() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::If {
            cond: Cond::OpponentHasMore(Measure::Count(Filter::Type(CardType::Creature))),
            then: vec![gain(Value::Fixed(1))],
            otherwise: Vec::new(),
        }],
        ..Default::default()
    };
    assert_eq!(
        compile(&body, &Subtypes::default()).err(),
        Some("compile:measure count of whom".to_owned())
    );
}

/// CR 603.4: a negation has no kind of its own; the row runs the routine's ops for it.
#[test]
fn a_negated_comparison_is_asked_by_its_own_ops() {
    let c = Cond::Not(Box::new(Cond::OpponentHasMore(Measure::Life)));
    let r = trigger_row(c).expect("compiles");
    assert_eq!(r.triggers[0].cond.kind, cond::TESTED);
}

#[test]
fn a_count_of_opponents_with_more_is_an_amount() {
    for m in [Measure::Life, Measure::Count(hand())] {
        let body = Body {
            targets: Vec::new(),
            effects: vec![gain(Value::Expr(Box::new(Expr::OpponentsWithMore(m))))],
            ..Default::default()
        };
        let got = compile(&body, &Subtypes::default());
        assert!(got.is_ok(), "{:?}", got.err());
    }
}

/// CR 603.4: the count of opponents with fewer is an amount too, and its loop
/// reads the comparison the other way round.
#[test]
fn a_count_of_opponents_with_fewer_is_an_amount() {
    let mut texts = Vec::new();
    for fewer in [false, true] {
        let m = Measure::Count(hand());
        let e = if fewer {
            Expr::OpponentsWithFewer(m)
        } else {
            Expr::OpponentsWithMore(m)
        };
        let body = Body {
            targets: Vec::new(),
            effects: vec![gain(Value::Expr(Box::new(e)))],
            ..Default::default()
        };
        let got = compile(&body, &Subtypes::default()).expect("compiles");
        texts.push(format!("{:?}", got.ops));
    }
    assert_ne!(texts[0], texts[1], "the two loops differ");
}

/// CR 602.5b, 903.7: the activation leg carries the margin over the start.
#[test]
fn the_activation_over_the_starting_life_is_a_flagged_requires_leg() {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits {
                any_player: false,
                sorcery: true,
                once_each_turn: false,
                cond: Some(ActCond::LifeAtLeastAboveStart(7)),
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![gain(Value::Fixed(1))],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let r = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let legs = &r.abilities[0].legs;
    assert_eq!(legs.len(), 1, "{legs:?}");
    assert_eq!(legs[0].kind, leg::REQUIRES_CONTROL);
    assert_eq!(legs[0].n, leg::LIFE_ABOVE_START | 7);
}

/// CR 602.5b: "activate only if this is a creature" is a flagged requires
/// leg whose filter is the source's own test.
#[test]
fn the_source_condition_is_a_flagged_requires_leg_with_a_filter() {
    let card = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits {
                cond: Some(ActCond::SourceMatches(Filter::Type(CardType::Creature))),
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![gain(Value::Fixed(1))],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let r = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let legs = &r.abilities[0].legs;
    assert_eq!(legs.len(), 1, "{legs:?}");
    assert_eq!(legs[0].kind, leg::REQUIRES_CONTROL);
    assert_eq!(legs[0].n, leg::SOURCE_MATCHES);
    assert_ne!(legs[0].filter, gx_prog::filter::Filter::ANY);
}

/// CR 726.2, 726.3, 608.2c: the monarch test reads the controller's
/// designation with a `GET` of `prop::MONARCH`, ahead of the branch.
#[test]
fn the_monarch_test_reads_the_controllers_designation() {
    for c in [
        Cond::Holds(SeatDesignation::Monarch, PlayerRef::You),
        Cond::Not(Box::new(Cond::Holds(
            SeatDesignation::Monarch,
            PlayerRef::You,
        ))),
    ] {
        let body = Body {
            targets: Vec::new(),
            effects: vec![Effect::If {
                cond: c.clone(),
                then: vec![gain(Value::Fixed(4))],
                otherwise: vec![gain(Value::Fixed(1))],
            }],
            ..Default::default()
        };
        let got = compile(&body, &Subtypes::default()).unwrap_or_else(|e| panic!("{c:?}: {e}"));
        let ops: Vec<Instr> = got
            .ops
            .iter()
            .map(|o| Instr::decode(*o).expect("a compiled op decodes"))
            .collect();
        let get = ops
            .iter()
            .find(|i| i.op == Opcode::Get)
            .unwrap_or_else(|| panic!("no GET: {ops:?}"));
        assert_eq!(get.args[2], Arg::Imm(u16::from(prop::MONARCH)), "{ops:?}");
    }
}

/// CR 608.2h: a count bound once, then seven branches each testing it
/// against the next number, compile within the registers ("investigate once
/// for each opponent").
#[test]
fn a_bound_count_ladder_compiles() {
    let mut effects = vec![Effect::BindValue(
        250,
        Value::Expr(Box::new(Expr::OpponentsWithMore(Measure::Count(hand())))),
    )];
    for k in 1..=7 {
        effects.push(Effect::If {
            cond: Cond::Compare(Value::Bound(250), gx_ir::value::Cmp::Ge, Value::Fixed(k)),
            then: vec![gain(Value::Fixed(1))],
            otherwise: Vec::new(),
        });
    }
    let body = Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    };
    let got = compile(&body, &Subtypes::default());
    assert!(got.is_ok(), "{:?}", got.err());
}

/// CR 603.4, 726.2: "at the beginning of your upkeep, if you're the monarch"
/// is a row condition (`cond::MONARCH`) tested when the step begins, and the
/// same test again on resolution, a `GET` of `prop::MONARCH` ahead of the
/// effect.
#[test]
fn the_monarch_as_an_intervening_if_is_a_row_condition() {
    let r = trigger_row(Cond::Holds(SeatDesignation::Monarch, PlayerRef::You)).expect("compiles");
    let t = &r.triggers[0];
    assert_eq!((t.cond.kind, t.cond.value), (cond::MONARCH, 0));
    let ops: Vec<Instr> = t
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes"))
        .collect();
    let get = ops.iter().position(|i| i.op == Opcode::Get);
    let ret = ops.iter().position(|i| i.op == Opcode::Ret);
    assert!(get.is_some() && get < ret, "{ops:?}");
    let get = &ops[get.unwrap_or(0)];
    assert_eq!(get.args[2], Arg::Imm(u16::from(prop::MONARCH)), "{ops:?}");
}

/// Another player's monarchy (CR 603.4, 726.2): the event's player, asked by the routine's own ops.
#[test]
fn another_players_monarchy_as_an_intervening_if_is_asked_by_its_own_ops() {
    let r = trigger_row(Cond::Holds(
        SeatDesignation::Monarch,
        PlayerRef::EventSubject,
    ))
    .expect("compiles");
    assert_eq!(r.triggers[0].cond.kind, cond::TESTED);
}

/// CR 603.4, 726.2: "if there is no monarch" and "if an opponent is the monarch" are the row of the
/// monarchy, its players in the value and its negation in the comparison.
#[test]
fn no_monarch_and_an_opponents_monarchy_are_row_conditions() {
    use cond::monarch;
    use gx_ir::players::{Seats, Who};
    let some = |seats| {
        Cond::SomePlayer(Box::new(Who {
            seats,
            binding: 0,
            cond: Cond::Holds(SeatDesignation::Monarch, PlayerRef::Bound(0)),
        }))
    };
    let row = |k| trigger_row(k).expect("compiles").triggers[0].cond;
    let c = row(some(Seats::Opponents));
    assert_eq!(
        (c.kind, c.value, c.cmp),
        (cond::MONARCH, monarch::OPPONENT, 0)
    );
    let c = row(Cond::Not(Box::new(some(Seats::All))));
    assert_eq!((c.kind, c.value, c.cmp), (cond::MONARCH, monarch::ANY, 1));
}

/// CR 603.4, 102.2: "more life than an opponent" is some opponent with less, "more than each
/// opponent" every one of them, and none level.
#[test]
fn more_than_an_opponent_and_than_each_are_two_rows() {
    use gx_ir::arith::Expr;
    use gx_ir::filter::PlayerSet;
    use gx_ir::flow::Measure;
    use gx_ir::value::{Cmp, Value};
    let fewer = Value::Expr(Box::new(Expr::OpponentsWithFewer(Measure::Life)));
    let mine = Value::Expr(Box::new(Expr::Life(PlayerRef::You)));
    let theirs = PlayerSet::Opponents(PlayerRef::You);
    let most = Value::Expr(Box::new(Expr::AmongPlayers(true, Measure::Life, theirs)));
    let one = Cond::Compare(fewer, Cmp::Ge, Value::Fixed(1));
    let each = Cond::Compare(mine, Cmp::Gt, most);
    for (k, value) in [(one, cond::BEHIND), (each, cond::NONE_LEVEL)] {
        let c = trigger_row(k).expect("compiles").triggers[0].cond;
        assert_eq!((c.kind, c.value), (cond::OPP_MORE_LIFE, value));
    }
}

/// CR 602.5b, 500.4: "activate only if a creature died this turn" is a
/// flagged requires leg: the constant in `n`, the tally and comparison in the
/// filter slot; a tally no lane reads refuses by name.
#[test]
fn the_turn_history_condition_is_a_flagged_requires_leg_with_a_tally() {
    use gx_ir::arith::History;
    use gx_ir::filter::PlayerSet;
    use gx_ir::value::Cmp;
    use gx_prog::spell::tally;
    let card = |history| Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits {
                cond: Some(ActCond::TurnHistory {
                    who: PlayerSet::All,
                    history,
                    cmp: Cmp::Ge,
                    n: 2,
                }),
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![gain(Value::Fixed(1))],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let r = layout::compile(&card(History::CreaturesDied), &Subtypes::default()).expect("compiles");
    let legs = &r.abilities[0].legs;
    assert_eq!(legs.len(), 1, "{legs:?}");
    assert_eq!(legs[0].kind, leg::REQUIRES_CONTROL);
    assert_eq!(legs[0].n, tally::ACT_HISTORY | 2);
    assert_eq!(
        tally::history_of(&legs[0].filter),
        Some((
            tally::CREATURES_DIED | tally::EVERY_SEAT,
            gx_prog::filter::cmp::GE
        ))
    );
    assert!(layout::compile(&card(History::Attacked), &Subtypes::default()).is_err());
}
