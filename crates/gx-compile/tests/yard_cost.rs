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
use gx_prog::spell_legs::EXILE_FROM_GRAVEYARD;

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
            Destination::Hand,
            Filter::Card,
        ),
        part(
            Zone::Library,
            PlayerSet::One(PlayerRef::You),
            Destination::Exile,
            Filter::Card,
        ),
        yard(Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)))),
    ];
    for p in bad {
        assert_eq!(
            compile(&activated(p.clone()), &st).unwrap_err(),
            "engine:cost move"
        );
        assert_eq!(
            routine::compile(&payment(p), &st).unwrap_err(),
            "engine:cost part"
        );
    }
}
