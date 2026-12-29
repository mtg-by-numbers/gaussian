//! Compiling "this ability costs {2} less to activate if an opponent controls
//! three or more artifacts" (CR 601.2f, 118.7): the
//! `gx_ir::cost::CostPart::ManaChange` under that condition part becomes one
//! `gx_prog::spell::leg::REDUCE_IF` leg whose `n` holds the amount in its low
//! byte and the opponent's count in its high byte, and the ability's mana part
//! stays whole (the engine reduces it). A power-up ability's reduction by its
//! source's mana cost (CR 702.193a) is the same leg with an `n` of 0.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, ActCond, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Colour, Filter, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::spell::leg;

fn card(amount: u8, k: u8) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(ManaCost {
                        generic: 5,
                        ..ManaCost::default()
                    }),
                    CostPart::Tap,
                    CostPart::ManaChange {
                        more: false,
                        by: Value::When(
                            Box::new(Cond::OpponentCount(
                                Filter::AllOf(vec![
                                    Filter::Zone(Zone::Battlefield),
                                    Filter::Type(CardType::Artifact),
                                    Filter::Controller(Relation::You),
                                ]),
                                Cmp::Ge,
                                Value::Fixed(k.into()),
                            )),
                            Box::new(Value::Fixed(amount.into())),
                        ),
                    },
                ],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// CR 601.2f, 118.7: the part compiles to one `REDUCE_IF` leg, amount 2 in
/// the low byte, count 3 in the high byte, with the counted filter compiled.
#[test]
fn a_reduce_if_part_compiles_to_one_reduce_if_leg() {
    let row = compile(&card(2, 3), &Subtypes::default()).expect("compiles");
    let ab = &row.abilities[0];
    assert_eq!(ab.legs.len(), 1, "one leg, the reduction");
    assert_eq!(ab.legs[0].kind, leg::REDUCE_IF);
    assert_eq!(ab.legs[0].n, 2 | 3 << 8);
    assert_ne!(ab.legs[0].filter, ProgFilter::ANY, "the filter compiles");
    assert_eq!(ab.cost[gx_prog::spell::GENERIC], 5);
}

/// A zero amount or a zero count is no reduction a card prints: it refuses.
#[test]
fn a_reduce_if_with_no_amount_or_count_refuses() {
    for (amount, k) in [(0, 3), (2, 0)] {
        let got = compile(&card(amount, k), &Subtypes::default()).err();
        assert_eq!(got.as_deref(), Some("engine:activation cost number"));
    }
}

/// CR 109.2, 601.2f: the leg counts permanents, so a count that names another zone or another player
/// beside its own refuses by name, however deep it is.
#[test]
fn a_reduce_if_of_another_zone_or_player_refuses() {
    let hand = Filter::Zone(Zone::Hand);
    let theirs = Filter::Controller(Relation::Opponent);
    for clause in [
        hand.clone(),
        Filter::Zone(Zone::Graveyard),
        Filter::Not(Box::new(Filter::Zone(Zone::Battlefield))),
        Filter::AnyOf(vec![hand.clone(), Filter::Type(CardType::Artifact)]),
        Filter::AllOf(vec![Filter::Not(Box::new(hand))]),
        theirs,
    ] {
        let mut c = card(2, 3);
        if let Ability::Activated { cost, .. } = &mut c.abilities[0]
            && let Some(CostPart::ManaChange {
                by: Value::When(cond, _),
                ..
            }) = cost.parts.last_mut()
            && let Cond::OpponentCount(f, ..) = &mut **cond
        {
            *f = Filter::AllOf(vec![Filter::Controller(Relation::You), clause.clone()]);
        }
        let got = compile(&c, &Subtypes::default()).err();
        let named = Some("engine:activation cost number");
        assert_eq!(got.as_deref(), named, "{clause:?}");
    }
}

/// CR 702.193a: "once" and the reduction by the source's own mana cost, the ability's mana whole;
/// a hybrid symbol in the ability's cost (CR 118.7e) refuses by name.
#[test]
fn a_power_up_compiles_to_the_reduction_by_its_own_cost_and_once_ever() {
    let power_up = |mana: ManaCost, own: Option<FlexPip>| {
        let mut c = card(2, 3);
        let mut printed = ManaCost::default();
        assert!(own.is_none_or(|p| printed.flex.push(p)));
        c.cost = Some(printed);
        if let Ability::Activated { cost, limits, .. } = &mut c.abilities[0] {
            cost.parts = vec![CostPart::Mana(mana)];
            limits.once = true;
            limits.cond = Some(ActCond::PowerUp);
        }
        compile(&c, &Subtypes::default())
    };
    let generic = ManaCost {
        generic: 5,
        ..ManaCost::default()
    };
    let row = power_up(generic, None).expect("compiles");
    let ab = &row.abilities[0];
    assert_eq!(ab.legs.len(), 2);
    assert!(leg::by_own_cost(&ab.legs[0]));
    assert_eq!(ab.legs[1].kind, gx_prog::spell_legs::ONCE_EVER);
    assert_eq!(ab.cost[gx_prog::spell::GENERIC], 5);
    let mut hybrid = generic;
    assert!(hybrid.flex.push(FlexPip::Hybrid(Colour::U, Colour::G)));
    let why = power_up(hybrid, None).err();
    assert_eq!(why.as_deref(), Some("engine:power up of a hybrid symbol"));
    // CR 118.7e: a symbol of the card's own cost with a half to choose refuses too.
    let mut both = generic;
    (both.pips[1], both.pips[4]) = (1, 1);
    for own in [
        FlexPip::TwoGeneric(Colour::U),
        FlexPip::Hybrid(Colour::U, Colour::G),
    ] {
        let why = power_up(both, Some(own)).err();
        assert_eq!(why.as_deref(), Some("engine:power up by a hybrid symbol"));
    }
    assert!(power_up(both, Some(FlexPip::Hybrid(Colour::U, Colour::W))).is_ok());
}
