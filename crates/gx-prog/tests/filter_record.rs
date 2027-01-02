//! The filter record: combined controller-and-owner patches (CR 108.3,
//! 109.4), subtype-run atoms (CR 205.3), the needs word, and the encoded
//! form that carries them.

gx_alloc::install!();

use gx_prog::filter::{
    Atom, Candidate, Clause, Filter, FilterCx, MAX_WORDS, atom, cmp, needs, patch, sig,
};

fn seat(ctl: u8, owner: u8) -> u128 {
    1u128 << (sig::CTL + u32::from(ctl)) | 1u128 << (sig::OWNER + u32::from(owner))
}

fn with_patch(p: u8) -> Filter {
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: 0,
        want: 0,
        patch: p,
    };
    f.n = 1;
    f.with_reads()
}

fn cand(ctl: u8, owner: u8) -> Candidate {
    Candidate {
        sig: seat(ctl, owner),
        ..Candidate::default()
    }
}

#[test]
fn combined_patches() {
    let cx = FilterCx {
        controller: 0,
        ..FilterCx::EMPTY
    };
    // (patch, controller is you, owner is you)
    for (p, c_you, o_you) in [
        (patch::CTRL_EQ_OWNER_EQ, true, true),
        (patch::CTRL_EQ_OWNER_NE, true, false),
        (patch::CTRL_NE_OWNER_EQ, false, true),
        (patch::CTRL_NE_OWNER_NE, false, false),
    ] {
        let f = with_patch(p);
        for (ctl, own) in [(0, 0), (0, 1), (1, 0), (1, 1), (1, 2)] {
            let want = (ctl == 0) == c_you && (own == 0) == o_you;
            assert_eq!(
                gx_prog::filter::test(&f, &cand(ctl, own), &cx),
                want,
                "patch {p} ctl {ctl} owner {own}"
            );
        }
        assert!(f.ctx_reads != 0 && f.chars_reads != 0 && f.self_reads != 0);
    }
}

fn subs_filter(ids: &[u16], c: u8) -> Filter {
    let mut f = Filter::ANY;
    let v = f.push_subs(ids).expect("fits");
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE_IN,
        cmp: c,
        value: v,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn has(ids: &[u16]) -> Candidate {
    let mut c = Candidate::default();
    for (cell, id) in c.subtypes.iter_mut().zip(ids) {
        *cell = *id;
    }
    c
}

#[test]
fn subtype_in_eq_and_ne() {
    let cx = FilterCx::EMPTY;
    let eq = subs_filter(&[9, 3, 5, 3], cmp::EQ);
    assert_eq!(eq.subs_n, 3);
    assert!(eq.reads_subtypes());
    assert!(gx_prog::filter::test(&eq, &has(&[1, 5]), &cx));
    assert!(!gx_prog::filter::test(&eq, &has(&[1, 2]), &cx));
    assert!(!gx_prog::filter::test(&eq, &has(&[]), &cx));
    let ne = subs_filter(&[9, 3, 5], cmp::NE);
    assert!(!gx_prog::filter::test(&ne, &has(&[3]), &cx));
    assert!(gx_prog::filter::test(&ne, &has(&[1, 2]), &cx));
}

/// Only an atom of every clause that asks for a subtype rules out an object by its subtypes alone (CR 205.3).
#[test]
fn a_subtype_that_every_clause_asks_for() {
    let mut f = subs_filter(&[9, 3], cmp::EQ);
    let a = *f.asks_subtype().expect("no clause: every atom applies");
    assert!(f.has_subtype(&a, &has(&[1, 9]).subtypes) && !f.has_subtype(&a, &has(&[1]).subtypes));
    f.n = 2;
    assert!(f.asks_subtype().is_some());
    f.atoms[0].clauses = 0b01;
    assert!(f.asks_subtype().is_none(), "the second clause asks for none");
    assert!(subs_filter(&[9], cmp::NE).asks_subtype().is_none());
}

#[test]
fn equal_runs_share_and_overflow_refuses() {
    let mut f = Filter::ANY;
    let a = f.push_subs(&[2, 4]);
    assert_eq!(f.push_subs(&[4, 2]), a);
    assert_eq!(f.subs_n, 2);
    let big: Vec<u16> = (1..=24).collect();
    assert_eq!(f.push_subs(&big), None);
    assert_eq!(f.subs_n, 2);
    assert_eq!(f.push_subs(&[0, 1]), None);
}

#[test]
fn needs_word_matches_the_reads() {
    let f = subs_filter(&[1, 2], cmp::EQ);
    assert_eq!(f.needs, needs::SUBTYPES);
    assert!(!f.reads_chosen() && !f.reads_x() && !f.reads_commander());
    assert_eq!(Filter::ANY.needs, 0);
    assert!(Filter::EVENT_GROUP.is_event_group());
}

#[test]
fn encode_decode_round_trip() {
    let mut f = Filter::ANY;
    let v = f.push_subs(&[7, 2, 11]).expect("fits");
    f.clauses[0] = Clause {
        mask: 3,
        want: 1,
        patch: patch::CTRL_NE_OWNER_EQ,
    };
    f.n = 1;
    let w = f.push_subs(&[5]).expect("fits");
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE_IN,
        cmp: cmp::NE,
        value: v,
        clauses: 1,
    };
    f.atoms[1] = Atom {
        kind: atom::SUBTYPE_IN,
        cmp: cmp::EQ,
        value: w,
        clauses: 1,
    };
    // Atoms 13 and 14 carry through unchanged.
    f.atoms[2] = Atom {
        kind: atom::COUNTERS,
        cmp: cmp::GE,
        value: 0x0301,
        clauses: 1,
    };
    f.atoms[3] = Atom {
        kind: atom::DEALT_TO_CONTROLLER,
        cmp: cmp::EQ,
        value: 1,
        clauses: 1,
    };
    f.atoms_n = 4;
    f = f.with_reads();
    let mut buf = [0u32; MAX_WORDS];
    let n = f.encode(&mut buf);
    assert_eq!(n, f.words());
    assert_eq!(Filter::decode(&buf[..n]), Some(f));
    assert_eq!(f.subs_n, 4);
    assert_eq!(Filter::decode(&buf[..n - 1]), None);
}

/// A decoded filter answers every read question as the encoded one did
/// (#4570): each clause bit and each atom kind alone, then all at once.
#[test]
fn decode_keeps_the_read_sets() {
    let one = |f: Filter| {
        let f = f.with_reads();
        let mut buf = [0u32; MAX_WORDS];
        let n = f.encode(&mut buf);
        let d = Filter::decode(&buf[..n]).expect("decodes");
        assert_eq!(d, f);
        assert_eq!(
            (d.chars_reads, d.self_reads, d.ctx_reads),
            (f.chars_reads, f.self_reads, f.ctx_reads)
        );
        assert_eq!(d.reads_counters(), f.reads_counters());
        assert_eq!(d.reads_attached(), f.reads_attached());
        f
    };
    for bit in 0..128 {
        let mut f = Filter::ANY;
        f.clauses[0].mask = 1u128 << bit;
        f.n = 1;
        one(f);
    }
    for kind in 0..=u8::MAX {
        let mut f = Filter::ANY;
        f.atoms[0] = Atom { kind, cmp: cmp::EQ, value: 1, clauses: 1 };
        f.atoms_n = 1;
        f.clauses[0].mask = 1;
        f.n = 1;
        one(f);
    }
    let mut all = Filter::ANY;
    all.clauses[0].mask = u128::MAX;
    all.n = 1;
    assert_ne!(one(all).self_reads, 0);
}
