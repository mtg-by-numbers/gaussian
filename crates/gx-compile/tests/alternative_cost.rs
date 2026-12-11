//! The casting rows (`gx_compile::casting`): an alternative cost of mana and a
//! tap compiles to one record whose `pips` are the mana part and whose `alt`
//! leg is the tap part (CR 601.2b, 118.9); a second alternative cost on the
//! same face is refused.

gx_alloc::install!();

use gx_compile::casting::{self, Rows};
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect, Mana, Players, Recipient, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::{casting::flag, filter::prop, op::Opcode, spell::leg};

fn tap_set() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    }
}

fn alternative(parts: Vec<CostPart>) -> Casting {
    Casting::AlternativeCost(Box::new(Cost { parts }))
}

fn row(x: &Casting) -> Result<Rows, String> {
    let mut rows = Rows::default();
    casting::row(x, &Subtypes::default(), &mut rows).map(|()| rows)
}

/// CR 601.2b, 118.9: `{W}` or tap four untapped creatures is one record.
#[test]
fn an_alternative_cost_is_one_record() {
    let x = alternative(vec![
        CostPart::Mana(ManaCost {
            pips: [1, 0, 0, 0, 0, 0],
            ..ManaCost::default()
        }),
        CostPart::TapUntapped {
            count: 4,
            set: tap_set(),
        },
    ]);
    let rows = row(&x).unwrap();
    assert_eq!(rows.records.len(), 1);
    let r = rows.records[0];
    assert!(r.alternative());
    assert_eq!(r.flags, flag::ALTERNATIVE);
    assert_eq!(r.pips, [1, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(r.alt.kind, leg::TAP_UNTAPPED);
    assert_eq!(r.alt.n, 4);
}

/// A mana-only alternative cost has no tap leg.
#[test]
fn a_mana_only_alternative_cost_has_no_leg() {
    let x = alternative(vec![CostPart::Mana(ManaCost {
        generic: 2,
        ..ManaCost::default()
    })]);
    let r = row(&x).unwrap().records[0];
    assert!(r.alternative());
    assert_eq!(r.pips, [0, 0, 0, 0, 0, 0, 0, 2]);
    assert_eq!(r.alt.kind, 0);
    assert_eq!(r.alt.n, 0);
}

/// A second alternative cost on one face is refused: one card offers one
/// (CR 118.9a).
#[test]
fn a_second_alternative_cost_is_refused() {
    let x = alternative(vec![CostPart::Mana(ManaCost {
        pips: [1, 0, 0, 0, 0, 0],
        ..ManaCost::default()
    })]);
    let mut rows = Rows::default();
    let st = Subtypes::default();
    casting::row(&x, &st, &mut rows).unwrap();
    assert_eq!(
        casting::row(&x, &st, &mut rows).err().as_deref(),
        Some("engine:alternative cost")
    );
}

/// CR 601.2b, 601.2g, 601.2h: the engine's alternative-cost tap guard tracks
/// sets of up to four tapped permanents, so a leg asking for more is refused
/// by name.
#[test]
fn an_alternative_cost_tapping_more_than_four_is_refused() {
    let x = alternative(vec![
        CostPart::Mana(ManaCost {
            pips: [1, 0, 0, 0, 0, 0],
            ..ManaCost::default()
        }),
        CostPart::TapUntapped {
            count: 5,
            set: tap_set(),
        },
    ]);
    assert_eq!(row(&x).err().as_deref(), Some("engine:alt tap over 4"));
}

fn alt_card(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost {
            generic: 1,
            pips: [0, 0, 0, 1, 0, 0],
            ..ManaCost::default()
        }),
        abilities,
        ..Card::default()
    }
}

/// CR 702.96, 702.148, 118.9, 601.2c, 903.4: Overload and Cleave compile to
/// `flag::ALTERNATIVE` with target masks, `ALT_PAID` dispatch, and identity.
#[test]
fn overload_and_cleave_compile_masks_dispatch_and_identity() {
    const BF: TargetBase = TargetBase::Object(Zone::Battlefield);
    let st = Subtypes::default();
    let tgt = |kind| Target {
        kind,
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let dst = |i| Effect::Destroy(ObjSet::One(ObjRef::Target(i)));
    let all = Effect::Destroy(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    });
    let aif = |then, otherwise| Effect::If {
        cond: Cond::AltCostPaid,
        then,
        otherwise,
    };
    let sp = |targets, effects| {
        Ability::Spell(Body {
            targets,
            effects,
            ..Default::default()
        })
    };

    let ov = alt_card(vec![
        Ability::Casting(Box::new(Casting::Overload(vec![
            (None, 3),
            (Some(Mana::R), 2),
        ]))),
        sp(
            vec![tgt(TargetKind::UnpaidAltOnly(BF))],
            vec![aif(vec![all], vec![dst(0)])],
        ),
    ]);
    let r = layout::compile(&ov, &st).expect("overload compiles");
    let rec = r.casting.records[0];
    assert_eq!(rec.flags, flag::ALTERNATIVE);
    assert_eq!(
        (rec.pips, rec.unpaid_targets, rec.paid_targets),
        ([0, 0, 0, 2, 0, 0, 0, 3], 1, 0)
    );
    assert!(
        r.ops
            .iter()
            .any(|o| o.opcode == Opcode::Get as u8 && o.c as u8 == prop::ALT_PAID)
    );

    let cl = alt_card(vec![
        Ability::Casting(Box::new(Casting::Cleave(vec![
            (None, 2),
            (Some(Mana::W), 1),
        ]))),
        sp(
            vec![
                tgt(TargetKind::Object(Zone::Battlefield)),
                tgt(TargetKind::UnpaidAltOnly(BF)),
                tgt(TargetKind::PaidAltOnly(BF)),
            ],
            vec![
                Effect::Damage {
                    to: Recipient::Target(0),
                    amount: Value::Fixed(1),
                },
                aif(vec![dst(2)], vec![dst(1)]),
            ],
        ),
    ]);
    let r = layout::compile(&cl, &st).expect("cleave compiles");
    let rec = r.casting.records[0];
    assert_eq!(
        (rec.unpaid_targets, rec.paid_targets, r.identity),
        (2, 4, (1 << 0) | (1 << 3))
    );
}

/// Misplaced `UnpaidAltOnly` / `PaidAltOnly` targets and duplicate alt costs refuse.
#[test]
fn misplaced_alt_targets_and_duplicate_alt_costs_refuse() {
    const BF: TargetBase = TargetBase::Object(Zone::Battlefield);
    let st = Subtypes::default();
    let t = |kind| Target {
        kind,
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    };
    let (u, p) = (
        t(TargetKind::UnpaidAltOnly(BF)),
        t(TargetKind::PaidAltOnly(BF)),
    );
    let d0 = Effect::Destroy(ObjSet::One(ObjRef::Target(0)));
    let sp = |targets, effects| {
        Ability::Spell(Body {
            targets,
            effects,
            ..Default::default()
        })
    };
    let aif = |then, otherwise| Effect::If {
        cond: Cond::AltCostPaid,
        then,
        otherwise,
    };
    let ov = |n| Ability::Casting(Box::new(Casting::Overload(vec![(None, n)])));
    let cl = |n| Ability::Casting(Box::new(Casting::Cleave(vec![(None, n)])));
    let err = |abs| layout::compile(&alt_card(abs), &st).unwrap_err();

    assert_eq!(
        err(vec![sp(
            vec![u.clone()],
            vec![aif(vec![], vec![d0.clone()])]
        )]),
        "compile:alt target without alternative cost"
    );
    assert_eq!(
        err(vec![cl(2), sp(vec![p], vec![d0.clone()])]),
        "compile:alt target outside paid branch"
    );
    assert_eq!(
        err(vec![
            ov(2),
            sp(
                vec![u.clone()],
                vec![aif(vec![d0.clone()], vec![d0.clone()])]
            )
        ]),
        "compile:alt target outside unpaid branch"
    );
    assert_eq!(err(vec![ov(2), cl(3)]), "engine:alternative cost");
    let trig = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: vec![u],
            effects: vec![d0],
            ..Default::default()
        },
    };
    assert_eq!(err(vec![trig]), "compile:alt target outside a spell");
}
