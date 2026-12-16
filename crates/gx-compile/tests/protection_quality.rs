//! Protection from a quality that is not a colour compiles to the keyword's
//! signature bit, bit 6 of the face's protection byte and one compiled filter
//! on the row (CR 702.16a); a face holding more qualities than the row has
//! room for refuses `engine:protection quality`. Invented cards only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types;
use gx_compile::layout::{Row, compile};
use gx_compile::mech::{
    MAX_PROTECTION_FILTERS, PROTECTED_BY_CHOSEN, PROTECTED_BY_FILTER, PROTECTED_FROM_EVERYTHING,
};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Colour, Filter, Prop};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::{Cmp, Value as Num};
use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, sig, status};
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

/// A static that grants `q` to its own object.
fn granting(q: Filter) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Static(StaticAbility {
            scope: Scope::This,
            changes: vec![Change::GrantKeyword(Keyword::ProtectionFrom(Box::new(q)))],
            cond: None,
        })],
        ..Card::default()
    }
}

#[test]
fn a_granted_non_colour_quality_compiles_to_a_filter_id() {
    // A layer-6 part carries the quality's id in its top byte, with the
    // filtered flag in the colours byte (CR 613.1f, 702.16a).
    let st = Subtypes::default();
    let row = compile(&granting(Filter::Subtype("Wall".to_owned())), &st).expect("compiles");
    let arg = row.statics[0].parts[0].op;
    let gx_compile::statics::Op::AddKeywords(m) = arg else {
        panic!("{arg:?}");
    };
    assert_eq!(m & kw::PROTECTION, kw::PROTECTION);
    assert_eq!(m >> 48 & 0xff, u64::from(PROTECTED_BY_FILTER));
    assert_eq!(m >> 56, 1, "the first quality is id 1");
    let table = st.granted_protections();
    assert_eq!(table.len(), 1);
    assert_eq!(table[0].atoms[0].kind, atom::SUBTYPE);
    // The same quality again shares its id; another takes the next.
    let again = compile(&granting(Filter::Subtype("Wall".to_owned())), &st).expect("compiles");
    let other = compile(&granting(Filter::Type(CardType::Artifact)), &st).expect("compiles");
    let id = |r: &Row| match r.statics[0].parts[0].op {
        gx_compile::statics::Op::AddKeywords(m) => m >> 56,
        o => panic!("{o:?}"),
    };
    assert_eq!((id(&again), id(&other)), (1, 2));
    assert_eq!(st.granted_protections().len(), 2);
}

#[test]
fn a_static_granted_chosen_colour_or_type_compiles_and_effects_keep_refusing() {
    let st = Subtypes::default();
    let op_bits = |r: &Row| match r.statics[0].parts[0].op {
        gx_compile::statics::Op::AddKeywords(m) => m,
        o => panic!("{o:?}"),
    };
    let cm = op_bits(&compile(&granting(Filter::ChosenColour), &st).expect("chosen colour"));
    assert_eq!((cm & kw::PROTECTION, cm >> 48 & 0xff, cm >> 56), (kw::PROTECTION, u64::from(PROTECTED_BY_CHOSEN), 0));
    assert!(st.granted_protections().is_empty());

    let tm = op_bits(&compile(&granting(Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::ChosenType])), &st).expect("chosen type"));
    assert_eq!((tm >> 48 & 0xff, tm >> 56), (u64::from(PROTECTED_BY_FILTER | PROTECTED_BY_CHOSEN), 1));
    assert_eq!(st.granted_protections().len(), 1);

    let spell = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(gx_ir::effect::Body {
            effects: vec![gx_ir::effect::Effect::Continuous(gx_ir::continuous::Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes: vec![Change::GrantKeyword(Keyword::ProtectionFrom(Box::new(Filter::ChosenColour)))],
                on: gx_ir::effect::Recipient::Objects(gx_ir::filter::ObjSet::One(gx_ir::filter::ObjRef::Source)),
            })],
            ..gx_ir::effect::Body::default()
        })],
        ..Card::default()
    };
    assert_eq!(case(&spell).err(), Some("engine:granted protection quality".to_owned()));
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
        subtypes: [subtype, 0, 0, 0, 0, 0, 0, 0],
        ..Candidate::default()
    }
}

/// Whether the row's one compiled quality matches `src`.
fn matches(row: &Row, src: &Candidate) -> bool {
    assert_eq!(row.protection_filters.len(), 1);
    pf::test(&row.protection_filters[0], src, &FilterCx::default())
}

/// Whether the row's one compiled quality matches `src` in context `cx`.
fn matches_cx(row: &Row, src: &Candidate, cx: &FilterCx) -> bool {
    assert_eq!(row.protection_filters.len(), 1);
    pf::test(&row.protection_filters[0], src, cx)
}

/// A source with colour indexes `cs` (CR 105.1: W U B R G are 0 to 4), and
/// the colourless and multicoloured bits `chars`' colour byte derives.
fn coloured(cs: &[u32]) -> Candidate {
    let mut sig = cs.iter().fold(0u128, |s, &i| s | 1 << (sig::COLOURS + i));
    if cs.is_empty() {
        sig |= 1 << (sig::COLOURS + 5);
    }
    if cs.len() >= 2 {
        sig |= 1 << (sig::COLOURS + 6);
    }
    Candidate {
        sig,
        ..Candidate::default()
    }
}

/// A source with status bit `b` set (02-signature order).
fn statused(b: u32) -> Candidate {
    Candidate {
        sig: 1u128 << (sig::STATUS + b),
        ..Candidate::default()
    }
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
fn a_multicoloured_quality_reads_the_colour_count() {
    // CR 105.2b: two or more colours, and neither one colour nor none.
    let row = protected_from(Filter::Multicoloured);
    assert_eq!(row.mech.protection, PROTECTED_BY_FILTER);
    assert!(matches(&row, &coloured(&[3, 4])));
    assert!(!matches(&row, &coloured(&[3])));
    assert!(!matches(&row, &coloured(&[])));
}

#[test]
fn a_monocoloured_quality_reads_exactly_one_colour() {
    // CR 105.2a: "monocoloured" is one colour: not multicoloured, not
    // colourless.
    let row = protected_from(Filter::AllOf(vec![
        Filter::Not(Box::new(Filter::Multicoloured)),
        Filter::Not(Box::new(Filter::Colourless)),
    ]));
    assert!(matches(&row, &coloured(&[4])));
    assert!(!matches(&row, &coloured(&[3, 4])));
    assert!(!matches(&row, &coloured(&[])));
}

#[test]
fn a_spell_quality_reads_the_stack_status() {
    // CR 109.2, 112.1: an instant spell is on the stack and an instant.
    let row = protected_from(Filter::AllOf(vec![
        Filter::Spell,
        Filter::Type(CardType::Instant),
    ]));
    let mut instant = statused(status::SPELL);
    instant.sig |= u128::from(types::INSTANT) << sig::TYPES;
    assert!(matches(&row, &instant));
    let mut creature = statused(status::SPELL);
    creature.sig |= u128::from(types::CREATURE) << sig::TYPES;
    assert!(!matches(&row, &creature));
    let mut card = statused(status::PERMANENT);
    card.sig |= u128::from(types::INSTANT) << sig::TYPES;
    assert!(!matches(&row, &card));
}

#[test]
fn a_permanent_quality_reads_the_permanent_status() {
    // CR 110.1: a permanent, and not a card in another zone.
    let row = protected_from(Filter::Permanent);
    assert!(matches(&row, &statused(status::PERMANENT)));
    assert!(!matches(&row, &statused(status::CARD)));
}

#[test]
fn a_chosen_colour_quality_reads_the_chosen_colour() {
    // CR 607.2, 105.1: the source is the colour the protected permanent chose.
    let row = protected_from(Filter::ChosenColour);
    assert_eq!(
        row.mech.protection,
        PROTECTED_BY_FILTER | PROTECTED_BY_CHOSEN
    );
    let chosen = FilterCx {
        chosen_colour: 3,
        ..FilterCx::default()
    };
    assert!(matches_cx(&row, &coloured(&[3]), &chosen));
    assert!(!matches_cx(&row, &coloured(&[4]), &chosen));
    assert!(!matches_cx(&row, &coloured(&[3]), &FilterCx::default()));
}

#[test]
fn a_quality_that_reads_the_entry_choice_compiles_and_marks_the_byte() {
    // CR 607.2: the protection checks fill their filter context from the
    // protected permanent's own choice, so a chosen-type atom is kept and the
    // byte carries the bit that says the checks must read it.
    let row = protected_from(Filter::ChosenType);
    assert_eq!(
        row.mech.protection,
        PROTECTED_BY_FILTER | PROTECTED_BY_CHOSEN
    );
    let chosen = FilterCx {
        chosen_type: 1,
        ..FilterCx::default()
    };
    let wall = source(types::CREATURE, None, 1);
    assert!(matches_cx(&row, &wall, &chosen));
    assert!(!matches_cx(&row, &wall, &FilterCx::default()));
    assert!(!matches_cx(
        &row,
        &source(types::CREATURE, None, 2),
        &chosen
    ));
}
