//! `Effect::DestroyNoRegen` ("destroy ... It can't be regenerated", CR
//! 701.8, 701.19c) compiles to `DESTROY_NO_REGEN`, the destroy whose
//! `ZoneMove` no regeneration shield replaces, never to a plain `DESTROY`:
//! for one target, for named members in one batch (CR 608.2f) and for a
//! battlefield loop. The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_prog::op::{Instr, Opcode};

fn target(t: CardType) -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(t),
        players: Players::All,
    }
}

/// The opcodes of a sorcery with `targets` whose one effect is `effect`.
fn codes(targets: Vec<Target>, effect: Effect) -> Vec<Opcode> {
    let card = Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Spell(Body {
            targets,
            effects: vec![effect],
            ..Default::default()
        })],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    row.ops
        .iter()
        .chain(row.abilities.iter().flat_map(|a| a.ops.iter()))
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect()
}

fn count(codes: &[Opcode], c: Opcode) -> usize {
    codes.iter().filter(|&&x| x == c).count()
}

/// "Destroy target creature. It can't be regenerated."
#[test]
fn one_target_compiles_to_destroy_no_regen() {
    let c = codes(
        vec![target(CardType::Creature)],
        Effect::DestroyNoRegen(ObjSet::One(ObjRef::Target(0))),
    );
    assert_eq!(count(&c, Opcode::DestroyNoRegen), 1, "{c:?}");
    assert_eq!(count(&c, Opcode::Destroy), 0, "{c:?}");
}

/// "Destroy target creature and target land. They can't be regenerated.":
/// one batch of two arms, each carrying the clause.
#[test]
fn named_members_carry_the_clause_on_every_arm() {
    let named = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AnyOf(vec![
                Filter::SameObject(ObjRef::Target(0)),
                Filter::SameObject(ObjRef::Target(1)),
            ]),
        ]),
    };
    let c = codes(
        vec![target(CardType::Creature), target(CardType::Land)],
        Effect::DestroyNoRegen(named),
    );
    assert_eq!(count(&c, Opcode::BatchOpen), 1, "{c:?}");
    assert_eq!(count(&c, Opcode::DestroyNoRegen), 2, "{c:?}");
    assert_eq!(count(&c, Opcode::Destroy), 0, "{c:?}");
}

/// "Destroy all creatures. They can't be regenerated.": the loop's op.
#[test]
fn a_battlefield_set_loops_with_destroy_no_regen() {
    let c = codes(
        Vec::new(),
        Effect::DestroyNoRegen(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
    );
    assert_eq!(count(&c, Opcode::ForEachObj), 1, "{c:?}");
    assert_eq!(count(&c, Opcode::DestroyNoRegen), 1, "{c:?}");
    assert_eq!(count(&c, Opcode::Destroy), 0, "{c:?}");
}
