//! Compiling `ActCond::Boast` (CR 702.142a, 602.5b) to a `REQUIRES_CONTROL`
//! leg with `leg::SOURCE_MATCHES | leg::BOAST` over `Filter::AttackedThisTurn`
//! alongside `leg::ONCE_PER_TURN`, plus compiling real Boast pool faces.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, ActCond, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::{atom, cmp};
use gx_prog::spell::leg;

/// Real Boast pool faces unblocked by `ActivatedKeyword::Boast` (CR 702.142a).
const REAL_BOAST_FACES: [&str; 6] = [
    "06b7987d-c876-4369-9c2d-ce1d35a01097",
    "36dda03b-a3c1-4ef4-ae62-da318028a39e",
    "a6eb06dc-a62d-4fdb-b336-e304d8d68c92",
    "b9227f38-7db7-4ea1-9482-94e5de3984fe",
    "d0d4ab83-8b9b-49cd-86b8-720abd0550f4",
    "f8e8cdc6-5685-4986-a14b-20bb9e31d9cf",
];

#[test]
fn boast_ir_compiles_to_boast_tagged_attacked_leg_and_once_per_turn() {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Mana(ManaCost {
                    generic: 1,
                    ..ManaCost::default()
                })],
            },
            limits: Limits {
                once_each_turn: true,
                cond: Some(ActCond::Boast),
                ..Limits::default()
            },
            body: Body {
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                ..Body::default()
            },
        }],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("boast IR compiles");
    assert_eq!(row.abilities.len(), 1);
    let legs = &row.abilities[0].legs;
    let boast = legs
        .iter()
        .find(|l| l.kind == leg::REQUIRES_CONTROL && l.n == (leg::SOURCE_MATCHES | leg::BOAST))
        .expect("missing boast-tagged SOURCE_MATCHES leg");
    assert!(boast.filter.reads_defender());
    assert_eq!(boast.filter.atoms_n, 1);
    assert_eq!(boast.filter.atoms[0].kind, atom::ATTACKED_THIS_TURN);
    assert_eq!(boast.filter.atoms[0].cmp, cmp::EQ);
    assert_eq!(boast.filter.atoms[0].value, 1);
    assert!(
        legs.iter().any(|l| l.kind == leg::ONCE_PER_TURN && l.n == 1),
        "missing ONCE_PER_TURN leg"
    );
}

#[test]
fn real_boast_faces_compile_with_boast_leg() {
    let Some(dir) = ogram::default_dir() else {
        println!("boast: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let idx = Index::open(&rel).expect("index opens");
    let st = Subtypes::default();
    for id in REAL_BOAST_FACES {
        let lowered = idx
            .lower_one(id)
            .expect("oracle lookup ok")
            .unwrap_or_else(|| panic!("real boast face {id} lowers"));
        let row = compile(&lowered.card, &st)
            .unwrap_or_else(|e| panic!("real boast face {id} compiles: {e}"));
        assert!(
            row.abilities.iter().any(|a| {
                a.legs.iter().any(|l| {
                    l.kind == leg::REQUIRES_CONTROL
                        && l.n == (leg::SOURCE_MATCHES | leg::BOAST)
                        && l.filter.reads_defender()
                }) && a.legs.iter().any(|l| l.kind == leg::ONCE_PER_TURN)
            }),
            "{id} missing compiled Boast legs"
        );
    }
}
