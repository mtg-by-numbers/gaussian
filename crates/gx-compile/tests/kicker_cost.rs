//! CR 702.33a, 118.3: a kicker whose cost has a part that is no mana compiles to one
//! `KICK` record that carries the part as its `alt` leg, and every release
//! face the front lowers to `Casting::KickerCost` compiles. Skips, saying so,
//! when the release is absent.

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
use gx_prog::spell::leg;

fn sacrifice(count: u8) -> CostPart {
    CostPart::Sacrifice {
        count,
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Land),
        },
    }
}

fn card(parts: Vec<CostPart>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        abilities: vec![
            Ability::Casting(Box::new(Casting::KickerCost(Box::new(Cost { parts })))),
            Ability::Spell(Body::default()),
        ],
        ..Card::default()
    }
}

fn compiled(parts: Vec<CostPart>) -> Result<layout::Row, String> {
    layout::compile(&card(parts), &Subtypes::default())
}

#[test]
fn a_sacrifice_kicker_is_one_kick_record_with_a_sacrifice_leg() {
    let row = compiled(vec![sacrifice(2)]).expect("compiles");
    let [rec] = row.casting.records.as_slice() else {
        panic!("one casting record, got {}", row.casting.records.len());
    };
    assert!(rec.kicker() && !rec.alternative());
    assert_eq!((rec.alt.kind, rec.alt.n), (leg::SACRIFICE, 2));
    assert_eq!(rec.pips, [0; 8]);
}

#[test]
fn the_mana_part_is_the_records_pips() {
    let mana = ManaCost {
        generic: 1,
        ..ManaCost::default()
    };
    let row = compiled(vec![CostPart::Mana(mana), sacrifice(1)]).expect("compiles");
    let rec = row.casting.records[0];
    assert_eq!(rec.alt.kind, leg::SACRIFICE);
    assert_eq!(rec.pips[gx_prog::spell::GENERIC], 1);
}

#[test]
fn other_shapes_are_refused_by_name() {
    assert_eq!(
        compiled(vec![sacrifice(1), sacrifice(1)]).err().as_deref(),
        Some("engine:kicker non-mana cost")
    );
    assert_eq!(
        compiled(vec![CostPart::Tap]).err().as_deref(),
        Some("engine:cost part tap")
    );
}

/// Whether a cast can pay the cost: beside mana that nobody helps to pay, one part.
fn paid(c: &Cost) -> bool {
    let helped = |p: &CostPart| matches!(p, CostPart::Helped { .. });
    let others = c.parts.iter().filter(|p| !matches!(p, CostPart::Mana(_)));
    others.count() == 1 && !c.parts.iter().any(helped)
}

#[test]
fn every_release_kicker_with_one_such_part_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("kicker-cost: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut found, mut compiled) = (0usize, 0usize);
    for l in cards.iter() {
        st.next_judged();
        let has = l
            .card
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Casting(c) if matches!(&**c, Casting::KickerCost(k) if paid(k))));
        if !has {
            continue;
        }
        found += 1;
        // A face may refuse for another part of the card; never for its kicker.
        let row = match layout::compile(&l.card, &st) {
            Ok(r) => r,
            Err(e) => {
                assert!(
                    !e.starts_with("engine:kicker"),
                    "{}: the kicker is refused: {e}",
                    l.oracle_id
                );
                continue;
            }
        };
        assert!(
            row.casting
                .records
                .iter()
                // With a reduction for it, it is one way of a cost choice (CR 601.2f).
                .any(|r| (r.kicker() || r.cheaper()) && r.alt.kind != 0),
            "{}: no kick record with the part",
            l.oracle_id
        );
        compiled += 1;
    }
    println!("kicker-cost: faces {found}, compiled {compiled}");
    assert!(found > 0, "no release face lowers such a kicker");
    assert!(compiled > 0, "no face with such a kicker compiles");
}

fn entwine_card(parts: Vec<CostPart>, modal: bool) -> Card {
    use gx_ir::effect::Effect;
    use gx_ir::modal::Modal;
    let body = if modal {
        Body {
            effects: vec![Effect::Modal(Box::new(Modal {
                modes: vec![(0, vec![]), (0, vec![])],
            }))],
            ..Body::default()
        }
    } else {
        Body::default()
    };
    Card {
        types: vec![CardType::Instant],
        abilities: vec![
            Ability::Casting(Box::new(Casting::Entwine(Box::new(Cost { parts })))),
            Ability::Spell(body),
        ],
        ..Card::default()
    }
}

#[test]
fn entwine_mana_and_sacrifice_compile_and_refuse_invalid_shapes() {
    let mana = ManaCost {
        generic: 2,
        pips: [0, 0, 0, 0, 1, 0],
        ..ManaCost::default()
    };
    let row = layout::compile(
        &entwine_card(vec![CostPart::Mana(mana)], true),
        &Subtypes::default(),
    )
    .expect("mana entwine compiles");
    let [rec] = row.casting.records.as_slice() else {
        panic!("expected 1 casting record");
    };
    assert!(rec.kicker() && rec.entwine() && !rec.alternative());
    assert_eq!(rec.pips[4], 1);
    assert_eq!(rec.pips[gx_prog::spell::GENERIC], 2);
    assert_eq!(rec.alt.kind, 0);
    assert_eq!(row.identity & (1 << 4), 1 << 4, "green pip in identity");

    let row = layout::compile(
        &entwine_card(vec![sacrifice(3)], true),
        &Subtypes::default(),
    )
    .expect("sacrifice entwine compiles");
    let [rec] = row.casting.records.as_slice() else {
        panic!("expected 1 casting record");
    };
    assert!(rec.kicker() && rec.entwine());
    assert_eq!((rec.alt.kind, rec.alt.n), (leg::SACRIFICE, 3));
    assert_eq!(rec.pips, [0; 8]);

    assert_eq!(
        layout::compile(
            &entwine_card(vec![sacrifice(2)], false),
            &Subtypes::default()
        )
        .err()
        .as_deref(),
        Some("engine:entwine")
    );
    assert_eq!(
        layout::compile(&entwine_card(vec![], true), &Subtypes::default())
            .err()
            .as_deref(),
        Some("engine:entwine cost")
    );
    let mut dup = entwine_card(vec![sacrifice(1)], true);
    dup.abilities.insert(
        0,
        Ability::Casting(Box::new(Casting::Kicker(vec![(None, 1)]))),
    );
    assert_eq!(
        layout::compile(&dup, &Subtypes::default()).err().as_deref(),
        Some("engine:entwine")
    );
}
