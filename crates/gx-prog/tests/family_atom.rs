//! The keyword-family atom (`atom::FAMILY`, CR 702.51a): evaluates
//! `Candidate::family` against its mask, shares `needs::PRINTED` (keeping
//! `Filter` at 320 bytes), reads the copy value, and round-trips through
//! `encode`/`decode`.

gx_alloc::install!();

use gx_prog::filter::{self, Atom, Candidate, Filter, FilterCx, MAX_WORDS, atom, atom::family, cmp, needs};
use gx_prog::op::spec::chars_field as cf;

const _: () = assert!(core::mem::size_of::<Filter>() == 320);

fn family_filter(op: u8, mask: u8) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom { kind: atom::FAMILY, cmp: op, value: i16::from(mask), clauses: 0xff };
    f.atoms_n = 1;
    f.with_reads()
}

fn with(family: u8) -> Candidate {
    Candidate { family, ..Candidate::default() }
}

#[test]
fn mask_matches_any_bit_and_ne_is_the_complement() {
    let cx = FilterCx::default();
    let eq = family_filter(cmp::EQ, family::CONVOKE);
    let ne = family_filter(cmp::NE, family::CONVOKE);
    for have in 0u8..4 {
        let want = have & family::CONVOKE != 0;
        assert_eq!(filter::test(&eq, &with(have), &cx), want, "have {have}");
        assert_eq!(filter::test(&ne, &with(have), &cx), !want, "have {have}");
    }
}

/// The printed byte alone never answers a family question.
#[test]
fn the_printed_byte_is_not_the_family_byte() {
    let f = family_filter(cmp::EQ, family::CONVOKE);
    let printed = Candidate { printed: 0xff, ..Candidate::default() };
    assert!(!filter::test(&f, &printed, &FilterCx::default()));
}

#[test]
fn shares_the_printed_need_and_reports_reads() {
    let f = family_filter(cmp::EQ, family::CONVOKE);
    assert_eq!(f.needs, needs::PRINTED);
    assert!(f.reads_family() && f.reads_printed());
    assert_ne!(f.chars_reads & cf::CHARS_COPY, 0);
    // A printed-kinds atom alone does not read a family.
    let mut p = Filter::ANY;
    p.atoms[0] = Atom { kind: atom::PRINTED, cmp: cmp::EQ, value: 1, clauses: 0xff };
    p.atoms_n = 1;
    let p = p.with_reads();
    assert!(p.reads_printed() && !p.reads_family());
    assert!(!Filter::ANY.reads_family());
}

#[test]
fn codec_roundtrip() {
    let f = family_filter(cmp::NE, family::CONVOKE);
    let mut buf = [0u32; MAX_WORDS];
    let n = f.encode(&mut buf);
    let dec = Filter::decode(&buf[..n]).expect("decodes");
    assert!(dec.reads_family());
    assert_eq!((dec.needs, dec.atoms[0]), (f.needs, f.atoms[0]));
}
