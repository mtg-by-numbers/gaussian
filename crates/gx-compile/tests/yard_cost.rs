//! "Exile N cards from your graveyard" as a cost (CR 118.3, 602.2b, 406.2): an
//! activated cost and a resolving payment each compile to one
//! `spell_legs::EXILE_FROM_GRAVEYARD` leg; another player's graveyard or
//! another destination still refuses by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::routine;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::spell_legs::{
    EXILE_FROM_GRAVEYARD, EXILE_FROM_HAND, MOVE_SELF_EXILE, RETURN_FROM_GRAVEYARD,
};

fn part(zone: Zone, who: PlayerSet, to: Destination, filter: Filter) -> CostPart {
    CostPart::Move {
        set: ObjSet::Zone {
            zone,
            players: Some(who),
            filter,
        },
        count: 2,
        to,
    }
}

fn yard(filter: Filter) -> CostPart {
    part(
        Zone::Graveyard,
        PlayerSet::One(PlayerRef::You),
        Destination::Exile,
        filter,
    )
}

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))
}

fn activated(p: CostPart) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost { parts: vec![p] },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![gain()],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn payment(p: CostPart) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![
            Effect::Pay(Box::new(Pay {
                cost: Cost { parts: vec![p] },
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: vec![gain()],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    }
}

#[test]
fn an_activated_graveyard_exile_compiles_to_its_leg() {
    for f in [
        Filter::Card,
        Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]),
    ] {
        let row = compile(&activated(yard(f)), &Subtypes::default()).expect("compiles");
        let legs: Vec<(u8, u16)> = row.abilities[0]
            .legs
            .iter()
            .map(|l| (l.kind, l.n))
            .collect();
        assert_eq!(legs, vec![(EXILE_FROM_GRAVEYARD, 2)]);
    }
}

#[test]
fn a_resolving_payment_compiles_to_its_leg() {
    let c = routine::compile(&payment(yard(Filter::Card)), &Subtypes::default()).expect("compiles");
    // The entry: one leg, two zero pip words, then the leg's kind and count.
    let want = u32::from(EXILE_FROM_GRAVEYARD) | 2 << 16;
    assert!(c.words.contains(&want), "{:?}", c.words);
}

#[test]
fn returning_from_graveyard_and_exiling_from_hand_compile_to_their_legs() {
    let st = Subtypes::default();
    let gy_hand = part(
        Zone::Graveyard,
        PlayerSet::One(PlayerRef::You),
        Destination::Hand,
        Filter::Card,
    );
    let row = compile(&activated(gy_hand.clone()), &st).expect("activated gy->hand compiles");
    let legs: Vec<(u8, u16)> = row.abilities[0]
        .legs
        .iter()
        .map(|l| (l.kind, l.n))
        .collect();
    assert_eq!(legs, vec![(RETURN_FROM_GRAVEYARD, 2)]);
    let c = routine::compile(&payment(gy_hand), &st).expect("payment gy->hand compiles");
    assert!(
        c.words
            .contains(&(u32::from(RETURN_FROM_GRAVEYARD) | 2 << 16)),
        "{:?}",
        c.words
    );

    let hand_exile = part(
        Zone::Hand,
        PlayerSet::One(PlayerRef::You),
        Destination::Exile,
        Filter::Card,
    );
    let row = compile(&activated(hand_exile.clone()), &st).expect("activated hand->exile compiles");
    let legs: Vec<(u8, u16)> = row.abilities[0]
        .legs
        .iter()
        .map(|l| (l.kind, l.n))
        .collect();
    assert_eq!(legs, vec![(EXILE_FROM_HAND, 2)]);
    let c = routine::compile(&payment(hand_exile), &st).expect("payment hand->exile compiles");
    assert!(
        c.words.contains(&(u32::from(EXILE_FROM_HAND) | 2 << 16)),
        "{:?}",
        c.words
    );

    let self_exile = CostPart::Move {
        set: ObjSet::One(ObjRef::Source),
        count: 1,
        to: Destination::Exile,
    };
    let c = routine::compile(&payment(self_exile), &st).expect("payment self->exile compiles");
    assert!(
        c.words.contains(&(u32::from(MOVE_SELF_EXILE) | 1 << 16)),
        "{:?}",
        c.words
    );
}

#[test]
fn another_graveyard_or_destination_still_refuses() {
    let st = Subtypes::default();
    let bad = [
        part(
            Zone::Graveyard,
            PlayerSet::Opponents(PlayerRef::You),
            Destination::Exile,
            Filter::Card,
        ),
        part(
            Zone::Graveyard,
            PlayerSet::One(PlayerRef::You),
            Destination::LibraryTop,
            Filter::Card,
        ),
        part(
            Zone::Library,
            PlayerSet::One(PlayerRef::You),
            Destination::Exile,
            Filter::Card,
        ),
    ];
    for p in bad {
        assert!(
            compile(&activated(p.clone()), &st)
                .unwrap_err()
                .starts_with("engine:cost move"),
        );
        assert!(
            routine::compile(&payment(p), &st)
                .unwrap_err()
                .starts_with("engine:cost move"),
        );
    }
}

/// CR 109.2, 602.2b, 406.2: "exile another card from your graveyard" is the
/// leg with the source atom in its filter, for an activation and a payment;
/// on main both refused.
#[test]
fn another_card_in_your_graveyard_compiles() {
    let st = Subtypes::default();
    let p = yard(Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))));
    let row = compile(&activated(p.clone()), &st).expect("activation compiles");
    let kinds: Vec<u8> = row.abilities[0].legs.iter().map(|l| l.kind).collect();
    assert_eq!(kinds, vec![EXILE_FROM_GRAVEYARD]);
    assert!(routine::compile(&payment(p), &st).is_ok());
}
