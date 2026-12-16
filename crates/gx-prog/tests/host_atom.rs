//! The host-facts atom (`atom::HOST`, CR 301.5, 303.4, 613): evaluates
//! `Candidate::host` against its bitmask, shares `needs::COUNTERS` (keeping
//! `Filter` at 320 bytes and `Candidate` at 64 bytes), reports its read-sets,
//! and round-trips through `encode`/`decode`.

gx_alloc::install!();

use gx_prog::filter::{
    self, Atom, Candidate, Filter, FilterCx, MAX_WORDS, atom, atom::host, cmp, needs,
};
use gx_prog::op::spec::{chars_field as cf, facet};

const _: () = assert!(core::mem::size_of::<Filter>() == 320);
const _: () = assert!(core::mem::size_of::<Candidate>() == 64);

fn host_filter(op: u8, mask: u8) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::HOST,
        cmp: op,
        value: i16::from(mask),
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn with(bits: u8) -> Candidate {
    Candidate {
        host: bits,
        ..Candidate::default()
    }
}

#[test]
fn single_bit_eq_and_ne_match_host_facts() {
    let cx = FilterCx::default();
    let all = [
        host::CREATURE,
        host::LAND,
        host::ARTIFACT,
        host::ENCHANTMENT,
        host::PLANESWALKER,
        host::ATTACKING,
        host::YOU,
        host::OPPONENT,
    ];
    for mask in all {
        let eq = host_filter(cmp::EQ, mask);
        let ne = host_filter(cmp::NE, mask);
        assert!(!filter::test(&eq, &with(0), &cx), "unattached eq {mask}");
        assert!(filter::test(&ne, &with(0), &cx), "unattached ne {mask}");
        assert!(filter::test(&eq, &with(mask), &cx), "hit eq {mask}");
        assert!(!filter::test(&ne, &with(mask), &cx), "hit ne {mask}");
        assert!(!filter::test(&eq, &with(!mask), &cx), "miss eq {mask}");
        assert!(filter::test(&ne, &with(!mask), &cx), "miss ne {mask}");
    }
}

#[test]
fn multi_bit_mask_requires_every_bit_for_eq_and_complement_for_ne() {
    let cx = FilterCx::default();
    let mask = host::CREATURE | host::OPPONENT | host::ATTACKING;
    let eq = host_filter(cmp::EQ, mask);
    let ne = host_filter(cmp::NE, mask);
    for have in [
        0,
        host::CREATURE,
        host::CREATURE | host::OPPONENT,
        host::CREATURE | host::ATTACKING,
        host::OPPONENT | host::ATTACKING,
        host::CREATURE | host::YOU | host::ATTACKING,
    ] {
        assert!(!filter::test(&eq, &with(have), &cx), "have {have:#x}");
        assert!(filter::test(&ne, &with(have), &cx), "have {have:#x}");
    }
    let full = host::CREATURE | host::LAND | host::OPPONENT | host::ATTACKING;
    assert!(filter::test(&eq, &with(mask), &cx));
    assert!(!filter::test(&ne, &with(mask), &cx));
    assert!(filter::test(&eq, &with(full), &cx));
    assert!(!filter::test(&ne, &with(full), &cx));
}

#[test]
fn shares_counters_need_and_reports_reads() {
    let f = host_filter(cmp::EQ, host::CREATURE);
    assert_eq!(f.needs, needs::COUNTERS);
    assert!(f.reads_host() && f.reads_counters() && !f.reads_worn());
    assert_ne!(f.chars_reads & cf::CHARS_TYPES, 0);
    assert_ne!(f.chars_reads & cf::CHARS_CONTROLLER, 0);
    for bit in [
        facet::ATTACH,
        facet::CHARS_BASE,
        facet::CONTROLLER,
        facet::COMBAT,
        facet::PHASING,
        facet::ZONE,
    ] {
        assert_ne!(f.self_reads & bit, 0, "missing self_reads bit {bit:#x}");
    }
    assert_ne!(f.ctx_reads & facet::CONTROLLER, 0);

    let mut c = Filter::ANY;
    c.atoms[0] = Atom {
        kind: atom::COUNTERS,
        cmp: cmp::GE,
        value: 1 << 8 | 1,
        clauses: 0xff,
    };
    c.atoms_n = 1;
    let c = c.with_reads();
    assert!(c.reads_counters() && !c.reads_host());
    assert!(!Filter::ANY.reads_host());
}

#[test]
fn codec_roundtrip() {
    let f = host_filter(cmp::EQ, host::CREATURE | host::OPPONENT | host::ATTACKING);
    let mut buf = [0u32; MAX_WORDS];
    let n = f.encode(&mut buf);
    let dec = Filter::decode(&buf[..n]).expect("decodes");
    assert!(dec.reads_host());
    assert_eq!((dec.needs, dec.atoms[0]), (f.needs, f.atoms[0]));
}

/// Both control bits in a mask name any controller: "attached to a permanent"
/// holds for a host of either side, not for no host, and still tests the rest.
#[test]
fn both_control_bits_mean_any_controller() {
    let cx = FilterCx::default();
    let any = host_filter(cmp::EQ, host::CONTROL);
    assert!(filter::test(&any, &with(host::YOU), &cx));
    assert!(filter::test(&any, &with(host::OPPONENT), &cx));
    assert!(!filter::test(&any, &with(0), &cx));
    let not = host_filter(cmp::NE, host::CONTROL);
    assert!(filter::test(&not, &with(0), &cx));
    assert!(!filter::test(&not, &with(host::OPPONENT), &cx));
    let creature = host_filter(cmp::EQ, host::CONTROL | host::CREATURE);
    assert!(filter::test(&creature, &with(host::YOU | host::CREATURE), &cx));
    assert!(!filter::test(&creature, &with(host::YOU | host::LAND), &cx));
}

fn target_host(i: i16, op: u8) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::TARGET_HOST,
        cmp: op,
        value: i,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

/// `TARGET_HOST` (CR 301.5, 303.4, 608.2h): the candidate is the object an
/// earlier target is attached to; a target with no host names nothing, and the
/// atom shares `needs::TARGETS`.
#[test]
fn the_candidate_is_the_host_of_an_earlier_target() {
    let mut cx = FilterCx::default();
    cx.target_hosts[1] = 77;
    let at = |obj| Candidate {
        obj,
        ..Candidate::default()
    };
    let eq = target_host(1, cmp::EQ);
    let ne = target_host(1, cmp::NE);
    assert!(filter::test(&eq, &at(77), &cx));
    assert!(!filter::test(&ne, &at(77), &cx));
    assert!(!filter::test(&eq, &at(78), &cx));
    assert!(filter::test(&ne, &at(78), &cx));
    // Target 0 was attached to nothing: no object is its host.
    assert!(!filter::test(&target_host(0, cmp::EQ), &at(77), &cx));
    assert!(filter::test(&target_host(0, cmp::NE), &at(77), &cx));
    assert_ne!(eq.needs & needs::TARGETS, 0);
}
