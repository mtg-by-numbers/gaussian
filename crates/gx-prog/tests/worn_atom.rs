//! The attachment-state atom (`atom::WORN`, CR 700.9, 301.5, 303.4): evaluates
//! `Candidate::worn` against its mask, shares `needs::COUNTERS` (keeping `Filter`
//! at 320 bytes), reports its read-sets, and round-trips through `encode`/`decode`.

gx_alloc::install!();

use gx_prog::filter::{self, Atom, Candidate, Filter, FilterCx, MAX_WORDS, atom, atom::worn, cmp, needs};
use gx_prog::op::spec::facet;

const _: () = assert!(core::mem::size_of::<Filter>() == 320);

fn worn_filter(op: u8, mask: u8) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom { kind: atom::WORN, cmp: op, value: i16::from(mask), clauses: 0xff };
    f.atoms_n = 1;
    f.with_reads()
}

fn with(worn: u8) -> Candidate {
    Candidate { worn, ..Candidate::default() }
}

#[test]
fn mask_matches_any_bit_and_ne_is_the_complement() {
    let cx = FilterCx::default();
    for mask in [worn::EQUIPPED, worn::ENCHANTED, worn::MODIFIED] {
        let eq = worn_filter(cmp::EQ, mask);
        let ne = worn_filter(cmp::NE, mask);
        for have in 0u8..8 {
            let want = have & mask != 0;
            assert_eq!(filter::test(&eq, &with(have), &cx), want, "mask {mask} have {have}");
            assert_eq!(filter::test(&ne, &with(have), &cx), !want, "mask {mask} have {have}");
        }
    }
}

#[test]
fn shares_the_counters_need_and_reports_reads() {
    let f = worn_filter(cmp::EQ, worn::MODIFIED);
    assert_eq!(f.needs, needs::COUNTERS);
    assert!(f.reads_worn() && f.reads_counters());
    for bit in [facet::ATTACH, facet::COUNTERS, facet::CHARS_BASE, facet::CONTROLLER] {
        assert_ne!(f.self_reads & bit, 0);
    }
    // A counters atom alone does not read the attachment state.
    let mut c = Filter::ANY;
    c.atoms[0] = Atom { kind: atom::COUNTERS, cmp: cmp::GE, value: 1 << 8 | 1, clauses: 0xff };
    c.atoms_n = 1;
    let c = c.with_reads();
    assert!(c.reads_counters() && !c.reads_worn());
    assert!(!Filter::ANY.reads_worn());
}

#[test]
fn codec_roundtrip() {
    let f = worn_filter(cmp::NE, worn::EQUIPPED | worn::ENCHANTED);
    let mut buf = [0u32; MAX_WORDS];
    let n = f.encode(&mut buf);
    let dec = Filter::decode(&buf[..n]).expect("decodes");
    assert!(dec.reads_worn());
    assert_eq!((dec.needs, dec.atoms[0]), (f.needs, f.atoms[0]));
}

/// CR 700.9: a counter makes an object modified, not equipped or enchanted.
#[test]
fn only_the_test_for_modified_reads_counters() {
    let reads = |mask| worn_filter(cmp::EQ, mask).self_reads & facet::COUNTERS != 0;
    assert!(reads(worn::MODIFIED) && reads(worn::MODIFIED | worn::EQUIPPED));
    assert!(!reads(worn::EQUIPPED) && !reads(worn::ENCHANTED));
}
