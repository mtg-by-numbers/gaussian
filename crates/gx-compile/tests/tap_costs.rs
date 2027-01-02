//! Tap costs as engine legs (`gx_compile::layout`, CR 602.2b, 702.122a):
//! `CostPart::TapUntapped` carries `leg::TAP_UNTAPPED` with the count as its
//! number, and crew's `CostPart::TapPower` carries `leg::TAP_POWER` with the
//! total power. The set's filter compiles as the sacrifice arm's does, and a
//! crew leg drops the "not the source" atom because the leg itself never
//! takes the source (CR 702.122a). Hand-built IR only.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile};
use gx_compile::layout::compile as compile_card;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart, PowerTap};
use gx_ir::effect::{Body, Effect, KeywordAct, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::leg;

/// A shared battlefield set of permanents passing `f`.
fn zone(f: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, f]),
    }
}

/// "Gain 1 life", the body of an invented activated ability.
fn gain_one() -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    }
}

/// The crew body: the source becomes an artifact creature until end of turn.
fn crew_body() -> Body {
    let add = |t: CardType| {
        Change::Cda(Box::new(Cda {
            change: CdaChange::AddTypes(vec![t]),
            cda: false,
        }))
    };
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Continuous(Continuous {
            duration: gx_ir::continuous::Duration::EndOfTurn,
            changes: vec![add(CardType::Artifact), add(CardType::Creature)],
            on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
        })],
        ..Default::default()
    }
}

fn activated(cost: Cost, body: Body, sorcery: bool) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost,
            limits: Limits {
                any_player: false,
                sorcery,
                once_each_turn: false,
                cond: None,
                ..Limits::default()
            },
            body,
        }],
        ..Card::default()
    }
}

/// The crew set's filter: creatures you control, other than the source, not
/// tapped.
fn crew_filter() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        Filter::Not(Box::new(Filter::Tapped)),
    ])
}

/// CR 602.2b: "tap three untapped Zombies you control" is one leg of three,
/// its filter the set's own ("not tapped" included).
#[test]
fn a_counted_tap_cost_is_one_leg() {
    let f = Filter::AllOf(vec![
        Filter::Subtype("Zombie".to_owned()),
        Filter::Controller(Relation::You),
    ]);
    let cost = Cost {
        parts: vec![CostPart::TapUntapped {
            count: 3,
            set: zone(Filter::AllOf(vec![
                Filter::Subtype("Zombie".to_owned()),
                Filter::Controller(Relation::You),
            ])),
        }],
    };
    let st = Subtypes::default();
    let row = compile_card(&activated(cost, gain_one(), true), &st).expect("compiles");
    let ab = &row.abilities[0];
    assert!(!ab.tap, "the source's own {{T}} is not part of this cost");
    assert!(ab.sorcery);
    assert_eq!(
        ab.legs,
        vec![gx_prog::spell::Leg {
            kind: leg::TAP_UNTAPPED,
            n: 3,
            filter: compile(&Filter::AllOf(vec![Filter::Permanent, f]), Site::Other, &st)
                .expect("the filter compiles"),
        }]
    );
}

/// CR 702.122a: crew 3 is the any-number power leg, and the body's type
/// change compiles to a continuous effect.
#[test]
fn crew_is_a_power_leg_with_its_effect() {
    let cost = Cost {
        parts: vec![CostPart::TapPower {
            power: 3,
            set: zone(crew_filter()),
            of: PowerTap::Crew,
        }],
    };
    let st = Subtypes::default();
    let row = compile_card(&activated(cost, crew_body(), false), &st).expect("compiles");
    let ab = &row.abilities[0];
    assert!(!ab.sorcery, "crew may be activated any time (CR 702.122a)");
    // The leg's filter has no "not the source" atom: the leg excludes the
    // source itself (CR 702.122a, 109.2).
    let f = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::Tapped)),
    ]);
    assert_eq!(
        ab.legs,
        vec![gx_prog::spell::Leg {
            kind: leg::TAP_POWER,
            n: 3,
            filter: compile(&Filter::AllOf(vec![Filter::Permanent, f]), Site::Other, &st)
                .expect("the filter compiles"),
        }]
    );
    let ops: Vec<Opcode> = ab
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect();
    assert!(
        ops.contains(&Opcode::AddEffect),
        "the type change compiles to ADD_EFFECT: {ops:?}"
    );
}

/// CR 702.171a: saddle's leg is crew's under its own kind, the one that no crewing bonus counts for,
/// and its source is then designated saddled.
#[test]
fn saddle_is_a_power_leg_of_its_own_kind() {
    let part = |of| CostPart::TapPower { power: 3, set: zone(crew_filter()), of };
    let body = |act| Body { effects: vec![Effect::KeywordAct(Box::new(act))], ..Body::default() };
    let st = Subtypes::default();
    let row = |of, act| {
        let cost = Cost { parts: vec![part(of)] };
        compile_card(&activated(cost, body(act), true), &st).expect("compiles")
    };
    let saddled = KeywordAct::Become(gx_ir::filter::Designation::Saddled, ObjSet::One(ObjRef::Source));
    let (saddle, crew) = (row(PowerTap::Saddle, saddled.clone()), row(PowerTap::Crew, KeywordAct::BecomeCrewed));
    let (s, c) = (&saddle.abilities[0].legs[0], &crew.abilities[0].legs[0]);
    assert_eq!((s.kind, s.n), (gx_prog::spell_legs::TAP_POWER_SADDLE, 3));
    assert_eq!((c.kind, &c.filter), (leg::TAP_POWER, &s.filter));
    // CR 702.122b, 702.171c: the cost of an ability that is neither crews and saddles nothing.
    let plain = row(PowerTap::Neither, saddled);
    assert_eq!(plain.abilities[0].legs[0].kind, gx_prog::spell_legs::TAP_POWER_PLAIN);
}

/// A tap leg draws from a shared battlefield zone the activator controls;
/// any other set refuses `engine:cost tap`.
#[test]
fn a_tap_cost_of_another_set_is_refused() {
    for set in [
        ObjSet::One(ObjRef::Source),
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: Some(PlayerSet::Opponents(PlayerRef::You)),
            filter: crew_filter(),
        },
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players: None,
            filter: crew_filter(),
        },
    ] {
        let cost = Cost {
            parts: vec![CostPart::TapPower { power: 3, set, of: PowerTap::Neither }],
        };
        assert_eq!(
            compile_card(&activated(cost, gain_one(), false), &Subtypes::default())
                .err()
                .as_deref(),
            Some("engine:cost tap")
        );
    }
}

/// CR 107.3a, 602.2b: a tap of X is one `TAP_UNTAPPED_X` leg whose X is
/// announced; a mana ability announces nothing (CR 605.3b) and refuses it.
#[test]
fn a_tap_of_x_is_one_announcing_leg() {
    let tap = || {
        CostPart::times_x(CostPart::TapUntapped {
            count: 1,
            set: zone(Filter::Type(CardType::Artifact)),
        })
    };
    let st = Subtypes::default();
    let gain = Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::X);
    let body = |e| Body {
        effects: vec![e],
        ..Default::default()
    };
    let cost = Cost { parts: vec![tap()] };
    let row = compile_card(&activated(cost, body(gain), false), &st).expect("compiles");
    let legs = &row.abilities[0].legs;
    assert_eq!(
        legs.iter().map(|l| (l.kind, l.n)).collect::<Vec<_>>(),
        vec![(gx_prog::spell_legs::TAP_UNTAPPED_X, 1)]
    );
    let cost = Cost {
        parts: vec![CostPart::Tap, tap()],
    };
    let mana = Effect::AddMana(vec![(gx_ir::effect::Mana::R, 1)]);
    let err = compile_card(&activated(cost, body(mana), false), &st).err();
    assert_eq!(err.as_deref(), Some("engine:activated X"));
}

/// CR 107.3a, 602.2b, 701.21a: a sacrifice of X is one `SACRIFICE_X` leg whose X
/// is announced; "another" is refused, and a mana ability refuses it too.
#[test]
fn a_sacrifice_of_x_is_one_announcing_leg() {
    let part = |set| CostPart::times_x(CostPart::Sacrifice { set, count: 1 });
    let st = Subtypes::default();
    let gain = Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::X);
    let body = |e| Body {
        effects: vec![e],
        ..Default::default()
    };
    let cost = Cost {
        parts: vec![part(zone(Filter::Type(CardType::Artifact)))],
    };
    let row = compile_card(&activated(cost, body(gain.clone()), false), &st).expect("compiles");
    let legs = &row.abilities[0].legs;
    assert_eq!(
        legs.iter().map(|l| (l.kind, l.n)).collect::<Vec<_>>(),
        vec![(gx_prog::spell_legs::SACRIFICE_X, 1)]
    );
    let other = Filter::Not(Box::new(Filter::SameObject(gx_ir::filter::ObjRef::Source)));
    let cost = Cost {
        parts: vec![part(zone(other))],
    };
    let err = compile_card(&activated(cost, body(gain), false), &st).err();
    assert_eq!(err.as_deref(), Some("engine:cost sacrifice X"));
}
