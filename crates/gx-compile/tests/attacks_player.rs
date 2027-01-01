//! The per-player attack row (#4403; CR 508.3b, 603.2c):
//! `TriggerEvent::AttacksPlayer` is the plain attack row with the batch bit and
//! the per-player bit (`this::PER_PLAYER`) and a trigger-time count of the
//! attackers of the event's player (`cond::ATTACKERS_ON_PLAYER`), at least
//! `min`. No seat relation: the attackers' filter says whose creatures count.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::filter::cmp;
use gx_prog::spell::{On, cond, seat, this};

fn row(min: u8) -> gx_compile::layout::TriggerRow {
    let ev = TriggerEvent::AttacksPlayer {
        attackers: Filter::Type(CardType::Creature),
        min,
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    };
    layout::trigger_row(&ev, &body, &Subtypes::default()).expect("the row compiles")
}

/// The row bits: an attack row, any seat, batch and per-player, one count.
#[test]
fn the_row_counts_the_attackers_of_one_player() {
    for min in [1, 2, 3] {
        let r = row(min);
        assert_eq!(r.on, On::Attacks);
        assert_eq!(r.seat, seat::ANY);
        assert_eq!(
            r.this & (this::BATCH | this::PER_PLAYER),
            this::BATCH | this::PER_PLAYER
        );
        assert_eq!(r.this & this::GROUP, 0);
        assert_eq!(r.cond.kind, cond::ATTACKERS_ON_PLAYER);
        assert_eq!(r.cond.cmp, cmp::GE);
        assert_eq!(i32::from(r.cond.value), i32::from(min));
    }
}

fn each_row(opponents: bool, walkers: bool) -> gx_compile::layout::TriggerRow {
    let ev = TriggerEvent::AttacksEachDefender {
        attackers: Filter::Type(CardType::Creature),
        min: 2,
        players: if opponents {
            PlayerSet::Opponents(PlayerRef::You)
        } else {
            PlayerSet::All
        },
        walkers,
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Draw(
            PlayerSet::One(PlayerRef::You),
            Value::Fixed(1),
        )],
        ..Default::default()
    };
    layout::trigger_row(&ev, &body, &Subtypes::default()).expect("the row compiles")
}

/// The defender bits say whose seat or planeswalker the row hears, and the
/// count reads the defender's attackers, planeswalkers included, only when
/// the row hears them.
#[test]
fn the_defender_row_names_its_defenders() {
    let r = each_row(true, true);
    assert_eq!(r.on, On::Attacks);
    assert_eq!(r.seat, seat::OTHERS | seat::WALKERS);
    assert_eq!(r.cond.kind, cond::ATTACKERS_ON_DEFENDER);
    assert_eq!(i32::from(r.cond.value), 2);
    assert_eq!(
        r.this & (this::BATCH | this::PER_PLAYER),
        this::BATCH | this::PER_PLAYER
    );
    assert_eq!(each_row(false, true).seat, seat::WALKERS);
    let r = each_row(true, false);
    assert_eq!(r.seat, seat::OTHERS);
    assert_eq!(r.cond.kind, cond::ATTACKERS_ON_PLAYER);
}

/// Real cards of the pool (Oracle ids) that read the batch compile to a row
/// with the per-player bit; the compile result of each is reported.
#[test]
fn real_cards_compile_with_a_per_player_row() {
    use gx_front::census::Schema;
    use gx_front::{lower, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("attacks_player: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [&str; 8] = [
        "e3b70a85-4296-411f-a673-7992b0c8a9aa",
        "467c9fe6-d1d3-4242-bc0c-e522b4f21d56",
        "9b836c32-84f0-41ae-b7d9-67b92c743c60",
        "adfd6c2d-a7f8-4f5c-bc31-d65c8150ed49",
        "fec6a4a7-4ded-4062-b99b-c1826dea7113",
        "2962cfc6-6557-4aee-a95a-8ca3bb06eb29",
        "72eabfcc-61b6-4a07-9a9c-b40a9c05cf66",
        "9cb741ae-14d6-4a8d-bfad-703abfe3682c",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let st = Subtypes::default();
    let mut seen = 0;
    rel.faces(|f, _| {
        if !IDS.contains(&f.oracle_id.as_str()) {
            return;
        }
        seen += 1;
        let card = lower::judge(&schema, f)
            .unwrap_or_else(|r| panic!("{} refuses: {r:?}", f.oracle_id))
            .card;
        let r = layout::compile(&card, &st).unwrap_or_else(|e| panic!("{}: {e}", f.oracle_id));
        let n = r
            .triggers
            .iter()
            .filter(|t| t.on == On::Attacks && t.this & this::PER_PLAYER != 0)
            .count();
        assert_eq!(n, 1, "{}: one per-player attack row", f.oracle_id);
    })
    .expect("the faces read");
    assert_eq!(seen, IDS.len());
}
