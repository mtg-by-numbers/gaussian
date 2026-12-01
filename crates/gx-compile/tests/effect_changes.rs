//! Resolved type, colour, size and ability-loss changes (CR 611.2, 613.1d,
//! 613.1e, 613.1f, 613.4b) lower to layer parts of an effect's table.

gx_alloc::install!();

use gx_compile::effects::EffectPart;
use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange, Mode};
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{CardType, Colour, ObjRef};

fn spell(changes: Vec<CdaChange>) -> Card {
    let changes = changes
        .into_iter()
        .map(|change| Change::Cda(Box::new(Cda { change, cda: false })))
        .collect();
    Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(Continuous {
                changes,
                on: Recipient::Objects(gx_ir::filter::ObjSet::One(ObjRef::Source)),
            })],
        })],
        ..Card::default()
    }
}

fn parts(changes: Vec<CdaChange>) -> Vec<EffectPart> {
    let row = compile(&spell(changes), &Subtypes::default()).expect("compiles");
    row.effects.spell[0].clone()
}

fn ops(changes: Vec<CdaChange>) -> Vec<Op> {
    parts(changes).into_iter().map(|p| p.op).collect()
}

fn bit(t: CardType) -> u16 {
    1 << (t as u16)
}

/// CR 613.4b: base power and toughness are set in layer 7b.
#[test]
fn set_base_pt() {
    assert_eq!(
        ops(vec![CdaChange::SetBasePt(4, 4)]),
        [Op::SetPt { p: 4, t: 4 }]
    );
}

/// CR 613.1d: card types are added, or replaced.
#[test]
fn add_and_set_types() {
    let v = vec![CardType::Artifact, CardType::Creature];
    let m = bit(CardType::Artifact) | bit(CardType::Creature);
    assert_eq!(ops(vec![CdaChange::AddTypes(v.clone())]), [Op::AddTypes(m)]);
    assert_eq!(ops(vec![CdaChange::SetTypes(v)]), [Op::SetTypes(m)]);
}

/// CR 613.1e: colours are set (none is colourless, CR 105.2c) or added.
#[test]
fn colours() {
    let set = |colours| CdaChange::Colors {
        mode: Mode::Set,
        colours,
    };
    assert_eq!(
        ops(vec![set(vec![Colour::U, Colour::R])]),
        [Op::SetColors(0b01010)]
    );
    assert_eq!(ops(vec![set(Vec::new())]), [Op::SetColors(0)]);
    let add = CdaChange::Colors {
        mode: Mode::Add,
        colours: vec![Colour::G],
    };
    assert_eq!(ops(vec![add]), [Op::AddColors(0b10000)]);
}

/// CR 613.1f: loses all abilities.
#[test]
fn lose_all_abilities() {
    assert_eq!(ops(vec![CdaChange::LoseAllAbilities]), [Op::RemoveAll]);
}

/// The animate shape: types and size together, in printed order.
#[test]
fn animate_shape() {
    assert_eq!(
        ops(vec![
            CdaChange::AddTypes(vec![CardType::Creature]),
            CdaChange::SetBasePt(3, 3)
        ]),
        [
            Op::AddTypes(bit(CardType::Creature)),
            Op::SetPt { p: 3, t: 3 }
        ]
    );
}
