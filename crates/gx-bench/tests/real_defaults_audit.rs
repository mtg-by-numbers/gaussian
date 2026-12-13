//! The evidence behind the `KEPT` lines of `real_program_defaults.rs`: a default that
//! `RealBook` leaves is right only while no card of the kind it answers for compiles, or
//! while the row carries the fact another way. Each test here fails the day that stops
//! being so, and says which line to revisit. The pool tests skip, saying so, when the
//! card-data release is absent.

gx_alloc::install!();

#[path = "pinned_cards/mod.rs"]
mod pinned;

use gx_bench::real::RealBook;
use gx_bench::real::rows::compile_row;
use gx_compile::class::{ClassBar, compile_class};
use gx_compile::filter::Subtypes;
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::card::{Card, Layout};
use gx_front::ir::cost::ManaCost;
use gx_front::ir::keyword::Keyword;
use gx_front::lower::{self, Lowered};
use gx_view::ce::part::Program;
use gx_view::trig_index::{flags, program_entry};

/// A real card with a "one or more" trigger (CR 603.2c), by Oracle id.
const BATCH_CARD: &str = "01c179aa-533e-47e1-b6e5-c35587a39680";

/// `trigger_batch` stays at its default, false, in `RealBook`: a compiled row carries the
/// mark as `this::BATCH` on its trigger, and `program_entry` turns that into the index
/// flag, so the batch trigger fires once per batch without the method (CR 603.2c).
#[test]
fn a_real_batch_trigger_is_marked_by_its_row() {
    let Some(rel) = pinned::release("real_defaults_audit") else { return };
    let cards = pinned::lower_with_basics(&rel, &[BATCH_CARD]);
    let book = RealBook::of(&cards.iter().collect::<Vec<_>>()).expect("the cards compile");
    let marked: Vec<_> = (0u8..8)
        .map_while(|i| book.trigger(1, 0, i))
        .filter(|t| t.this & gx_prog::spell::this::BATCH != 0)
        .collect();
    assert!(!marked.is_empty(), "the card has a batch trigger row");
    for t in marked {
        assert!(!book.trigger_batch(t.effect.routine), "the method is the stand-in's mark only");
        assert_ne!(program_entry(&t, 0).0.flags & flags::BATCH, 0, "the row alone sets the index flag");
    }
}

/// A real card that enters prepared (CR 723.3a), by Oracle id.
const PREPARED_CARD: &str = "02125db4-4507-467a-ac0c-406de2c7d533";

/// `has_prepare` and `enters_prepared` stay at their defaults, false, in `RealBook`: the
/// engine does not ask either (it reads `Entry::prepared` from `entry`), and `RealBook`
/// serves that row for a card that enters prepared (CR 723.3a, 614.1c).
#[test]
fn a_real_card_that_enters_prepared_says_so_in_its_entry() {
    let Some(rel) = pinned::release("real_defaults_audit") else { return };
    let cards = pinned::lower_with_basics(&rel, &[PREPARED_CARD]);
    let book = RealBook::of(&cards.iter().collect::<Vec<_>>()).expect("the cards compile");
    assert!(book.entry(1, 0).prepared, "the entry row of the card carries the mark");
}

/// Every card and face of `l`.
fn faces(l: &Lowered) -> impl Iterator<Item = &Card> {
    std::iter::once(&l.card).chain(l.faces.iter())
}

fn abilities_of(c: &Card) -> impl Iterator<Item = &Ability> {
    c.abilities.iter()
}

/// No card of the pool lowers to a layout, ability or keyword whose `RealBook` default is
/// "none": a meld pair (`meld_pair`), a Room (`has_rooms`, `trigger_door`), a counter band
/// (`has_bands`, `trigger_band`, `ability_band`), mutate (`has_mutate`, `mutate_target`)
/// and an Ascend permanent (`has_ascend`, CR 702.131b) all stay out of the compiled rows,
/// by a refusal or because the front never builds them.
#[test]
fn no_pool_card_needs_a_default_of_a_kind_that_is_refused() {
    let Some(rel) = pinned::release("real_defaults_audit") else { return };
    let pool = lower::cached(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut compiled = 0;
    for l in &pool {
        assert!(!matches!(l.layout, Layout::Meld | Layout::Room), "{}: a {:?} lowers: `meld_pair`, `has_rooms`", l.oracle_id, l.layout);
        let Ok(row) = compile_row(l, &st) else { continue };
        compiled += 1;
        assert!(!row.ascend, "{}: an Ascend permanent compiles: `has_ascend`", l.oracle_id);
        for c in faces(l) {
            for a in abilities_of(c) {
                let kind = match a {
                    Ability::CounterBand(_) => "counter band: `has_bands`",
                    Ability::Keyword(Keyword::Mutate(_)) => "mutate: `has_mutate`",
                    Ability::Triggered { event: TriggerEvent::Mutates(_), .. } => "mutates trigger: `has_mutate`",
                    Ability::Triggered {
                        event: TriggerEvent::UnlocksThisDoor | TriggerEvent::FullyUnlocks(_),
                        ..
                    } => "door trigger: `has_rooms`, `trigger_door`",
                    _ => continue,
                };
                // A face is compiled alone by the program; its row must refuse.
                assert!(gx_compile::layout::compile(c, &st).is_err(), "{}: a {kind} compiles", l.oracle_id);
            }
        }
    }
    assert!(compiled > 10_000, "the pool compiles ({compiled} rows)");
}

/// `record_min_level` stays 0 in `RealBook`: `ClassRows` has a minimum level only for a
/// static, a trigger and an activated ability, so a level-2 or level-3 ability that writes a
/// face-wide record (a cost modifier, a casting record, a characteristic-defining ability,
/// an entry) is refused when the Class face compiles (CR 717.2a). A card compiling with one
/// would be ungated, and this test fails when the refusal goes.
#[test]
fn a_class_level_record_outside_the_gated_tables_is_refused() {
    let bar = ClassBar { cost: ManaCost::default(), first: 1 };
    let card = Card {
        abilities: vec![Ability::CantBeCountered, Ability::CantBeCountered],
        ..Card::default()
    };
    let err = compile_class(&card, &[bar], &Subtypes::default()).expect_err("a level-2 face-wide ability is refused");
    assert!(err.contains("class level-gated ability"), "{err}");
}

/// Real cards with mana limited to creature spells of the type their source chose (CR 106.6,
/// 205.3m, 607.2d), by Oracle id.
const CHOSEN_TYPE_CARDS: [&str; 2] = [
    "584b15f2-6ae9-413a-8b8d-9244dbea4878",
    "9e62f30d-3130-416e-b459-48b5f71f8be9",
];

/// `creature_rank` and `chosen_type_mana` are overridden in `RealBook`: a plain program built
/// from a real card with such mana (no wrapper) has the mana, ranks its creature types from 1 and
/// leaves a land type unranked. Without the override a real game gives the mana the default.
#[test]
fn a_real_cards_chosen_type_mana_reaches_a_plain_real_book() {
    let Some(rel) = pinned::release("real_defaults_audit") else { return };
    let pool = lower::cached(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let creature = pool
        .iter()
        .find(|l| {
            l.card.types.contains(&gx_front::ir::filter::CardType::Creature)
                && !l.card.subtypes.is_empty()
                && !matches!(l.layout, Layout::Meld | Layout::Room)
                && compile_row(l, &st).is_ok()
        })
        .expect("a creature with a type compiles");
    let mut cards = pinned::lower_with_basics(&rel, &CHOSEN_TYPE_CARDS);
    cards.push(creature.clone());
    let book = RealBook::of(&cards.iter().collect::<Vec<_>>()).expect("the cards compile");
    assert!(book.has_restricted_mana(), "the class byte 1 marks the program restricted");
    assert!(book.chosen_type_mana(), "the program has mana of the chosen type");
    let ranks: Vec<u8> = (1..book.subtype_id_end()).map(|id| book.creature_rank(id)).collect();
    // A type no card names can be chosen too: it has the last rank, and its mana pays for a
    // creature of every type (CR 702.73a).
    let unnamed = (1..).zip(&ranks).filter(|&(_, &r)| r == 127).count();
    assert!(unnamed > 200, "the unnamed creature types share the last rank: {unnamed}");
    assert!((1..).zip(&ranks).all(|(id, &r)| r != 0 || !book.is_creature_subtype(id)), "every creature type has a rank");
    let mut seen: Vec<u8> = ranks.iter().copied().filter(|&r| r != 0 && r != 127).collect();
    assert!(!seen.is_empty(), "a creature type has a rank");
    seen.sort_unstable();
    assert_eq!(seen, (1..=seen.len() as u8).collect::<Vec<_>>(), "ranks run from 1, each once");
    let land = |r: &u8, id: u16| *r == 0 || !["Plains", "Island", "Swamp"].contains(&book.subtype_name(id).unwrap_or(""));
    assert!((1..).zip(&ranks).all(|(id, r)| land(r, id)), "a land type has no rank");
}
