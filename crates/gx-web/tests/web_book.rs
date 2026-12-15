//! A web table's program (`gx_web::book::Book`) answers every `Program`
//! read as the `RealBook` it holds, the defaulted methods included. On main
//! before this change `Book` dropped `has_landwalk`, `Features::flex_mana` and
//! `basic_land_subtypes`, so web tables never applied landwalk in block
//! legality (CR 702.14) and never counted a land with a choice of colours in
//! autopay or the mana potential (CR 106.1). The first test is written in
//! main's API and fails there. The program is two invented cards built in
//! the IR, so no card release is needed.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana};
use gx_front::ir::filter::CardType;
use gx_front::ir::keyword::Keyword;
use gx_front::lower::Lowered;
use gx_server::real::RealBook;
use gx_view::ce::part::Program;
use gx_web::book::Book;

fn lowered(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.into(),
        name: id.into(),
        kinds: Default::default(),
        card,
        ..Default::default()
    }
}

/// "Stub Tide Strider": a 2/2 with islandwalk.
fn strider() -> Card {
    Card {
        types: vec![CardType::Creature],
        cost: Some(ManaCost {
            generic: 2,
            ..ManaCost::default()
        }),
        pt: Some((2, 2)),
        abilities: vec![Ability::Keyword(Keyword::Landwalk(0b10))],
        ..Card::default()
    }
}

/// "Stub Twin Shoal": a Plains Island land with `{T}: Add {W}` and `{T}: Add {U}`.
fn shoal() -> Card {
    let tap_for = |m| Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddMana(vec![(m, 1)])],
            ..Default::default()
        },
    };
    Card {
        types: vec![CardType::Land],
        subtypes: vec!["Plains".into(), "Island".into()],
        abilities: vec![tap_for(Mana::W), tap_for(Mana::U)],
        ..Card::default()
    }
}

fn build() -> RealBook {
    let cards = [lowered("a", strider()), lowered("b", shoal())];
    let refs: Vec<&Lowered> = cards.iter().collect();
    RealBook::of(&refs).expect("compiles")
}

fn program() -> &'static RealBook {
    Box::leak(Box::new(build()))
}

/// A web table over a program with an islandwalker and a two-colour land
/// applies landwalk and counts flex mana (fails on main: `Book` answered
/// the defaults, false, false and no subtypes).
#[test]
fn a_web_table_applies_landwalk_and_flex_mana() {
    let inner = program();
    let book = Book::Shared(inner);
    assert!(book.has_landwalk(), "landwalk (CR 702.14)");
    assert!(book.features().flex_mana, "a choice of colours (CR 106.1)");
    assert_ne!(book.basic_land_subtypes(), [0; 5]);
    assert_eq!(book.basic_land_subtypes(), inner.basic_land_subtypes());
    let own = Book::Own(std::sync::Arc::new(build()));
    assert!(own.has_landwalk() && own.features().flex_mana);
}

/// Every other read answers as the inner program, per card and per routine.
#[test]
fn a_web_table_reads_its_program_through() {
    let inner = program();
    let book = Book::Shared(inner);
    assert_eq!(book.has_entries(), inner.has_entries());
    assert_eq!(book.has_cost_mods(), inner.has_cost_mods());
    assert_eq!(book.has_part_filters(), inner.has_part_filters());
    for card in 1..=2u16 {
        assert_eq!(book.entry(card, 0), inner.entry(card, 0));
        assert_eq!(book.identity(card), inner.identity(card));
        assert_eq!(book.cost_mods(card, 0), inner.cost_mods(card, 0));
        assert_eq!(book.mode_targets(card), inner.mode_targets(card));
        assert_eq!(book.face(card, 0), inner.face(card, 0));
    }
    for routine in [0u16, 1, 0x2008, 0x4008, 0x6008] {
        assert_eq!(book.trigger_cond(routine), inner.trigger_cond(routine));
        assert_eq!(book.part_filter(routine, 0), inner.part_filter(routine, 0));
    }
}
