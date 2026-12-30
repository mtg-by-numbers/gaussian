//! CR 601.2b, 601.2h, 118.8: a required additional cost with a discard or a
//! sacrifice compiles to one `ADDITIONAL` record that carries the part as its
//! `alt` leg, and every release face the front lowers to
//! `Casting::AdditionalCost` compiles. A choice of costs (CR
//! 118.8, M1P-13a) compiles to a `CHOICE` record for each way, the release
//! card `d437ecc2` (FDN) among them. Skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Destination};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::casting::flag;
use gx_prog::spell::leg;
use gx_prog::spell_legs;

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

fn tap_untapped(count: u8) -> CostPart {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Type(CardType::Creature),
    };
    CostPart::TapUntapped { count, set }
}

fn move_zone(zone: Zone, you: bool, count: u8, to: Destination) -> CostPart {
    let players = you.then_some(PlayerSet::One(PlayerRef::You));
    let filter = if zone == Zone::Battlefield {
        Filter::Type(CardType::Land)
    } else {
        Filter::Any
    };
    let set = ObjSet::Zone {
        zone,
        players,
        filter,
    };
    CostPart::Move { count, set, to }
}

#[test]
fn life_tap_and_move_compile_to_additional_records() {
    use Destination::{Exile, Hand};
    use Zone::{Battlefield as Bf, Graveyard as Gy, Hand as H};
    let cases = [
        (vec![CostPart::PayLife(Value::Fixed(3))], leg::LIFE, 3, 0),
        (
            vec![mana(1, 0), CostPart::PayLife(Value::Fixed(2))],
            leg::LIFE,
            2,
            1,
        ),
        (vec![discard(1, true)], leg::DISCARD_RANDOM, 1, 0),
        (vec![tap_untapped(2)], leg::TAP_UNTAPPED, 2, 0),
        (vec![mana(2, 0), tap_untapped(1)], leg::TAP_UNTAPPED, 1, 2),
        (vec![move_zone(Bf, false, 1, Hand)], leg::MOVE, 1, 0),
        (vec![move_zone(Bf, false, 2, Exile)], leg::MOVE_EXILE, 2, 0),
        (
            vec![move_zone(H, true, 1, Exile)],
            spell_legs::EXILE_FROM_HAND,
            1,
            0,
        ),
        (
            vec![move_zone(Gy, true, 2, Exile)],
            spell_legs::EXILE_FROM_GRAVEYARD,
            2,
            0,
        ),
        (
            vec![move_zone(Gy, true, 1, Hand)],
            spell_legs::RETURN_FROM_GRAVEYARD,
            1,
            0,
        ),
    ];
    for (parts, want_kind, want_n, want_generic) in cases {
        let row = compiled(parts).expect("compiles");
        let [rec] = row.casting.records.as_slice() else {
            panic!("one casting record, got {}", row.casting.records.len());
        };
        assert_eq!(rec.flags, flag::ADDITIONAL);
        assert_eq!((rec.alt.kind, rec.alt.n), (want_kind, want_n));
        assert_eq!(rec.pips[gx_prog::spell::GENERIC], want_generic);
    }
}

#[test]
fn other_shapes_are_refused_by_name() {
    // CR 107.5, 602.1b: no cost of a spell has the {T} of a permanent.
    let tap = compiled(vec![CostPart::Tap]);
    assert_eq!(tap.err().as_deref(), Some("engine:cost part tap"));
    for parts in [
        vec![discard(1, false), sacrifice(1)],
        vec![CostPart::PayLife(Value::Fixed(0))],
        vec![tap_untapped(0)],
        vec![CostPart::Move {
            set: ObjSet::One(ObjRef::Source),
            count: 1,
            to: Destination::Exile,
        }],
        vec![CostPart::PayLife(Value::Fixed(2)), tap_untapped(1)],
    ] {
        assert_eq!(
            compiled(parts).err().as_deref(),
            Some("engine:additional cost part")
        );
    }
}

/// CR 107.3a, 601.2b: "pay X life" is one `ADDITIONAL` record whose leg is the
/// X-life leg; a face with an `{X}` of its own shares the one announced X.
#[test]
fn pay_x_life_is_one_additional_record_with_an_x_life_leg() {
    let row = compiled(vec![CostPart::PayLife(Value::X)]).expect("compiles");
    let [rec] = row.casting.records.as_slice() else {
        panic!("one casting record, got {}", row.casting.records.len());
    };
    assert_eq!(rec.flags, flag::ADDITIONAL);
    assert_eq!(rec.alt.kind, spell_legs::LIFE_X);
    assert_eq!(row.x, 0);
    // With an `{X}` of its own the face shares the one announced X.
    let mut c = card(vec![CostPart::PayLife(Value::X)]);
    c.cost = Some(ManaCost {
        x: 1,
        ..ManaCost::default()
    });
    let row = layout::compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(row.x, 1);
}

fn yard() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    }
}

/// CR 107.3a, 601.2b, 701.9a, 406.2: "discard X cards" and "exile X cards from
/// your graveyard" are one `ADDITIONAL` record whose leg pays the announced X;
/// a face with an `{X}` of its own shares the one X.
fn exile_x(set: ObjSet) -> CostPart {
    CostPart::times_x(CostPart::Move {
        set,
        count: 1,
        to: gx_ir::effect::Destination::Exile,
    })
}

#[test]
fn x_cards_are_one_additional_record_with_an_x_leg() {
    for (part, want) in [
        (CostPart::times_x(discard(1, false)), spell_legs::DISCARD_X),
        (exile_x(yard()), spell_legs::EXILE_GY_X),
    ] {
        let row = compiled(vec![part.clone()]).expect("compiles");
        let [rec] = row.casting.records.as_slice() else {
            panic!("one casting record, got {}", row.casting.records.len());
        };
        assert_eq!(rec.flags, flag::ADDITIONAL);
        assert_eq!(rec.alt.kind, want);
        assert_eq!(row.x, 0);
        let mut c = card(vec![part]);
        c.cost = Some(ManaCost {
            x: 1,
            ..ManaCost::default()
        });
        assert_eq!(layout::compile(&c, &Subtypes::default()).expect("compiles").x, 1);
    }
}

/// An exile of X cards from any zone but the caster's graveyard, and an X part
/// beside another non-mana part, stay refused.
/// CR 107.3a, 701.21a: "sacrifice X creatures" is one `ADDITIONAL` record.
#[test]
fn sacrifice_x_is_one_additional_record_with_a_sacrifice_x_leg() {
    let row = compiled(vec![CostPart::times_x(CostPart::Sacrifice {
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        },
        count: 1,
    })]).expect("compiles");
    let rec = row
        .casting
        .records
        .iter()
        .find(|r| r.flags & flag::ADDITIONAL != 0)
        .expect("an ADDITIONAL record");
    assert_eq!(rec.alt.kind, spell_legs::SACRIFICE_X);
}

#[test]
fn x_cards_beside_other_parts_or_off_the_graveyard_are_refused() {
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    for parts in [
        vec![exile_x(hand)],
        vec![CostPart::times_x(discard(1, false)), discard(1, false)],
        vec![CostPart::times_x(discard(1, false)), CostPart::PayLife(Value::X)],
    ] {
        assert!(compiled(parts).is_err());
    }
}

fn mana(generic: u8, black: u8) -> CostPart {
    let mut m = ManaCost {
        generic,
        ..ManaCost::default()
    };
    m.pips[2] = black;
    CostPart::Mana(m)
}

fn one_of(a: Vec<CostPart>, b: Vec<CostPart>) -> CostPart {
    CostPart::OneOf(vec![Cost { parts: a }, Cost { parts: b }])
}

/// CR 601.2b, 118.8: each way is a record of its own, in printed order, with its mana and its part that is no mana.
#[test]
fn each_way_of_a_choice_is_a_record() {
    let ways = |parts: Vec<Vec<CostPart>>| {
        let ways = parts.into_iter().map(|parts| Cost { parts }).collect();
        let row = compiled(vec![CostPart::OneOf(ways)]).expect("compiles");
        let one = |r: &gx_prog::casting::Casting| {
            assert_eq!(r.flags, flag::CHOICE);
            let mana = (r.pips[2], r.pips[gx_prog::spell::GENERIC]);
            (r.alt.kind, r.alt.n, mana)
        };
        row.casting.records.iter().map(one).collect::<Vec<_>>()
    };
    let (kill, card) = (|| vec![sacrifice(1)], || vec![discard(1, false)]);
    let gone = (leg::SACRIFICE, 1, (0, 0));
    assert_eq!(ways(vec![kill(), vec![mana(3, 1)]]), [gone, (0, 0, (1, 3))]);
    assert_eq!(ways(vec![vec![mana(3, 1)], kill()]), [(0, 0, (1, 3)), gone]);
    assert_eq!(
        ways(vec![kill(), card(), vec![CostPart::PayLife(Value::Fixed(4))]]),
        [gone, (leg::DISCARD, 1, (0, 0)), (leg::LIFE, 4, (0, 0))]
    );
    assert_eq!(
        ways(vec![vec![sacrifice(1), mana(1, 0)], card()]),
        [(leg::SACRIFICE, 1, (0, 1)), (leg::DISCARD, 1, (0, 0))]
    );
}

#[test]
fn another_choice_is_refused_by_name() {
    let way = |part: CostPart| Cost { parts: vec![part] };
    for (part, why) in [
        (
            one_of(vec![sacrifice(1), discard(1, false)], vec![mana(3, 1)]),
            "engine:additional cost choice",
        ),
        (
            CostPart::OneOf((1..5).map(|n| way(sacrifice(n))).collect()),
            "engine:additional cost count",
        ),
    ] {
        assert_eq!(compiled(vec![part]).err().as_deref(), Some(why));
    }
}

#[test]
fn a_choice_beside_a_kicker_is_refused_by_name() {
    let mut c = card(vec![one_of(vec![sacrifice(1)], vec![mana(3, 1)])]);
    c.abilities.insert(
        1,
        Ability::Casting(Box::new(Casting::Kicker(vec![(None, 1)]))),
    );
    assert_eq!(
        layout::compile(&c, &Subtypes::default()).err().as_deref(),
        Some("engine:additional cost count")
    );
}

/// The release card `d437ecc2` (FDN): "as an additional cost to cast this
/// spell, sacrifice a creature or pay {3}{B}" compiles to a `CHOICE` record for each way.
#[test]
fn the_release_sacrifice_or_mana_choice_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("additional-cost: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id.starts_with("d437ecc2"))
        .expect("the card lowers");
    let row = layout::compile(&l.card, &Subtypes::default()).expect("compiles");
    let [first, second] = row.casting.records.as_slice() else {
        panic!("a record for each way");
    };
    assert!(first.choice() && second.choice());
    assert_eq!((first.alt.kind, first.alt.n), (leg::SACRIFICE, 1));
    let mana = (second.pips[2], second.pips[gx_prog::spell::GENERIC]);
    assert_eq!((second.alt.kind, mana), (0, (1, 3)));
}

/// Whether `l`'s additional cost is a choice (the tests above own those).
fn is_choice(c: &Casting) -> bool {
    matches!(c, Casting::AdditionalCost(c) if matches!(c.parts[..], [CostPart::OneOf(_)]))
}

#[test]
fn every_release_additional_cost_face_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("additional-cost: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut found, mut compiled) = (0usize, 0usize);
    for l in cards.iter() {
        st.next_judged();
        let has =
            l.card.abilities.iter().any(
                |a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::AdditionalCost(_)) && !is_choice(c)),
            );
        if !has {
            continue;
        }
        found += 1;
        // A face may refuse for another part of the card; never for its cost.
        let row = match layout::compile(&l.card, &st) {
            Ok(r) => r,
            Err(e) => {
                // An X in the cost beside another X (a target that reads it)
                // is refused by name until the announcement can leave that
                // target a candidate (CR 107.3a, 601.2c).
                assert!(
                    !e.starts_with("engine:additional cost")
                        || e == "engine:additional cost X with another X",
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

/// The release faces whose additional cost pays an X and whose target or
/// target count reads the same X compile (CR 107.3a, 601.2b, 601.2c).
#[test]
fn x_cost_with_x_targets_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("additional-cost: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    for want in ["2fbf95b4", "fd1ce3e0", "fabbc474", "c82cc78b", "26e549c0"] {
        let l = cards
            .iter()
            .find(|l| l.oracle_id.starts_with(want))
            .unwrap_or_else(|| panic!("{want}: not lowered"));
        let row = layout::compile(&l.card, &st).unwrap_or_else(|e| panic!("{want}: {e}"));
        assert!(row.counts != 0, "{want}: no target-count mask");
        assert!(
            row.casting
                .records
                .iter()
                .any(|r| r.flags & flag::ADDITIONAL != 0 && spell_legs::pays_x(r.alt.kind)),
            "{want}: no X leg"
        );
    }
}

/// CR 601.2c, 601.2f, 118.9d, 903.4: `Casting::PerTarget` compiles to one
/// `flag::PER_TARGET` record with its pips and `beyond`, contributes its
/// colours to colour identity, holds a fixed life payment as its life leg (CR 119.4), refuses other parts, and compiles on
/// real release cards.
#[test]
fn per_target_mana_compiles_and_contributes_colour_identity() {
    let mk = |parts| Card {
        types: vec![CardType::Instant],
        abilities: vec![
            Ability::Casting(Box::new(Casting::PerTarget {
                cost: Box::new(Cost { parts }),
                beyond: 1,
            })),
            Ability::Spell(Body::default()),
        ],
        ..Card::default()
    };
    let inc = ManaCost { generic: 1, pips: [0, 1, 0, 0, 0, 0], ..ManaCost::default() };
    let row = layout::compile(&mk(vec![CostPart::Mana(inc)]), &Subtypes::default()).expect("ok");
    let [rec] = row.casting.records.as_slice() else { panic!("one record") };
    assert_eq!((rec.flags, rec.beyond, rec.pips), (flag::PER_TARGET, 1, [0, 1, 0, 0, 0, 0, 0, 1]));
    assert_eq!(row.identity, 1 << 1);
    let life = layout::compile(&mk(vec![CostPart::PayLife(Value::Fixed(3))]), &Subtypes::default())
        .expect("ok");
    let [rec] = life.casting.records.as_slice() else { panic!("one record") };
    assert_eq!((rec.flags, rec.alt.kind, rec.alt.n), (flag::PER_TARGET, gx_prog::spell::leg::LIFE, 3));
    assert_eq!(
        layout::compile(&mk(vec![CostPart::PayLife(Value::X)]), &Subtypes::default())
            .expect_err("refused"),
        "engine:per-target cost"
    );
    let Some(dir) = ogram::default_dir() else {
        println!("per_target_mana: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    for (id, beyond, want) in [
        ("925a0b9b-a1fa-4aad-89d9-e2698ac3582f", 1, [1, 0, 0, 0, 0, 0, 0, 2]),
        ("8ac493f2-9519-44d7-b6ac-8c020ad2cede", 1, [0, 0, 0, 0, 1, 0, 0, 2]),
        ("5b01acaf-bcf4-4ac1-ac62-2f25a45c2589", 1, [0, 0, 0, 0, 1, 0, 0, 1]),
        ("df032801-fccf-4bff-aa88-d01650b6c81e", 0, [0; 8]),
    ] {
        let l = cards.iter().find(|l| l.oracle_id == id).unwrap_or_else(|| panic!("{id}"));
        let row = layout::compile(&l.card, &st).unwrap_or_else(|e| panic!("{id}: {e}"));
        let rec = row.casting.records.iter().find(|r| r.per_target()).expect("PER_TARGET");
        assert_eq!((rec.beyond, rec.pips), (beyond, want), "{id}");
    }
}
