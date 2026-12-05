//! CR 601.2b, 601.2h, 118.8: a required additional cost with a discard or a
//! sacrifice compiles to one `ADDITIONAL` record that carries the part as its
//! `alt` leg, and every release face the front lowers to
//! `Casting::AdditionalCost` compiles. Skips, saying so, when the release is
//! absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::Body;
use gx_ir::filter::{CardType, Filter, ObjSet, Zone};
use gx_prog::casting::flag;
use gx_prog::spell::leg;

fn discard(count: u8, random: bool) -> CostPart {
    CostPart::Discard {
        count,
        filter: Filter::Any,
        random,
    }
}

fn sacrifice(count: u8) -> CostPart {
    CostPart::Sacrifice {
        count,
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        },
    }
}

fn card(parts: Vec<CostPart>) -> Card {
    Card {
        types: vec![CardType::Instant],
        abilities: vec![
            Ability::Casting(Box::new(Casting::AdditionalCost(Box::new(Cost { parts })))),
            Ability::Spell(Body::default()),
        ],
        ..Card::default()
    }
}

fn compiled(parts: Vec<CostPart>) -> Result<layout::Row, String> {
    layout::compile(&card(parts), &Subtypes::default())
}

#[test]
fn a_discard_is_one_additional_record_with_a_discard_leg() {
    let row = compiled(vec![discard(1, false)]).expect("compiles");
    let [rec] = row.casting.records.as_slice() else {
        panic!("one casting record, got {}", row.casting.records.len());
    };
    assert_eq!(rec.flags, flag::ADDITIONAL);
    assert_eq!((rec.alt.kind, rec.alt.n), (leg::DISCARD, 1));
    assert_eq!(rec.pips, [0; 8]);
}

#[test]
fn a_sacrifice_is_one_additional_record_with_a_sacrifice_leg() {
    let row = compiled(vec![sacrifice(1)]).expect("compiles");
    let rec = row.casting.records[0];
    assert_eq!(rec.flags, flag::ADDITIONAL);
    assert_eq!((rec.alt.kind, rec.alt.n), (leg::SACRIFICE, 1));
}

#[test]
fn the_mana_part_is_the_records_pips() {
    let mana = ManaCost {
        generic: 2,
        ..ManaCost::default()
    };
    let row = compiled(vec![CostPart::Mana(mana), discard(1, false)]).expect("compiles");
    let rec = row.casting.records[0];
    assert_eq!(rec.alt.kind, leg::DISCARD);
    assert_eq!(rec.pips[gx_prog::spell::GENERIC], 2);
}

#[test]
fn other_shapes_are_refused_by_name() {
    for parts in [
        vec![discard(1, true)],
        vec![discard(1, false), sacrifice(1)],
        vec![CostPart::Tap],
    ] {
        assert_eq!(
            compiled(parts).err().as_deref(),
            Some("engine:additional cost part")
        );
    }
}

#[test]
fn every_release_additional_cost_face_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("additional-cost: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut found, mut compiled) = (0usize, 0usize);
    for l in &cards {
        let has =
            l.card.abilities.iter().any(
                |a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::AdditionalCost(_))),
            );
        if !has {
            continue;
        }
        found += 1;
        // A face may refuse for another part of the card; never for its cost.
        let row = match layout::compile(&l.card, &st) {
            Ok(r) => r,
            Err(e) => {
                assert!(
                    !e.starts_with("engine:additional cost"),
                    "{}: the additional cost is refused: {e}",
                    l.oracle_id
                );
                continue;
            }
        };
        assert!(
            row.casting
                .records
                .iter()
                .any(|r| r.flags & flag::ADDITIONAL != 0 && r.alt.kind != 0),
            "{}: no additional-cost record",
            l.oracle_id
        );
        compiled += 1;
    }
    println!("additional-cost: faces {found}, compiled {compiled}");
    assert!(found > 0, "no release face lowers an additional cost");
    assert!(compiled > 0, "no additional-cost face compiles");
}
