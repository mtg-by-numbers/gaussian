//! A "worthy" creature (CR 700.16) as the grammar writes it: a legendary
//! creature that is not a Villain and is red, white or both. The compile
//! turns the colour choice into two clauses that share the rest, so every
//! combination of the four tests answers as the rule says.

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes};
use gx_ir::filter::{CardType, Colour, Filter, Supertype};
use gx_prog::filter::{self as pf, Candidate, FilterCx, sig};

fn worthy() -> Filter {
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Supertype(Supertype::Legendary),
        Filter::AnyOf(vec![Filter::Colour(Colour::R), Filter::Colour(Colour::W)]),
        Filter::Not(Box::new(Filter::Subtype("Villain".into()))),
    ])
}

/// A battlefield permanent: its card types, whether it is legendary, its colours and subtype.
fn cand(st: &Subtypes, types: &[CardType], legend: bool, colours: &[Colour], sub: &str) -> Candidate {
    let mut sig_bits = 0u128;
    for t in types {
        sig_bits |= 1u128 << (sig::TYPES + filter::type_bit(*t));
    }
    if legend {
        sig_bits |= 1u128 << (sig::SUPER + Supertype::Legendary as u32);
    }
    for c in colours {
        sig_bits |= 1u128 << (sig::COLOURS + *c as u32);
    }
    let mut c = Candidate { sig: sig_bits, ..Candidate::default() };
    c.subtypes[0] = st.lookup(sub);
    c
}

#[test]
fn worthy_is_legendary_non_villain_creature_in_red_white_or_both() {
    let st = Subtypes::default();
    let c = filter::compile(&worthy(), Site::Other, &st).expect("compiles");
    let cx = FilterCx::EMPTY;
    let cr = [CardType::Creature];
    let ok = |t: &[CardType], l: bool, k: &[Colour], s: &str| pf::test(&c, &cand(&st, t, l, k, s), &cx);
    assert!(ok(&cr, true, &[Colour::R], "Human"));
    assert!(ok(&cr, true, &[Colour::W], "Human"));
    assert!(ok(&cr, true, &[Colour::R, Colour::W], "Human"));
    assert!(ok(&cr, true, &[Colour::R, Colour::U], "Human"));
    assert!(!ok(&cr, true, &[Colour::R], "Villain"));
    assert!(!ok(&cr, false, &[Colour::R], "Human"));
    assert!(!ok(&cr, true, &[Colour::U, Colour::G], "Human"));
    assert!(!ok(&cr, true, &[], "Human"));
    assert!(!ok(&[CardType::Artifact], true, &[Colour::W], "Human"));
}
