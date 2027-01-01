//! The damage-history atom (M1S-7; CR 120.2a, 510.2): the candidate's
//! controller is a seat in the source's per-turn damage mask
//! (`FilterCx::mark`). One mask test per candidate; a filter without the atom
//! never asks for the mask and nothing allocates.

gx_alloc::install!();

use gx_prog::filter::{Atom, Candidate, Filter, FilterCx, atom, cmp, sig};

fn filter(c: u8) -> Filter {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::DEALT_TO_CONTROLLER,
        cmp: c,
        value: 1,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn controlled_by(seat: u8) -> Candidate {
    Candidate {
        sig: 1u128 << (sig::CTL + u32::from(seat)),
        ..Candidate::default()
    }
}

fn cx(mark: u16) -> FilterCx {
    FilterCx {
        mark,
        ..FilterCx::EMPTY
    }
}

/// A candidate whose controller seat is in the mask passes; one whose seat
/// is not, fails.
#[test]
fn the_controller_seat_in_the_mask_passes() {
    let armed = gx_alloc::check::arm();
    let f = filter(cmp::EQ);
    let m = cx(0b0101);
    assert!(gx_prog::filter::test(&f, &controlled_by(0), &m));
    assert!(gx_prog::filter::test(&f, &controlled_by(2), &m));
    assert!(!gx_prog::filter::test(&f, &controlled_by(1), &m));
    assert!(!gx_prog::filter::test(&f, &controlled_by(3), &m));
    assert_eq!(armed.disarm(), 0);
}

/// An empty mask passes nothing, and a candidate with no controller is in no
/// mask.
#[test]
fn an_empty_mask_passes_nothing() {
    let f = filter(cmp::EQ);
    for seat in 0..4 {
        assert!(!gx_prog::filter::test(&f, &controlled_by(seat), &cx(0)));
    }
    assert!(!gx_prog::filter::test(
        &f,
        &Candidate::default(),
        &cx(0xffff)
    ));
}

/// `NE` inverts the membership test.
#[test]
fn not_equal_inverts() {
    let f = filter(cmp::NE);
    let m = cx(0b0010);
    assert!(!gx_prog::filter::test(&f, &controlled_by(1), &m));
    assert!(gx_prog::filter::test(&f, &controlled_by(0), &m));
    assert!(gx_prog::filter::test(&f, &controlled_by(1), &cx(0)));
}

/// Only a filter with the atom reads the mask, and the atom reads the link
/// pool's facet and the candidate's controller.
#[test]
fn only_the_atom_reads_the_mask() {
    let f = filter(cmp::EQ);
    assert!(f.reads_mark());
    assert_ne!(f.ctx_reads, 0);
    assert_ne!(f.chars_reads, 0);
    assert!(!Filter::ANY.reads_mark());
    assert!(!Filter::EVENT_GROUP.reads_mark());
    let mut other = Filter::ANY;
    other.atoms[0].kind = atom::MANA_VALUE;
    other.atoms_n = 1;
    assert!(!other.with_reads().reads_mark());
}

/// CR 510.2, 120.3a: a filter whose answer depends on the record of combat damage to players says so
/// (`Filter::reads_combat_seats`), for every atom kind and every value, so that the engine writes the
/// record for the program that holds it. An atom that is added and reads the record fails here until
/// it is named there; the walk itself must meet the two that do.
#[test]
fn every_atom_that_reads_the_combat_record_says_so() {
    use atom::seat_history::{COMBAT_DAMAGED, bits};
    let mut readers = std::collections::BTreeSet::new();
    let candidate = |history: u8| Candidate {
        seat_history: history,
        ..controlled_by(1)
    };
    for kind in 0..=u8::MAX {
        for value in i16::from(i8::MIN)..=i16::from(i8::MAX) {
            let mut f = Filter::ANY;
            f.atoms[0] = Atom {
                kind,
                cmp: cmp::EQ,
                value,
                clauses: 0xff,
            };
            f.atoms_n = 1;
            let f = f.with_reads();
            let none = gx_prog::filter::test(&f, &candidate(0), &cx(0));
            let hit = [
                (0, 0b10),
                (bits(COMBAT_DAMAGED, 0b01, 0), 0),
                (bits(COMBAT_DAMAGED, 0b10, 0), 0),
            ];
            let reads = (hit.iter())
                .any(|&(h, mark)| gx_prog::filter::test(&f, &candidate(h), &cx(mark)) != none);
            if reads {
                assert!(f.reads_combat_seats(), "kind {kind} value {value}");
                readers.insert(kind);
            }
        }
    }
    let known = [atom::DEALT_TO_CONTROLLER, atom::DEALT_DAMAGE_TO_PLAYER];
    assert_eq!(readers.into_iter().collect::<Vec<_>>(), known);
}

/// CR 510.2: of the qualities of a player only "was dealt combat damage by the source" reads the
/// record; the kernel answers it (`gx_core::target::quality`), through the same flag.
#[test]
fn one_quality_of_a_player_reads_the_combat_record() {
    use atom::seat_quality as q;
    for what in 0..=q::WHAT {
        let mut f = Filter::ANY;
        f.atoms[0].kind = atom::SEAT_QUALITY;
        f.atoms[0].value = what | q::EVENT;
        f.atoms_n = 1;
        assert_eq!(f.reads_combat_seats(), what == q::COMBAT_DAMAGED, "{what}");
    }
}

/// A decoded filter (a routine's constant pool) answers the same.
#[test]
fn a_decoded_filter_still_reads_the_mask() {
    let f = filter(cmp::EQ);
    let mut words = [0u32; gx_prog::filter::MAX_WORDS];
    let n = f.encode(&mut words);
    let d = Filter::decode(&words[..n]).expect("decodes");
    assert!(d.reads_mark());
    assert!(gx_prog::filter::test(&d, &controlled_by(2), &cx(0b0100)));
}
