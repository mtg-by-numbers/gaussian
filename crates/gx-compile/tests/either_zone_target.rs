//! `TargetKind::Either(Zone, Zone)` compilation (CR 105.3, 115.1, 601.2c,
//! 613.1e): builds a target spec with both zone bits, filters `AnyOf(Spell,
//! Permanent)` (accepting stack spells and permanents, rejecting stack
//! abilities), and compiles all six colour-setting real cards to `Op::SetColors`.

gx_alloc::install!();

use gx_compile::filter::{Subtypes, zone_code};
use gx_compile::layout::{Row, compile};
use gx_compile::statics::Op;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange, Mode};
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Colour, Filter, Zone};
use gx_prog::filter::{self as pf, Candidate, FilterCx, sig, status};

const CASES: [(&str, u8); 6] = [
    ("3773001a-8868-49ec-a406-298cf72359c2", 1 << 0),
    ("6452b6a6-6235-46a3-a712-a26592450438", 1 << 1),
    ("fb80aaba-352a-4b58-8db2-1e02d542819c", 1 << 2),
    ("08842aa3-f923-46e9-a106-f542331e9cc1", 1 << 3),
    ("eec1de80-4b3d-481d-a235-c299e0381830", 1 << 4),
    ("52d4dc8a-2799-4b4e-9c20-f14bb75c2279", 0),
];

fn assert_compiled(row: &Row, mask: u8, label: &str) {
    let want_zones = (1u8 << zone_code(Zone::Stack)) | (1u8 << zone_code(Zone::Battlefield));
    let [tgt] = row.targets.as_slice() else {
        panic!("{label}: one target");
    };
    assert_eq!(tgt.zones, want_zones, "{label}");
    assert!(!tgt.players, "{label}");
    let cand = |b| Candidate {
        sig: 1u128 << (sig::STATUS + b),
        ..Candidate::default()
    };
    let cx = FilterCx::default();
    assert!(pf::test(&tgt.filter, &cand(status::SPELL), &cx), "{label}");
    assert!(
        pf::test(&tgt.filter, &cand(status::PERMANENT), &cx),
        "{label}"
    );
    assert!(!pf::test(&tgt.filter, &cand(12), &cx), "{label}");
    assert_eq!(row.effects.spell[0].len(), 1, "{label}");
    assert_eq!(row.effects.spell[0][0].op, Op::SetColors(mask), "{label}");
}

#[test]
fn either_zone_target_sets_both_zone_bits_and_filters_spell_or_permanent() {
    let mut card = Card::default();
    card.types.push(CardType::Instant);
    card.abilities.push(Ability::Spell(Body {
        targets: vec![Target {
            kind: TargetKind::Either(Zone::Stack, Zone::Battlefield),
            filter: Filter::AnyOf(vec![Filter::Spell, Filter::Permanent]),
            players: Players::All,
        }],
        effects: vec![Effect::Continuous(Continuous {
            on: Recipient::Target(0),
            duration: Duration::Indefinite,
            changes: vec![Change::Cda(Box::new(Cda {
                change: CdaChange::Colors {
                    mode: Mode::Set,
                    colours: vec![Colour::W],
                },
                cda: false,
            }))],
        })],
        ..Default::default()
    }));
    assert_compiled(
        &compile(&card, &Subtypes::default()).expect("compiles"),
        1,
        "synthetic",
    );
}

#[test]
fn six_colour_setting_real_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("either_zone_target: SKIP: {}", ogram::ABSENT);
        return;
    };
    let ix = Index::open(&Release::open(&dir).expect("release")).expect("index");
    for (id, mask) in CASES {
        let lowered = ix
            .lower_one(id)
            .expect("index")
            .unwrap_or_else(|| panic!("{id}"));
        let row =
            compile(&lowered.card, &Subtypes::default()).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_compiled(&row, mask, id);
    }
}

#[test]
fn battlefield_or_exile_targets_and_chosen_counter_cards_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("either_zone_target: SKIP: {}", ogram::ABSENT);
        return;
    };
    let ix = Index::open(&Release::open(&dir).expect("release")).expect("index");
    let bf_exile = (1u8 << zone_code(Zone::Battlefield)) | (1u8 << zone_code(Zone::Exile));
    let instant = ix
        .lower_one("048f4bb9-c5da-42d4-9af0-bd8754afce1a")
        .expect("index")
        .expect("048f4bb9");
    let row = compile(&instant.card, &Subtypes::default()).expect("048f4bb9 compiles");
    assert_eq!(row.targets.len(), 1);
    assert_eq!(row.targets[0].zones, bf_exile);

    let bug = ix
        .lower_one("afe11d79-1edd-4175-9cdd-11e475240e7a")
        .expect("index")
        .expect("afe11d79");
    let row = compile(&bug.card, &Subtypes::default()).expect("afe11d79 compiles");
    assert_eq!(row.abilities.len(), 1);
    assert_eq!(row.abilities[0].targets.len(), 1);
    assert_eq!(row.abilities[0].targets[0].zones, bf_exile);

    for id in [
        "868b3c65-d753-4f32-b6ca-31e58782ea92",
        "3ceb23f5-abb1-4569-a1e4-1eed9a9babcf",
    ] {
        let lowered = ix.lower_one(id).expect("index").expect(id);
        compile(&lowered.card, &Subtypes::default()).unwrap_or_else(|e| panic!("{id}: {e}"));
    }
}
