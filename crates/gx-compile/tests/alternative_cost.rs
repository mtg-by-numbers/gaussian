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
use gx_ir::casting::{AltCost, Casting};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{
    Body, Destination, Effect, Mana, Players, Recipient, Target, TargetBase, TargetKind,
};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::{casting::flag, filter::prop, op::Opcode, spell::leg, spell_legs};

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

const BF: TargetBase = TargetBase::Object(Zone::Battlefield);

fn alt_card(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost { generic: 1, pips: [0, 0, 0, 1, 0, 0], ..ManaCost::default() }),
        abilities,
        ..Card::default()
    }
}

fn creature_tgt(kind: TargetKind) -> Target {
    Target { kind, filter: Filter::Type(CardType::Creature), players: Players::All }
}

fn spell_ab(targets: Vec<Target>, effects: Vec<Effect>) -> Ability {
    Ability::Spell(Body { targets, effects, ..Default::default() })
}

fn alt_if(k: AltCost, then: Vec<Effect>, otherwise: Vec<Effect>) -> Effect {
    Effect::If { cond: Cond::AltCostPaid(k), then, otherwise }
}

/// CR 702.96, 702.148, 118.9, 601.2c, 903.4: Overload and Cleave compile to
/// `flag::ALTERNATIVE` with target masks, `ALT_PAID` dispatch, and identity.
#[test]
fn overload_and_cleave_compile_masks_dispatch_and_identity() {
    let st = Subtypes::default();
    let dst = |i| Effect::Destroy(ObjSet::One(ObjRef::Target(i)));
    let all = Effect::Destroy(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    });

    let ov = alt_card(vec![
        Ability::Casting(Box::new(Casting::Overload(vec![(None, 3), (Some(Mana::R), 2)]))),
        spell_ab(vec![creature_tgt(TargetKind::UnpaidAltOnly(BF))], vec![alt_if(AltCost::Overload, vec![all], vec![dst(0)])]),
    ]);
    let r = layout::compile(&ov, &st).expect("overload compiles");
    let rec = r.casting.records[0];
    assert_eq!(rec.flags, flag::ALTERNATIVE);
    assert_eq!((rec.pips, rec.unpaid_targets, rec.paid_targets), ([0, 0, 0, 2, 0, 0, 0, 3], 1, 0));
    assert!(r.ops.iter().any(|o| o.opcode == Opcode::Get as u8 && o.c as u8 == prop::ALT_PAID));

    let cl = alt_card(vec![
        Ability::Casting(Box::new(Casting::Cleave(vec![(None, 2), (Some(Mana::W), 1)]))),
        spell_ab(
            vec![
                creature_tgt(TargetKind::Object(Zone::Battlefield)),
                creature_tgt(TargetKind::UnpaidAltOnly(BF)),
                creature_tgt(TargetKind::PaidAltOnly(BF)),
            ],
            vec![
                Effect::Damage { to: Recipient::Target(0), amount: Value::Fixed(1) },
                alt_if(AltCost::Cleave, vec![dst(2)], vec![dst(1)]),
            ],
        ),
    ]);
    let r = layout::compile(&cl, &st).expect("cleave compiles");
    let rec = r.casting.records[0];
    assert_eq!((rec.unpaid_targets, rec.paid_targets, r.identity), (2, 4, (1 << 0) | (1 << 3)));
}

/// Misplaced `UnpaidAltOnly` / `PaidAltOnly` targets and duplicate alt costs refuse.
#[test]
fn misplaced_alt_targets_and_duplicate_alt_costs_refuse() {
    let st = Subtypes::default();
    let (u, p) = (creature_tgt(TargetKind::UnpaidAltOnly(BF)), creature_tgt(TargetKind::PaidAltOnly(BF)));
    let d0 = Effect::Destroy(ObjSet::One(ObjRef::Target(0)));
    let ov = |n| Ability::Casting(Box::new(Casting::Overload(vec![(None, n)])));
    let cl = |n| Ability::Casting(Box::new(Casting::Cleave(vec![(None, n)])));
    let err = |abs| layout::compile(&alt_card(abs), &st).unwrap_err();

    assert_eq!(
        err(vec![spell_ab(vec![u.clone()], vec![alt_if(AltCost::Overload, vec![], vec![d0.clone()])])]),
        "compile:alt target without alternative cost"
    );
    assert_eq!(err(vec![cl(2), spell_ab(vec![p], vec![d0.clone()])]), "compile:alt target outside paid branch");
    assert_eq!(
        err(vec![ov(2), spell_ab(vec![u.clone()], vec![alt_if(AltCost::Overload, vec![d0.clone()], vec![d0.clone()])])]),
        "compile:alt target outside unpaid branch"
    );
    assert_eq!(err(vec![ov(2), cl(3)]), "engine:alternative cost");
    let trig = Ability::Triggered {
        event: TriggerEvent::ZoneChange { from: None, to: Zone::Battlefield, objects: Filter::SameObject(ObjRef::Source) },
        body: Body { targets: vec![u], effects: vec![d0], ..Default::default() },
    };
    assert_eq!(err(vec![trig]), "compile:alt target outside a spell");
}

/// CR 118.3, 118.9, 601.2b: empty (`{0}`), sacrifice, discard, life, and move
/// alternative costs compile to `flag::ALTERNATIVE` with the matching leg.
#[test]
fn empty_sacrifice_discard_life_and_move_alternative_costs_compile() {
    let free = row(&alternative(vec![])).unwrap().records[0];
    assert_eq!((free.flags, free.pips, free.alt.kind, free.alt.n), (flag::ALTERNATIVE, [0; 8], 0, 0));

    let sac = row(&alternative(vec![CostPart::Sacrifice { set: tap_set(), count: 2 }])).unwrap().records[0];
    assert_eq!((sac.flags, sac.pips, sac.alt.kind, sac.alt.n), (flag::ALTERNATIVE, [0; 8], leg::SACRIFICE, 2));

    let disc = row(&alternative(vec![CostPart::Discard { count: 1, filter: Filter::Any, random: false }])).unwrap().records[0];
    assert_eq!((disc.flags, disc.alt.kind, disc.alt.n), (flag::ALTERNATIVE, leg::DISCARD, 1));

    let life = row(&alternative(vec![CostPart::PayLife(Value::Fixed(3))])).unwrap().records[0];
    assert_eq!((life.flags, life.alt.kind, life.alt.n), (flag::ALTERNATIVE, leg::LIFE, 3));

    let bounce = row(&alternative(vec![
        CostPart::Mana(ManaCost { pips: [0, 1, 0, 0, 0, 0], ..ManaCost::default() }),
        CostPart::Move { set: tap_set(), count: 1, to: Destination::Hand },
    ])).unwrap().records[0];
    assert_eq!((bounce.pips, bounce.alt.kind, bounce.alt.n), ([0, 1, 0, 0, 0, 0, 0, 0], leg::MOVE, 1));

    let bf_exile = row(&alternative(vec![
        CostPart::Move { set: tap_set(), count: 1, to: Destination::Exile },
    ])).unwrap().records[0];
    assert_eq!((bf_exile.alt.kind, bf_exile.alt.n), (leg::MOVE_EXILE, 1));

    let hand_set = ObjSet::Zone { zone: Zone::Hand, players: Some(PlayerSet::One(PlayerRef::You)), filter: Filter::Any };
    let ex_hand = row(&alternative(vec![
        CostPart::Move { set: hand_set, count: 1, to: Destination::Exile },
    ])).unwrap().records[0];
    assert_eq!((ex_hand.alt.kind, ex_hand.alt.n), (spell_legs::EXILE_FROM_HAND, 1));

    let gy_set = ObjSet::Zone { zone: Zone::Graveyard, players: Some(PlayerSet::One(PlayerRef::You)), filter: Filter::Any };
    let ex_gy = row(&alternative(vec![
        CostPart::Move { set: gy_set.clone(), count: 2, to: Destination::Exile },
    ])).unwrap().records[0];
    assert_eq!((ex_gy.alt.kind, ex_gy.alt.n), (spell_legs::EXILE_FROM_GRAVEYARD, 2));

    let ret_gy = row(&alternative(vec![
        CostPart::Move { set: gy_set, count: 1, to: Destination::Hand },
    ])).unwrap().records[0];
    assert_eq!((ret_gy.alt.kind, ret_gy.alt.n), (spell_legs::RETURN_FROM_GRAVEYARD, 1));
}

/// Invalid or multi-leg alternative cost shapes refuse by name.
#[test]
fn invalid_alternative_cost_legs_refuse() {
    // Two non-mana legs refuse.
    let two = alternative(vec![
        CostPart::PayLife(Value::Fixed(1)),
        CostPart::Discard { count: 1, filter: Filter::Any, random: false },
    ]);
    assert_eq!(row(&two).err().as_deref(), Some("engine:alternative cost"));

    // Source sacrifice, zero-count sacrifice, and random discard refuse.
    let self_sac = alternative(vec![CostPart::Sacrifice { set: ObjSet::One(ObjRef::Source), count: 1 }]);
    assert_eq!(row(&self_sac).err().as_deref(), Some("engine:alternative cost"));

    let zero_sac = alternative(vec![CostPart::Sacrifice { set: tap_set(), count: 0 }]);
    assert_eq!(row(&zero_sac).err().as_deref(), Some("engine:alternative cost"));

    let rand_disc = alternative(vec![CostPart::Discard { count: 1, filter: Filter::Any, random: true }]);
    assert_eq!(row(&rand_disc).err().as_deref(), Some("engine:alternative cost"));

    // Source move refuses.
    let self_mv = alternative(vec![CostPart::Move { set: ObjSet::One(ObjRef::Source), count: 1, to: Destination::Hand }]);
    assert_eq!(row(&self_mv).err().as_deref(), Some("engine:alternative cost"));
}
