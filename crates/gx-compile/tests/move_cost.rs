//! A cost that returns a permanent to its owner's hand or exiles it (CR 118.3,
//! 602.2b, 400.3, 406.2): one `leg::MOVE` or `leg::MOVE_EXILE` the activator
//! pays by choosing a permanent. The ability's own source is the same kind
//! over `ObjSet::One(ObjRef::Source)`, one object and no choice
//! (`spell_legs::MOVE_SELF`, `::MOVE_SELF_EXILE`, CR 602.2b, 608.2h). On main
//! the chosen form refused `engine:cost move not built`.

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
use gx_prog::spell_legs;

fn card(set: ObjSet, to: Destination) -> Card {
    card_of(set, 2, to)
}

fn card_of(set: ObjSet, count: u8, to: Destination) -> Card {
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Move { set, count, to }],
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

/// "Another" keeps the source out of the candidates: the leg's filter carries
/// the atom and the payment reads it against the source (CR 109.2, 602.2b). On
/// main this refused `engine:cost move`.
#[test]
fn another_compiles_with_its_atom_in_the_filter() {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let c = card(
        battlefield(Filter::AllOf(vec![Filter::Type(CardType::Creature), other])),
        Destination::Hand,
    );
    assert_eq!(legs(&c), Ok(vec![(leg::MOVE, 2)]));
}

/// CR 118.3, 602.2b, 400.3, 406.2, 608.2h: "return this to its owner's hand"
/// and "exile this" move the source itself, so the leg takes no choice; the
/// ability resolves on the source's last-known information.
#[test]
fn the_source_itself_compiles_to_its_own_leg() {
    let source = ObjSet::One(ObjRef::Source);
    assert_eq!(
        legs(&card_of(source.clone(), 1, Destination::Hand)),
        Ok(vec![(spell_legs::MOVE_SELF, 1)])
    );
    assert_eq!(
        legs(&card_of(source.clone(), 1, Destination::Exile)),
        Ok(vec![(spell_legs::MOVE_SELF_EXILE, 1)])
    );
    // The source is one object, so any other count is a program error.
    assert_eq!(
        legs(&card_of(source, 2, Destination::Hand)),
        Err("engine:cost move source count".to_owned())
    );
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
        Err("engine:cost move other graveyard".to_owned())
    );
    let c = card(battlefield(Filter::Any), Destination::LibraryTop);
    assert_eq!(legs(&c), Err("engine:cost move destination".to_owned()));
}
