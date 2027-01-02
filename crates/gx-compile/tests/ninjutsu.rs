//! Compilation of Ninjutsu (CR 702.49), `Filter::Unblocked` (CR 509.1h) and
//! `Effect::PutSelfAttacking` (CR 702.49c, 508.4).

gx_alloc::install!();

use gx_compile::cycling::HAND;
use gx_compile::filter::{self, Site, Subtypes};
use gx_compile::layout::compile;
use gx_compile::routine::assemble_text;
use gx_front::json::parse;
use gx_front::lower::index::Index;
use gx_front::lower::mech;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter};
use gx_prog::filter::{atom, prop};
use gx_prog::spell::leg;
use gx_prog::spell_legs::RECORD_PAID;

/// Real 5/5 creature with mana cost {4}{B}{B} and Ninjutsu {3}{B} (CR 702.49a).
const NINJUTSU_CREATURE: &str = "1e79b7bf-8a2d-4585-81d0-755dce78a4ea";

fn body_put(paid: u8) -> Body {
    Body {
        effects: vec![Effect::PutSelfAttacking { paid }],
        ..Default::default()
    }
}

#[test]
fn unblocked_and_ninjutsu_compile_and_refuse_bad_sites() {
    let st = Subtypes::default();
    let f = filter::compile_with(&Filter::Unblocked, Site::Cost, &st, filter::fills::COST)
        .expect("Unblocked");
    assert!(f.reads_defender());
    assert!(
        f.atoms[..usize::from(f.atoms_n)]
            .iter()
            .any(|a| a.kind == atom::UNBLOCKED)
    );
    let node = parse(br#"{"kind":"Mechanic","args":{"mechanic":"Ninjutsu","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Generic":3},{"Color":"Black"}]}]}}}"#).expect("json");
    let ab = mech::ability(&node).expect("handled").expect("lowers");
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((5, 5)),
        abilities: vec![ab],
        ..Card::default()
    };
    let row = compile(&card, &st).expect("ninjutsu compiles");
    let a = &row.abilities[0];
    assert_eq!(a.zone, HAND);
    assert!(
        a.legs
            .iter()
            .any(|l| l.kind == leg::MOVE && l.filter.reads_defender())
    );
    let rec = u16::from(leg::MOVE) << 8 | u16::from(prop::ATTACKED);
    assert!(a.legs.iter().any(|l| l.kind == RECORD_PAID && l.n == rec));
    let want = assemble_text(
        "LOAD r0, ctx.self\nENTER_ATTACKING ctx.self, ctx.event_a, #1\nPUT_ONTO_BATTLEFIELD r0, ctx.controller, #1\nENTER_ATTACKING r0, ctx.event_a\nRET",
    )
    .expect("ops");
    assert_eq!(format!("{:?}", a.ops), format!("{want:?}"));

    let spell = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(body_put(0))],
        ..Card::default()
    };
    assert_eq!(
        compile(&spell, &st).unwrap_err(),
        "compile:paid object outside activation"
    );
    let tap = Card {
        types: vec![CardType::Creature],
        pt: Some((2, 2)),
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: body_put(0),
        }],
        ..Card::default()
    };
    assert_eq!(
        compile(&tap, &st).unwrap_err(),
        "compile:paid object non-move"
    );

    let Some(dir) = ogram::default_dir() else {
        return;
    };
    let rel = Release::open(&dir).expect("release");
    let lowered = Index::open(&rel)
        .expect("index")
        .lower_one(NINJUTSU_CREATURE)
        .expect("ok")
        .expect("lowers");
    let row = compile(&lowered.card, &st).expect("real face compiles");
    assert_eq!((row.abilities.len(), row.abilities[0].zone), (1, HAND));
}

#[test]
fn commander_ninjutsu_row_works_from_a_hand_or_the_command_zone() {
    let node = parse(br#"{"kind":"Mechanic","args":{"mechanic":"CommanderNinjutsu","filter":null,"amount":null,"cost":{"parts":[{"Mana":[{"Color":"Blue"},{"Color":"Black"}]}]}}}"#).expect("json");
    let ab = mech::ability(&node).expect("handled").expect("lowers");
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 3)),
        abilities: vec![ab],
        ..Card::default()
    };
    let row = compile(&card, &Subtypes::default()).expect("commander ninjutsu compiles");
    assert_eq!(row.abilities[0].zone, HAND | gx_compile::cycling::COMMAND);
}
