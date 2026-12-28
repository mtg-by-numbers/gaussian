//! A graveyard set that names its members one by one ("return up to one target
//! creature card and up to one target land card from your graveyard to your
//! hand": `AllOf([Card, AnyOf([SameObject(a), SameObject(b)])])` in the
//! graveyard) compiles as one simultaneous batch of single-object moves (CR
//! 608.2c, 608.2f), as the battlefield form does, never as a loop over the
//! graveyards with an identity filter. A set that also filters, or names
//! anything but the source or a target, keeps its refusal by name.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerSet, Relation, Zone};
use gx_prog::op::{Instr, Opcode};

fn card_target(t: CardType) -> Target {
    Target {
        kind: TargetKind::UpTo(TargetBase::Object(Zone::Graveyard), 0),
        filter: Filter::AllOf(vec![
            Filter::Type(t),
            Filter::AllOf(vec![
                Filter::Zone(Zone::Graveyard),
                Filter::Owner(Relation::You),
            ]),
        ]),
        players: Players::All,
    }
}

fn named(zone: Zone, word: Filter, refs: &[ObjRef]) -> ObjSet {
    ObjSet::Zone {
        zone,
        players: Some(PlayerSet::All),
        filter: Filter::AllOf(vec![
            word,
            Filter::AnyOf(refs.iter().map(|o| Filter::SameObject(*o)).collect()),
        ]),
    }
}

fn spell(set: ObjSet) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Spell(Body {
            targets: vec![card_target(CardType::Creature), card_target(CardType::Land)],
            effects: vec![Effect::Move(set, Destination::Hand)],
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn compiled(set: ObjSet) -> Result<Vec<Opcode>, String> {
    let row = layout::compile(&spell(set), &Subtypes::default())?;
    Ok(row
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect())
}

fn count(codes: &[Opcode], c: Opcode) -> usize {
    codes.iter().filter(|&&x| x == c).count()
}

/// CR 608.2c, 608.2f: two named cards of the graveyard are two moves in one
/// batch, and nothing loops over the graveyards.
#[test]
fn two_named_graveyard_cards_move_in_one_batch() {
    let set = named(
        Zone::Graveyard,
        Filter::Card,
        &[ObjRef::Target(0), ObjRef::Target(1)],
    );
    let c = compiled(set).expect("compiles");
    assert_eq!(count(&c, Opcode::BatchOpen), 1, "{c:?}");
    assert_eq!(count(&c, Opcode::BatchClose), 1, "{c:?}");
    assert_eq!(count(&c, Opcode::ForEachObj), 0, "{c:?}");
}

/// The set that names a member and also tests another thing is not a list of
/// members: it gathers the targets that are legal and tests each (CR 608.2b), and a
/// name that is not the source or a target keeps its refusal.
#[test]
fn a_filtered_or_foreign_member_keeps_its_refusal() {
    let both = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::All),
        filter: Filter::AllOf(vec![
            Filter::Card,
            Filter::Type(CardType::Creature),
            Filter::AnyOf(vec![
                Filter::SameObject(ObjRef::Target(0)),
                Filter::SameObject(ObjRef::Target(1)),
            ]),
        ]),
    };
    let c = compiled(both).expect("a filtered loop over the targets");
    let ops = [Opcode::SetAdd, Opcode::ForEachIn, Opcode::ForEachObj];
    assert_eq!(ops.map(|o| count(&c, o)), [2, 1, 0], "{c:?}");
    let foreign = named(
        Zone::Graveyard,
        Filter::Card,
        &[ObjRef::Target(0), ObjRef::EventSubject],
    );
    assert!(compiled(foreign).is_err());
    // In another zone they are tested one by one too, never one batch of single objects.
    let hand = named(
        Zone::Hand,
        Filter::Card,
        &[ObjRef::Target(0), ObjRef::Target(1)],
    );
    if let Ok(c) = compiled(hand) {
        assert_eq!(count(&c, Opcode::ForEachIn), 1, "{c:?}");
    }
}
