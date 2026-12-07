//! Saga chapter rows and the intrinsic lore entry (CR 715.2b, 715.2d,
//! 715.3a): a lowered Saga compiles one `On::Chapter` trigger per chapter
//! (about its own Saga), `Row::chapters` and `Row::final_chapter`, and enters
//! with one lore counter. Real faces of the pinned release; a hand-built face
//! checks the shape without card data.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, compile};
use gx_compile::routine::counter::LORE;
use gx_front::{lower, ogram};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::value::Value;
use gx_prog::spell::{On, this};

const THREE: &str = "1ae54fe7-b1d3-4c13-a8ef-f502cf3eb1a0";
const FOUR: &str = "58934f6d-1aa2-414c-85c6-955a1e26d675";
const CREATURE: &str = "0d054301-8465-4a4c-91e7-9a28dda92e57";

/// The compiled row of the release face with Oracle id `id`, `None` without data.
fn real(id: &str) -> Option<Row> {
    let Some(dir) = ogram::default_dir() else {
        println!("saga_rows: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = gx_front::census::Schema::new(&rel.schema).expect("schema types");
    let mut row = None;
    rel.faces(|f, _| {
        if f.oracle_id == id {
            let l = lower::judge(&schema, f).expect("the Saga lowers");
            row = Some(compile(&l.card, &Subtypes::default()).expect("the Saga compiles"));
        }
    })
    .expect("faces read");
    assert!(row.is_some(), "the Saga is in the release");
    row
}

/// Every chapter trigger is an `On::Chapter` row about its own Saga.
fn assert_rows(r: &Row, chapters: &[u8]) {
    assert_eq!(r.chapters, chapters);
    assert_eq!(r.final_chapter, *chapters.iter().max().expect("chapters"));
    assert_eq!(r.triggers.len(), chapters.len());
    for t in &r.triggers {
        assert_eq!(t.on, On::Chapter);
        assert_eq!(t.this & this::SOURCE, this::SOURCE, "about this Saga");
    }
    // CR 715.3a: it enters with one lore counter, in the first free pair.
    assert_eq!(r.enter.counters[0], (LORE, 1, false));
}

#[test]
fn three_chapter_saga_row() {
    if let Some(r) = real(THREE) {
        assert_rows(&r, &[1, 2, 3]);
    }
}

#[test]
fn four_chapter_saga_row() {
    if let Some(r) = real(FOUR) {
        assert_rows(&r, &[1, 2, 3, 4]);
    }
}

#[test]
fn creature_saga_row() {
    if let Some(r) = real(CREATURE) {
        assert!(r.final_chapter >= 2);
        assert_eq!(r.enter.counters[0], (LORE, 1, false));
    }
}

fn chapter(n: u8) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Chapter(n),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            ..Default::default()
        },
    }
}

fn saga(abilities: Vec<Ability>, subtype: &str) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        subtypes: vec![subtype.into()],
        abilities,
        ..Card::default()
    }
}

/// CR 715.2d: the final chapter is the greatest number, whatever the printed
/// order; `chapters` stays aligned with the triggers (a non-chapter trigger is 0).
#[test]
fn out_of_order_chapters_and_aligned_list() {
    let c = saga(vec![chapter(1), chapter(3), chapter(2), chapter(4)], "Saga");
    let r = compile(&c, &Subtypes::default()).expect("compiles");
    assert_eq!(r.chapters, [1, 3, 2, 4]);
    assert_eq!(r.final_chapter, 4);
}

/// A face with no chapter has no chapter data and no lore entry; a chapter on
/// a face that is not a Saga gets no intrinsic entry (CR 715.3a is the Saga's).
#[test]
fn no_chapter_no_lore_entry() {
    let c = saga(vec![], "Saga");
    let r = compile(&c, &Subtypes::default()).expect("compiles");
    assert!(r.chapters.is_empty() && r.final_chapter == 0);
    assert_eq!(r.enter.counters[0].0, 0);
    let r = compile(&saga(vec![chapter(1)], "Aura"), &Subtypes::default()).expect("compiles");
    assert_eq!((r.final_chapter, r.enter.counters[0].0), (1, 0));
}

/// No free counter pair for the lore counter refuses by name.
#[test]
fn full_entry_counters_refuse() {
    use gx_ir::effect::Counter;
    use gx_ir::enter::Entry;
    let enter = Ability::Enter(Box::new(Entry {
        counters: vec![
            (Counter::PlusOne, Value::Fixed(1)),
            (Counter::Stun, Value::Fixed(1)),
        ],
        ..Entry::default()
    }));
    let c = saga(vec![enter, chapter(1)], "Saga");
    assert_eq!(
        compile(&c, &Subtypes::default()).err().as_deref(),
        Some("compile:entry counters")
    );
}

/// CR 702.155a, 715.3b: a Saga with read ahead has no intrinsic lore entry (it
/// chooses its count as it enters, CR 702.155b) and its row says so; one
/// without it keeps the entry and no flag.
#[test]
fn read_ahead_saga_has_no_intrinsic_lore_entry() {
    let ahead = saga(
        vec![Ability::Keyword(Keyword::ReadAhead), chapter(1), chapter(2)],
        "Saga",
    );
    let r = compile(&ahead, &Subtypes::default()).expect("compiles");
    assert!(r.read_ahead);
    assert_eq!(
        (r.chapters.as_slice(), r.final_chapter),
        ([1, 2].as_slice(), 2)
    );
    assert_eq!(r.enter.counters[0].0, 0, "no intrinsic lore counter");
    let plain = compile(&saga(vec![chapter(1)], "Saga"), &Subtypes::default()).expect("compiles");
    assert!(!plain.read_ahead);
    assert_eq!(plain.enter.counters[0], (LORE, 1, false));
}

/// CR 702.155c: a second instance changes nothing.
#[test]
fn a_second_read_ahead_changes_nothing() {
    let abilities = vec![
        Ability::Keyword(Keyword::ReadAhead),
        Ability::Keyword(Keyword::ReadAhead),
        chapter(1),
    ];
    let r = compile(&saga(abilities, "Saga"), &Subtypes::default()).expect("compiles");
    assert!(r.read_ahead);
    assert_eq!(r.enter.counters[0].0, 0);
}
