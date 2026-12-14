//! Resolved type, colour, size and ability-loss changes (CR 611.2, 613.1d,
//! 613.1e, 613.1f, 613.4b) lower to layer parts of an effect's table.

gx_alloc::install!();

use gx_compile::effects::EffectPart;
use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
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
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes,
                on: Recipient::Objects(gx_ir::filter::ObjSet::One(ObjRef::Source)),
            })],
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn parts(changes: Vec<CdaChange>) -> Vec<EffectPart> {
    let row = compile(&spell(changes), &Subtypes::default()).expect("compiles");
    row.effects.spell[0].clone()
}

fn names(v: &[&str]) -> Types {
    Types::Listed(v.iter().map(|s| (*s).to_owned()).collect())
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
    assert_eq!(ops(vec![CdaChange::AddTypes(v.clone())]), [Op::AddTypes(m.into())]);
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
            Op::AddTypes(u32::from(bit(CardType::Creature))),
            Op::SetPt { p: 3, t: 3 }
        ]
    );
}

/// CR 205.3m, 613.1d: listed creature types are added by id.
#[test]
fn add_creature_types() {
    let c = CdaChange::CreatureTypes {
        mode: Mode::Add,
        set: names(&["Elemental", "Beast"]),
    };
    assert_eq!(ops(vec![c]), [Op::AddSubtypes(1 | 2 << 16)]);
}

/// CR 205.3m: setting creature types replaces the creature types only;
/// the part says so, and an empty list sets none.
#[test]
fn set_creature_types() {
    let c = CdaChange::CreatureTypes {
        mode: Mode::Set,
        set: names(&["Elemental"]),
    };
    assert_eq!(ops(vec![c]), [Op::SetCreatureTypes(1)]);
    let none = CdaChange::CreatureTypes {
        mode: Mode::Set,
        set: names(&[]),
    };
    assert_eq!(ops(vec![none]), [Op::SetCreatureTypes(0)]);
}

/// The animate shape with creature types shares one subtype table.
#[test]
fn animate_with_creature_types() {
    let o = ops(vec![
        CdaChange::AddTypes(vec![CardType::Creature]),
        CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: names(&["Elemental", "Beast"]),
        },
        CdaChange::SetBasePt(3, 3),
    ]);
    assert_eq!(o[1], Op::SetCreatureTypes(1 | 2 << 16));
    assert_eq!(o.len(), 3);
}

/// More names than a part's four subtype cells refuse by name.
#[test]
fn five_creature_types_refuse() {
    let c = CdaChange::CreatureTypes {
        mode: Mode::Add,
        set: names(&["A", "B", "C", "D", "E"]),
    };
    let e = compile(&spell(vec![c]), &Subtypes::default()).expect_err("refuses");
    assert_eq!(e, "engine:effect creature types");
}

/// CR 205.3m, 702.73a: every creature type is one sentinel argument.
#[test]
fn all_creature_types() {
    use gx_prog::filter::ALL_CREATURE_TYPES as ALL;
    let all = |mode| CdaChange::CreatureTypes {
        mode,
        set: Types::All,
    };
    assert_eq!(ops(vec![all(Mode::Add)]), [Op::AddSubtypes(ALL)]);
    assert_eq!(ops(vec![all(Mode::Set)]), [Op::SetCreatureTypes(ALL)]);
}

/// CR 613.4b: power and toughness are set one at a time.
#[test]
fn set_power_and_toughness() {
    assert_eq!(ops(vec![CdaChange::SetPower(0)]), [Op::SetPower(0)]);
    assert_eq!(ops(vec![CdaChange::SetToughness(9)]), [Op::SetToughness(9)]);
}

/// CR 604.3: a characteristic-defining ability is never a resolved effect change.
#[test]
fn cda_flag_in_effect_refuses() {
    let mut card = spell(vec![CdaChange::SetBasePt(2, 2)]);
    if let Ability::Spell(ref mut body) = card.abilities[0]
        && let Effect::Continuous(ref mut cont) = body.effects[0]
        && let Change::Cda(ref mut cda) = cont.changes[0]
    {
        cda.cda = true;
    }
    let e = compile(&card, &Subtypes::default()).expect_err("refuses");
    assert_eq!(e, "engine:effect change");
}

/// CR 205.1a, 205.3d, 613.1d: layer-4 card-type parts precede layer-4 subtype
/// parts within one effect while non-layer-4 parts keep their printed indices
/// and each layer-4 group preserves its relative order.
#[test]
fn layer4_types_before_subtypes() {
    let st = Subtypes::default();
    let card = spell(vec![
        CdaChange::Colors {
            mode: Mode::Set,
            colours: vec![Colour::R],
        },
        CdaChange::CreatureTypes {
            mode: Mode::Add,
            set: names(&["Warrior"]),
        },
        CdaChange::SetBasePt(2, 1),
        CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: names(&["Beast"]),
        },
        CdaChange::AddTypes(vec![CardType::Creature]),
        CdaChange::SetTypes(vec![CardType::Artifact, CardType::Creature]),
    ]);
    let row = compile(&card, &st).expect("compiles");
    let warrior = u64::from(st.id("Warrior").expect("registered"));
    let beast = u64::from(st.id("Beast").expect("registered"));
    let got: Vec<Op> = row.effects.spell[0].iter().map(|p| p.op).collect();
    assert_eq!(
        got,
        vec![
            Op::SetColors(1 << 3),
            Op::AddTypes(u32::from(bit(CardType::Creature))),
            Op::SetPt { p: 2, t: 1 },
            Op::SetTypes(bit(CardType::Artifact) | bit(CardType::Creature)),
            Op::AddSubtypes(warrior),
            Op::SetCreatureTypes(beast),
        ]
    );
}
