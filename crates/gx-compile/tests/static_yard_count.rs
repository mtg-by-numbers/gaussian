//! "As long as there are `n` or more [cards] in your graveyard" (CR 611.3a,
//! 404.1, 205.2a): a static gated on `StaticCond::YardAtLeast` compiles to
//! the `YARD_AT_LEAST` code with a card-type mask and the least count, and
//! refuses by name a filter the mask cannot hold. Invented statics only (no
//! card data).

gx_alloc::install!();

use gx_compile::filter::{Subtypes, type_bit};
use gx_compile::statics::{StaticRow, cond, row};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

fn compile(filter: Filter, n: u8) -> Result<StaticRow, String> {
    let s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Pump {
            power: Amount::Fixed(2),
            toughness: Amount::Fixed(1),
        }],
        cond: Some(StaticCond::YardAtLeast {
            filter: Box::new(filter),
            n,
        }),
    };
    row(&s, &Subtypes::default(), &mut Vec::new())
}

/// CR 611.3a: threshold counts every card, so the mask is empty and `n` is
/// kept. A stub that dropped the condition fails the code.
#[test]
fn any_card_is_an_empty_mask() {
    let r = compile(Filter::Any, 7).expect("compiles");
    assert_eq!(r.cond, cond::YARD_AT_LEAST);
    assert_eq!(r.arg, (0, 7));
    assert_eq!(r.cond_filter, None);
}

/// CR 205.2a: "instant and/or sorcery cards" and one card type are masks of
/// those types.
#[test]
fn card_types_are_the_mask() {
    let spells = Filter::AnyOf(vec![
        Filter::Type(CardType::Instant),
        Filter::Type(CardType::Sorcery),
    ]);
    let r = compile(spells, 2).expect("compiles");
    let want = (1u16 << type_bit(CardType::Instant)) | (1u16 << type_bit(CardType::Sorcery));
    assert_eq!(r.arg, (want, 2));
    let r = compile(Filter::Type(CardType::Creature), 4).expect("compiles");
    assert_eq!(r.arg, (1u16 << type_bit(CardType::Creature), 4));
}

/// CR 205.3: a subtype is not a card-type mask: it is its own gate code, the
/// program's subtype id in the mask place, and a negation turns it round.
#[test]
fn a_subtype_is_its_own_gate() {
    let r = compile(Filter::Subtype("Lesson".to_owned()), 1).expect("compiles");
    assert_eq!(r.cond, cond::YARD_SUBTYPE_AT_LEAST);
    assert_eq!(r.arg, (1, 1), "the first subtype named is id 1");
    let other = compile(Filter::Subtype("Desert".to_owned()), 3).expect("compiles");
    assert_eq!(other.arg.1, 3);
    assert!(cond::negatable(cond::YARD_SUBTYPE_AT_LEAST));
}

/// A filter that is neither a card type nor a subtype still refuses by name,
/// never counted as every card.
#[test]
fn a_filter_past_both_refuses() {
    assert_eq!(
        compile(Filter::Controller(gx_ir::filter::Relation::You), 1)
            .err()
            .as_deref(),
        Some("engine:static yard filter")
    );
}
