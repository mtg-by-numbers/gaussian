//! Protection from a quality that is not a colour compiles to the keyword's
//! signature bit, bit 6 of the face's protection byte and one compiled filter
//! on the row (CR 702.16a); a face holding more qualities than the row has
//! room for refuses `engine:protection quality`. Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_compile::layout::{Row, compile};
use gx_compile::mech::{MAX_PROTECTION_FILTERS, PROTECTED_BY_FILTER, PROTECTED_FROM_EVERYTHING};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Colour, Filter, Prop};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::{Cmp, Value as Num};
use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, sig};
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;

fn case(card: &Card) -> Result<Row, String> {
    compile(card, &Subtypes::default())
}

/// A creature with one subtype quality: protection from Walls.
fn wall_card() -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::Subtype("Wall".to_owned()),
        )))],
        ..Card::default()
    }
}

#[test]
fn a_subtype_quality_sets_the_bit_and_compiles_one_filter() {
    let row = case(&wall_card()).expect("the creature compiles");
    assert_eq!(row.keywords & kw::PROTECTION, kw::PROTECTION);
    assert_eq!(row.mech.protection, PROTECTED_BY_FILTER);
    assert_eq!(row.mech.protection & 0x1f, 0, "no colour is protected from");
    assert_eq!(row.protection_filters.len(), 1);
    let f = &row.protection_filters[0];
    assert_ne!(*f, gx_prog::filter::Filter::ANY);
    // "Wall" is the first subtype the program numbers, so id 1.
    assert_eq!(f.atoms_n, 1);
    assert_eq!(f.atoms[0].kind, atom::SUBTYPE);
    assert_eq!(f.atoms[0].value, 1);
}

#[test]
fn a_card_type_quality_compiles_its_own_filter() {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::Type(CardType::Artifact),
        )))],
        ..Card::default()
    };
    let row = case(&card).expect("the creature compiles");
    assert_eq!(row.mech.protection, PROTECTED_BY_FILTER);
    assert_eq!(row.protection_filters.len(), 1);
    assert_eq!(row.protection_filters[0].atoms_n, 0);
    assert_eq!(row.protection_filters[0].n, 1);
}

#[test]
fn a_colour_quality_still_sets_the_colour_byte_and_no_filter() {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Keyword(Keyword::Protection(1))],
        ..Card::default()
    };
    let row = case(&card).expect("the creature compiles");
    assert_eq!(row.mech.protection, 1);
    assert!(row.protection_filters.is_empty());
}

#[test]
fn more_qualities_than_the_row_holds_refuse() {
    let mut card = wall_card();
    card.abilities = (0..=MAX_PROTECTION_FILTERS)
        .map(|i| {
            Ability::Keyword(Keyword::ProtectionFrom(Box::new(Filter::Subtype(format!(
                "Wall{i}"
            )))))
        })
        .collect();
    assert_eq!(
        case(&card).err(),
        Some("engine:protection quality".to_owned())
    );
}

#[test]
fn a_filter_the_compiler_cannot_read_refuses() {
    // A number that is not a constant has no filter literal (CR 107.3a).
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::Compare(Prop::ManaValue, Cmp::Le, Num::X),
        )))],
        ..Card::default()
    };
    assert_eq!(case(&card).err(), Some("engine:filter number".to_owned()));
}

#[test]
fn a_granted_non_colour_quality_refuses() {
    // A layer-6 part carries a colours mask, not a filter (CR 613.1f, 702.16a).
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::GrantKeyword(Keyword::ProtectionFrom(Box::new(
                Filter::Subtype("Wall".to_owned()),
            )))],
            cond: None,
        })],
        ..Card::default()
    };
    assert_eq!(
        case(&card).err(),
        Some("engine:granted protection quality".to_owned())
    );
}

/// A creature protected from `quality`, compiled.
fn protected_from(quality: Filter) -> Row {
    case(&Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Keyword(Keyword::ProtectionFrom(Box::new(quality)))],
        ..Card::default()
    })
    .expect("the creature compiles")
}

/// A source object: card types `ty` (`layout::types` mask), colour index
/// `colour` (CR 105.1: W U B R G is 0 to 4), first subtype id `subtype`.
fn source(ty: u16, colour: Option<u32>, subtype: u16) -> Candidate {
    let c = colour.map_or(0, |i| 1u128 << (sig::COLOURS + i));
    Candidate {
        sig: u128::from(ty) << sig::TYPES | c,
        subtypes: [subtype, 0, 0, 0],
        ..Candidate::default()
    }
}

/// Whether the row's one compiled quality matches `src`.
fn matches(row: &Row, src: &Candidate) -> bool {
    assert_eq!(row.protection_filters.len(), 1);
    pf::test(&row.protection_filters[0], src, &FilterCx::default())
}

const RED: Option<u32> = Some(3);
const GREEN: Option<u32> = Some(4);

#[test]
fn red_creatures_is_both_qualities_not_either() {
    // "Protection from red creatures" (CR 702.16a): a red creature, and not a
    // red instant or a green creature.
    let row = protected_from(Filter::AllOf(vec![
        Filter::Colour(Colour::R),
        Filter::Type(CardType::Creature),
    ]));
    assert_eq!(row.mech.protection, PROTECTED_BY_FILTER);
    assert!(matches(&row, &source(types::CREATURE, RED, 0)));
    assert!(!matches(&row, &source(types::INSTANT, RED, 0)));
    assert!(!matches(&row, &source(types::CREATURE, GREEN, 0)));
}

#[test]
fn an_each_list_matches_either_quality() {
    // "Protection from Walls and from artifacts" (CR 702.16a): either one.
    let row = protected_from(Filter::AnyOf(vec![
        Filter::Subtype("Wall".to_owned()),
        Filter::Type(CardType::Artifact),
    ]));
    assert!(matches(&row, &source(types::CREATURE, None, 1)));
    assert!(matches(&row, &source(types::ARTIFACT, None, 0)));
    assert!(!matches(&row, &source(types::CREATURE, RED, 0)));
}

#[test]
fn a_mana_value_quality_reads_the_mana_value() {
    let row = protected_from(Filter::Compare(Prop::ManaValue, Cmp::Le, Num::Fixed(3)));
    let mut src = source(types::CREATURE, None, 0);
    src.mana_value = 3;
    assert!(matches(&row, &src));
    src.mana_value = 4;
    assert!(!matches(&row, &src));
}

#[test]
fn a_quality_matching_every_object_is_protection_from_everything() {
    // CR 702.16j: the inline bit, never a filter that matches every object.
    let row = protected_from(Filter::Any);
    assert_eq!(row.mech.protection, PROTECTED_FROM_EVERYTHING);
    assert!(row.protection_filters.is_empty());
}

#[test]
fn a_quality_that_reads_the_entry_choice_refuses() {
    // The protection checks fill only the protected permanent's controller, so
    // a chosen-type atom would match nothing: refuse rather than drop it.
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Keyword(Keyword::ProtectionFrom(Box::new(
            Filter::ChosenType,
        )))],
        ..Card::default()
    };
    assert_eq!(
        case(&card).err(),
        Some("engine:protection quality".to_owned())
    );
}
