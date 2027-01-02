//! The host-reference atom (`atom::HOST_REF`, CR 301.5, 303.4, 608.2h, 205.3m):
//! the candidate is the source's host, or shares a creature type with it; a
//! changeling (every creature type, CR 702.73a) shares with any object that has
//! one, and with no host nothing holds.

gx_alloc::install!();

use gx_prog::filter::host_ref::{
    ATTACHED_TO_HOST, HostRef, IS_HOST, SHARES_CREATURE_TYPE, SHARES_EVENT_CREATURE_TYPE,
    SHARES_SOURCE_CREATURE_TYPE,
};
use gx_prog::filter::{self, ALL_CREATURE_SUBTYPE, Atom, Candidate, Filter, FilterCx, atom, cmp};

fn on(value: i16, op: u8) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom { kind: atom::HOST_REF, cmp: op, value, clauses: 0xff };
    f.atoms_n = 1;
    f.with_reads()
}

fn cx(obj: u32, types: [u16; 8]) -> FilterCx {
    FilterCx { host: HostRef { obj, creature_types: types, name: 0, sig: 0 }, ..FilterCx::default() }
}

fn cand(obj: u32, types: [u16; 8]) -> Candidate {
    Candidate { obj, subtypes: types, ..Candidate::default() }
}

const ELF: [u16; 8] = [7, 9, 0, 0, 0, 0, 0, 0];
const GOBLIN: [u16; 8] = [8, 0, 0, 0, 0, 0, 0, 0];
const ANY: [u16; 8] = [ALL_CREATURE_SUBTYPE, 0, 0, 0, 0, 0, 0, 0];
const NONE: [u16; 8] = [0; 8];

#[test]
fn the_host_is_itself_and_nothing_else() {
    let (f, g) = (on(IS_HOST, cmp::EQ), on(IS_HOST, cmp::NE));
    assert!(filter::test(&f, &cand(5, NONE), &cx(5, ELF)));
    assert!(!filter::test(&f, &cand(6, ELF), &cx(5, ELF)));
    assert!(!filter::test(&g, &cand(5, NONE), &cx(5, ELF)));
    // With no host, "is the host" fails.
    assert!(!filter::test(&f, &cand(5, NONE), &cx(0, NONE)));
}

#[test]
fn a_creature_type_in_common_with_the_host_is_shared() {
    let f = on(SHARES_CREATURE_TYPE, cmp::EQ);
    assert!(filter::test(&f, &cand(6, [9, 0, 0, 0, 0, 0, 0, 0]), &cx(5, ELF)));
    assert!(!filter::test(&f, &cand(6, GOBLIN), &cx(5, ELF)));
    // A host with no creature type shares none, not even with itself.
    assert!(!filter::test(&f, &cand(5, GOBLIN), &cx(5, NONE)));
    assert!(!filter::test(&f, &cand(6, GOBLIN), &cx(0, NONE)));
}

#[test]
fn a_changeling_shares_with_any_creature_type() {
    let f = on(SHARES_CREATURE_TYPE, cmp::EQ);
    assert!(filter::test(&f, &cand(6, ANY), &cx(5, GOBLIN)));
    assert!(filter::test(&f, &cand(6, GOBLIN), &cx(5, ANY)));
    assert!(filter::test(&f, &cand(6, ANY), &cx(5, ANY)));
    assert!(!filter::test(&f, &cand(6, ANY), &cx(5, NONE)));
    assert!(!filter::test(&f, &cand(6, NONE), &cx(5, ANY)));
}

#[test]
fn the_atom_reads_the_candidates_subtypes_and_the_host() {
    let f = on(SHARES_CREATURE_TYPE, cmp::EQ);
    assert!(f.reads_subtypes() && f.reads_host_ref());
    assert!(!Filter::ANY.reads_host_ref());
}

#[test]
fn the_event_object_is_read_apart_from_the_host() {
    let f = on(SHARES_EVENT_CREATURE_TYPE, cmp::EQ);
    let both = FilterCx {
        host: HostRef { obj: 5, creature_types: GOBLIN, name: 0, sig: 0 },
        event_ref: HostRef { obj: 7, creature_types: ELF, name: 0, sig: 0 },
        ..FilterCx::default()
    };
    assert!(filter::test(&f, &cand(6, ELF), &both));
    assert!(!filter::test(&f, &cand(6, GOBLIN), &both));
    // A changeling shares with an event object that has a type; none, nothing.
    assert!(filter::test(&f, &cand(6, ANY), &both));
    assert!(!filter::test(&f, &cand(6, ELF), &FilterCx::default()));
    assert!(f.reads_event_ref() && f.reads_event_object() && f.reads_subtypes());
    assert!(!on(SHARES_CREATURE_TYPE, cmp::EQ).reads_event_ref());
}

/// CR 303.4, 301.5: "attached to the source's host": the candidate's attachment is the host,
/// not a third object, and an unattached candidate or an absent host fails.
#[test]
fn attached_to_the_host_is_the_hosts_attachments_only() {
    let (f, g) = (on(ATTACHED_TO_HOST, cmp::EQ), on(ATTACHED_TO_HOST, cmp::NE));
    let worn = |obj, attached_to| Candidate { obj, attached_to, ..Candidate::default() };
    assert!(filter::test(&f, &worn(6, 5), &cx(5, NONE)));
    assert!(!filter::test(&f, &worn(6, 9), &cx(5, NONE)));
    assert!(!filter::test(&f, &worn(6, 0), &cx(5, NONE)));
    assert!(filter::test(&g, &worn(6, 9), &cx(5, NONE)));
    assert!(!filter::test(&f, &worn(6, 5), &cx(0, NONE)));
    assert!(f.needs & gx_prog::filter::needs::ATTACHED != 0);
}

/// CR 603.2, 509.3a: "attached to the object the event names" (`ATTACHED_TO_EVENT_OBJECT`).
#[test]
fn attached_to_the_event_object_reads_the_events_object() {
    let with = |op| {
        let mut f = Filter::ANY;
        f.atoms[0] = Atom { kind: atom::ATTACHED_TO_EVENT_OBJECT, cmp: op, value: 1, clauses: 0xff };
        f.atoms_n = 1;
        f.with_reads()
    };
    let (eq, ne) = (with(cmp::EQ), with(cmp::NE));
    assert!(eq.reads_event_player() && eq.reads_event_object() && eq.needs & gx_prog::filter::needs::ATTACHED != 0);
    let cx = FilterCx { event_object: 7, ..FilterCx::default() };
    let worn = |attached_to| Candidate { obj: 1, attached_to, ..Candidate::default() };
    assert!(filter::test(&eq, &worn(7), &cx));
    assert!(!filter::test(&eq, &worn(8), &cx));
    assert!(!filter::test(&eq, &worn(0), &cx));
    assert!(filter::test(&ne, &worn(8), &cx));
    // No event object: nothing is attached to it, even an unattached candidate.
    assert!(!filter::test(&eq, &worn(0), &FilterCx::default()));
    assert!(filter::test(&ne, &worn(0), &FilterCx::default()));
}

#[test]
fn the_source_is_read_apart_from_the_host_and_the_event_object() {
    let f = on(SHARES_SOURCE_CREATURE_TYPE, cmp::EQ);
    let all = FilterCx {
        host: HostRef { obj: 5, creature_types: GOBLIN, name: 0, sig: 0 },
        event_ref: HostRef { obj: 7, creature_types: GOBLIN, name: 0, sig: 0 },
        source_ref: HostRef { obj: 9, creature_types: ELF, name: 0, sig: 0 },
        ..FilterCx::default()
    };
    assert!(filter::test(&f, &cand(6, ELF), &all));
    assert!(!filter::test(&f, &cand(6, GOBLIN), &all));
    assert!(filter::test(&f, &cand(6, ANY), &all));
    assert!(!filter::test(&f, &cand(6, ELF), &FilterCx::default()));
    assert!(f.reads_source_ref() && f.reads_subtypes());
    assert!(!f.reads_event_ref() && !on(SHARES_EVENT_CREATURE_TYPE, cmp::EQ).reads_source_ref());
}

#[test]
fn a_colour_among_a_set_is_shared_by_a_candidate_with_one_of_them() {
    use gx_prog::filter::{atom::colour_among, sig};
    let on = |op| {
        let mut f = Filter::ANY;
        f.atoms[0] = Atom { kind: atom::COMMON_COLOUR, cmp: op, value: colour_among::MOST_COMMON, clauses: 0xff };
        f.atoms_n = 1;
        f.with_reads()
    };
    // Red and black (bits 3 and 2) tie; a red, a green and a colourless candidate.
    let held = FilterCx { common_colours: 0b01100, ..FilterCx::default() };
    let coloured = |bits: u128| Candidate { sig: bits << sig::COLOURS, ..Candidate::default() };
    assert!(filter::test(&on(cmp::EQ), &coloured(0b01000), &held));
    assert!(!filter::test(&on(cmp::EQ), &coloured(0b10000), &held));
    assert!(!filter::test(&on(cmp::EQ), &coloured(0), &held));
    assert!(filter::test(&on(cmp::NE), &coloured(0b10000), &held));
    // No colour among the set: nothing shares one.
    assert!(!filter::test(&on(cmp::EQ), &coloured(0b01000), &FilterCx::default()));
    assert!(on(cmp::EQ).common_colour_set() == Some(colour_among::MOST_COMMON));
    assert!(Filter::ANY.common_colour_set().is_none());
}
