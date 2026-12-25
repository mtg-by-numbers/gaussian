//! A payment of one card from among the cards the controller's mill took
//! (CR 118.12, 608.2c, 701.17a): compiled as one pick list of the milled
//! cards (or none), whose result `Cond::Paid` reads. On main it refused
//! `engine:cost move set`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    routine::compile(
        &Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
        &Subtypes::default(),
    )
}

fn mill(who: PlayerRef) -> Effect {
    Effect::Mill(PlayerSet::One(who), Value::Fixed(3))
}

fn pay(set: ObjSet, count: u8, to: Destination) -> Effect {
    Effect::Pay(Box::new(Pay {
        cost: Cost {
            parts: vec![CostPart::Move { set, count, to }],
        },
    }))
}

fn milled(k: u8) -> ObjSet {
    ObjSet::MovedWhere(k, Box::new(Filter::Type(CardType::Land)))
}

/// "If you don't, put a +1/+1 counter on this": the body's first payment.
fn otherwise() -> Effect {
    Effect::If {
        cond: Cond::Not(Box::new(Cond::Paid(0))),
        then: vec![Effect::AddCounters {
            on: ObjSet::One(ObjRef::Source),
            counter: Counter::PlusOne,
            count: Value::Fixed(1),
        }],
        otherwise: vec![],
    }
}

fn codes(c: &routine::Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

/// CR 118.12, 608.2c: the payment is a pick among the milled cards, up to one,
/// and what it paid is counted for the condition; no `PAY_COST` is asked.
#[test]
fn a_payment_from_the_milled_cards_is_a_pick() {
    let got = compile(vec![
        mill(PlayerRef::You),
        pay(milled(0), 1, Destination::Hand),
        otherwise(),
    ])
    .expect("compiles");
    let k = codes(&got);
    for op in [
        "CHOOSE_HAND r0, #0, r0",
        "MOVE_SET s0, #1, #0",
        "COUNT_SET r0, s0, #0",
    ] {
        let code = assemble_text(op).expect("assembles")[0].code();
        assert!(k.contains(&code), "{op} in {k:?}");
    }
    let ask = assemble_text("PAY_COST r0, #0, #0").expect("assembles")[0].code();
    assert!(!k.contains(&ask), "no yes-or-no is asked: {k:?}");
}

/// Another player's mill, several cards, another destination and a payment
/// that reads no mill keep their refusals.
#[test]
fn the_other_shapes_still_refuse() {
    for e in [
        compile(vec![
            mill(PlayerRef::Target(0)),
            pay(milled(0), 1, Destination::Hand),
        ]),
        compile(vec![
            mill(PlayerRef::You),
            pay(milled(0), 2, Destination::Hand),
        ]),
        compile(vec![
            mill(PlayerRef::You),
            pay(milled(0), 1, Destination::Exile),
        ]),
    ] {
        assert!(e.is_err(), "refuses");
    }
}

/// CR 118.12, 608.2d, 701.9a: "you may discard a card. If you do, ...": one
/// pick list of the hand and a decline, then the discard; no `PAY_COST` ask.
#[test]
fn an_optional_discard_is_one_pick_list() {
    let got = compile(vec![
        Effect::Pay(Box::new(Pay {
            cost: Cost {
                parts: vec![CostPart::Discard {
                    count: 1,
                    filter: Filter::Any,
                    random: false,
                }],
            },
        })),
        Effect::If {
            cond: Cond::Paid(0),
            then: vec![Effect::Draw(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            otherwise: vec![],
        },
    ])
    .expect("compiles");
    let k = codes(&got);
    for op in [
        "CHOOSE_HAND r0, #0, r0",
        "MOVE_SET s0, #3, #4",
        "COUNT_SET r0, s0, #0",
    ] {
        let code = assemble_text(op).expect("assembles")[0].code();
        assert!(k.contains(&code), "{op} in {k:?}");
    }
    let ask = assemble_text("PAY_COST r0, #0, #0").expect("assembles")[0].code();
    assert!(!k.contains(&ask), "no yes-or-no is asked: {k:?}");
}

/// CR 118.12, 608.2d: optional single-object tap, sacrifice, move payments and
/// `Effect::May` around `Sacrifice`/`ChooseMove` compile to one pick list
/// without `PAY_COST` or `CHOOSE_MAY`.
#[test]
fn optional_single_object_picks_avoid_yes_no() {
    use gx_ir::filter::{Relation, Zone};

    let bf = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    };
    let own = |z| ObjSet::Zone {
        zone: z,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    let op = |s| assemble_text(s).unwrap()[0].code();
    let (ask, may) = (
        op("PAY_COST r0, #0, #0"),
        op("CHOOSE_MAY r0, ctx.controller"),
    );
    let (cobj, chand) = (op("CHOOSE_OBJ r0, #0, r0"), op("CHOOSE_HAND r0, #0, r0"));
    // A move of a permanent of any seat (CR 118.12a).
    let cobjs = op("CHOOSE_OBJS r0, #0, r0");
    let (cnt, tap, mset, jnz) = (
        op("COUNT_SET r0, s0, #0"),
        op("TAP r0"),
        op("MOVE_SET s0, #3, #2"),
        op("JUMP_IF_NOT r0, #0"),
    );
    let mv = |set, to| CostPart::Move { set, count: 1, to };
    for (part, want) in [
        (
            CostPart::TapUntapped {
                count: 1,
                set: bf.clone(),
            },
            [cobj, cnt, tap],
        ),
        (
            CostPart::Sacrifice {
                set: bf.clone(),
                count: 1,
            },
            [cobj, mset, cnt],
        ),
        (mv(bf.clone(), Destination::Hand), [cobjs, mset, cnt]),
        (mv(bf.clone(), Destination::Exile), [cobjs, mset, cnt]),
        (
            mv(own(Zone::Graveyard), Destination::Exile),
            [chand, mset, cnt],
        ),
        (mv(own(Zone::Hand), Destination::Exile), [chand, mset, cnt]),
    ] {
        let p = Effect::Pay(Box::new(Pay {
            cost: Cost { parts: vec![part] },
        }));
        let k = codes(&compile(vec![p]).unwrap());
        assert!(
            !k.contains(&ask) && want.iter().all(|w| k.contains(w)),
            "{k:?}"
        );
    }
    let sac = Effect::Sacrifice {
        players: PlayerSet::One(PlayerRef::You),
        set: bf.clone(),
        one: true,
    };
    let draw = Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1));
    let kb = codes(&compile(vec![Effect::May(vec![sac, draw])]).unwrap());
    assert!(!kb.contains(&may) && [cobj, cnt, jnz].iter().all(|w| kb.contains(w)));
    let mv = Effect::ChooseMove {
        player: PlayerRef::You,
        set: bf,
        to: Destination::Hand,
    };
    let km = codes(&compile(vec![Effect::May(vec![mv])]).unwrap());
    assert!(!km.contains(&may) && km.contains(&cobj));
}

/// Issue #4214 (CR 608.2d, 118.12): an "unless" or optional single-object
/// payment with a filter disjunction — `Filter::AnyOf` or `CostPart::OneOf` of
/// the same single-object pick action in one zone — folds into one pick list
/// with `DONE` and no `PAY_COST`; mixed actions or zones keep `PAY_COST`.
#[test]
fn unless_one_of_same_kind_single_object_folds_to_one_pick_list() {
    use gx_ir::filter::{Relation, Zone};
    use gx_ir::keyword::Keyword;

    let op = |s| assemble_text(s).unwrap()[0].code();
    let (ask, cobj, chand) = (
        op("PAY_COST r0, #0, #0"),
        op("CHOOSE_OBJ r0, #0, r0"),
        op("CHOOSE_HAND r0, #0, r0"),
    );
    let (cnt, tap, mdisc) = (
        op("COUNT_SET r0, s0, #0"),
        op("TAP r0"),
        op("MOVE_SET s0, #3, #4"),
    );
    let disc = |f| CostPart::Discard { count: 1, filter: f, random: false };
    let bf = |t| ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Type(t), Filter::Controller(Relation::You)]),
    };
    let one_of = |a, b| CostPart::OneOf(vec![Cost { parts: vec![a] }, Cost { parts: vec![b] }]);
    let unless = |part| vec![
        Effect::Pay(Box::new(Pay { cost: Cost { parts: vec![part] } })),
        Effect::If {
            cond: Cond::Not(Box::new(Cond::Paid(0))),
            then: vec![Effect::Discard(Box::new(gx_ir::discard::Discard::Cards {
                players: PlayerSet::One(PlayerRef::You),
                count: Value::Fixed(2),
                random: false,
            }))],
            otherwise: vec![],
        },
    ];
    let (art, cre) = (Filter::Type(CardType::Artifact), Filter::Type(CardType::Creature));
    let inst_sorc = Filter::AnyOf(vec![
        Filter::Type(CardType::Instant),
        Filter::Type(CardType::Sorcery),
    ]);
    let flying_cre = Filter::AllOf(vec![cre.clone(), Filter::Keyword(Keyword::Flying)]);

    for (part, want) in [
        (disc(Filter::AnyOf(vec![art.clone(), cre.clone()])), [chand, mdisc, cnt]),
        (one_of(disc(art.clone()), disc(cre.clone())), [chand, mdisc, cnt]),
        (one_of(disc(inst_sorc), disc(flying_cre)), [chand, mdisc, cnt]),
        (
            one_of(
                CostPart::Sacrifice { set: bf(CardType::Artifact), count: 1 },
                CostPart::Sacrifice { set: bf(CardType::Creature), count: 1 },
            ),
            [cobj, op("MOVE_SET s0, #3, #2"), cnt],
        ),
        (
            one_of(
                CostPart::TapUntapped { count: 1, set: bf(CardType::Artifact) },
                CostPart::TapUntapped { count: 1, set: bf(CardType::Land) },
            ),
            [cobj, cnt, tap],
        ),
        (
            one_of(
                CostPart::Move { set: bf(CardType::Artifact), count: 1, to: Destination::Hand },
                CostPart::Move { set: bf(CardType::Creature), count: 1, to: Destination::Hand },
            ),
            [op("CHOOSE_OBJS r0, #0, r0"), op("MOVE_SET s0, #1, #0"), cnt],
        ),
    ] {
        let k = codes(&compile(unless(part)).expect("compiles"));
        assert!(!k.contains(&ask) && want.iter().all(|w| k.contains(w)), "{k:?}");
    }

    let gy_art = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: art,
    };
    for part in [
        one_of(CostPart::Sacrifice { set: bf(CardType::Artifact), count: 1 }, disc(Filter::Any)),
        one_of(
            CostPart::Move { set: bf(CardType::Artifact), count: 1, to: Destination::Exile },
            CostPart::Move { set: gy_art, count: 1, to: Destination::Exile },
        ),
    ] {
        assert!(codes(&compile(unless(part)).expect("compiles")).contains(&ask));
    }
}
