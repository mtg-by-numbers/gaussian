//! A cost that returns a permanent to its owner's hand or exiles it (CR 118.3,
//! 602.2b, 400.3, 406.2): one `leg::MOVE` or `leg::MOVE_EXILE` the activator
//! pays by choosing a permanent. On main it refused
//! `engine:cost move not built`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::spell::leg;

fn card(set: ObjSet, to: Destination) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Move { set, count: 2, to }],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
            },
        }],
        ..Card::default()
    }
}

fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

fn legs(c: &Card) -> Result<Vec<(u8, u16)>, String> {
    let row = compile(c, &Subtypes::default())?;
    Ok(row.abilities[0]
        .legs
        .iter()
        .map(|l| (l.kind, l.n))
        .collect())
}

#[test]
fn a_return_to_hand_compiles_to_its_leg() {
    let c = card(battlefield(Filter::Type(CardType::Land)), Destination::Hand);
    assert_eq!(legs(&c), Ok(vec![(leg::MOVE, 2)]));
}

#[test]
fn an_exile_compiles_to_its_leg() {
    let c = card(
        battlefield(Filter::Type(CardType::Creature)),
        Destination::Exile,
    );
    assert_eq!(legs(&c), Ok(vec![(leg::MOVE_EXILE, 2)]));
}

/// "Another" keeps the source out of the candidates; the move legs do not
/// carry that atom, so it refuses rather than let the source pay.
#[test]
fn another_still_refuses() {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let c = card(
        battlefield(Filter::AllOf(vec![Filter::Type(CardType::Creature), other])),
        Destination::Hand,
    );
    assert_eq!(legs(&c), Err("engine:cost move".to_owned()));
}

#[test]
fn another_zone_and_destination_still_refuse() {
    let graveyard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: None,
        filter: Filter::Any,
    };
    assert_eq!(
        legs(&card(graveyard, Destination::Exile)),
        Err("engine:cost move".to_owned())
    );
    let c = card(battlefield(Filter::Any), Destination::LibraryTop);
    assert_eq!(legs(&c), Err("engine:cost move".to_owned()));
}
