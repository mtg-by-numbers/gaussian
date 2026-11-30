//! A web table's program (`gx_web::book::Book`) answers every `Program`
//! read as the `RealBook` it holds, the defaulted methods included: a
//! method `Book` did not forward answered the default, so web tables never
//! applied landwalk (CR 702.14) or counted a land with a choice of colours
//! twice in the mana potential (CR 106.1). The program is built from two
//! invented cards in the IR, so no card release is needed.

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

/// "Stub Twin Shoal": a land with `{T}: Add {W}` and `{T}: Add {U}`.
fn shoal() -> Card {
    let tap_for = |m| Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddMana(vec![(m, 1)])],
        },
    };
    Card {
        types: vec![CardType::Land],
        abilities: vec![tap_for(Mana::W), tap_for(Mana::U)],
        ..Card::default()
    }
}

#[test]
fn a_web_table_reads_its_program_through() {
    let cards = [lowered("a", strider()), lowered("b", shoal())];
    let refs: Vec<&Lowered> = cards.iter().collect();
    let inner: &'static RealBook = Box::leak(Box::new(RealBook::of(&refs).expect("compiles")));
    // The inner program answers something other than the defaults.
    assert!(inner.has_landwalk());
    assert!(inner.has_flex_mana());
    assert_ne!(inner.basic_land_subtypes(), [0; 5]);
    let book = Book::Shared(inner);
    assert_eq!(book.has_landwalk(), inner.has_landwalk());
    assert_eq!(book.has_flex_mana(), inner.has_flex_mana());
    assert_eq!(book.basic_land_subtypes(), inner.basic_land_subtypes());
    // The wave 10 reads, per card and per routine.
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
