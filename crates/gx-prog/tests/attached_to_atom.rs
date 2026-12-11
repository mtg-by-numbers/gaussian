//! Inverse attachment filter atoms (`atom::ATTACHED_TO_SOURCE` and
//! `atom::ATTACHED_TO_TARGET`, CR 301.5, 303.4, 400.7, 608.2c): evaluate
//! `Candidate::attached_to`, share `needs::ATTACHED` (keeping `Filter` at 320
//! bytes), report `facet::ATTACH`, and round-trip through `encode`/`decode`.

gx_alloc::install!();

use gx_prog::filter::{
    self, Atom, Candidate, Filter, FilterCx, MAX_TARGET_REFS, MAX_WORDS, atom, cmp, needs,
};
use gx_prog::op::spec::facet;

const _: () = assert!(core::mem::size_of::<Filter>() == 320);

fn atom_filter(kind: u8, op: u8, value: i16) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom { kind, cmp: op, value, clauses: 0xff };
    f.atoms_n = 1;
    f.with_reads()
}

fn attached(attached_to: u32) -> Candidate {
    Candidate { attached_to, ..Candidate::default() }
}

#[test]
fn attached_to_source_matches_exact_host_and_complement() {
    let (host, stale, other) = (0x0001_0005, 0x0002_0005, 0x0001_0006);
    let eq = atom_filter(atom::ATTACHED_TO_SOURCE, cmp::EQ, 1);
    let ne = atom_filter(atom::ATTACHED_TO_SOURCE, cmp::NE, 1);
    let cx = FilterCx { source: host, ..FilterCx::default() };
    let no_src = FilterCx::default();

    for (cand, cx_ref, want) in [
        (host, &cx, true),
        (0, &cx, false),
        (other, &cx, false),
        (stale, &cx, false),
        (host, &no_src, false),
        (0, &no_src, false),
    ] {
        assert_eq!(filter::test(&eq, &attached(cand), cx_ref), want);
        assert_eq!(filter::test(&ne, &attached(cand), cx_ref), !want);
    }
}

#[test]
fn attached_to_target_matches_indexed_target_and_rejects_unchosen_zero() {
    let (t0, t2, stale_t0) = (0x0001_000a, 0x0003_000b, 0x0002_000a);
    let cx = FilterCx { targets: [t0, 0, t2, 0], ..FilterCx::default() };

    let eq0 = atom_filter(atom::ATTACHED_TO_TARGET, cmp::EQ, 0);
    let ne0 = atom_filter(atom::ATTACHED_TO_TARGET, cmp::NE, 0);
    let eq1 = atom_filter(atom::ATTACHED_TO_TARGET, cmp::EQ, 1);
    let eq2 = atom_filter(atom::ATTACHED_TO_TARGET, cmp::EQ, 2);
    let oob = atom_filter(atom::ATTACHED_TO_TARGET, cmp::EQ, MAX_TARGET_REFS as i16);

    for (cand, want) in [(t0, true), (t2, false), (stale_t0, false), (0, false)] {
        assert_eq!(filter::test(&eq0, &attached(cand), &cx), want);
        assert_eq!(filter::test(&ne0, &attached(cand), &cx), !want);
    }
    // Unchosen target slot (0) must never match an unattached candidate (0).
    assert!(!filter::test(&eq1, &attached(0), &cx));
    assert!(!filter::test(&eq1, &attached(t0), &cx));
    assert!(filter::test(&eq2, &attached(t2), &cx));
    assert!(!filter::test(&eq2, &attached(t0), &cx));
    assert!(!filter::test(&oob, &attached(t0), &cx));
}

#[test]
fn inverse_attachment_atoms_needs_reads_and_codec_roundtrip() {
    let src = atom_filter(atom::ATTACHED_TO_SOURCE, cmp::EQ, 1);
    assert_eq!((src.needs, src.self_reads, src.ctx_reads, src.chars_reads), (needs::ATTACHED, facet::ATTACH, facet::ZONE, 0));

    let tgt = atom_filter(atom::ATTACHED_TO_TARGET, cmp::EQ, 1);
    assert_eq!((tgt.needs, tgt.self_reads, tgt.ctx_reads, tgt.chars_reads), (needs::ATTACHED | needs::TARGETS, facet::ATTACH, 0, 0));

    for f in [src, tgt] {
        let mut buf = [0u32; MAX_WORDS];
        let n = f.encode(&mut buf);
        let dec = Filter::decode(&buf[..n]).expect("decodes");
        assert!(dec.reads_attached());
        assert_eq!((dec.needs, dec.atoms[0]), (f.needs, f.atoms[0]));
    }
}
