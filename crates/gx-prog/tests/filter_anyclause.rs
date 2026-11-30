//! A union of filter clauses passes a candidate that fits any one clause
//! (02 "filter test"): a clause counts only when its signature matches and
//! every atom tagged for it holds. Nothing allocates.

gx_alloc::install!();

use gx_prog::filter::{
    Atom, Candidate, Clause, Filter, FilterCx, SUBTYPE_CELLS, atom, cmp, patch, sig,
};

const LAND: u128 = 1 << 8;
const ARTIFACT: u128 = 1 << 0;
const PLAINS: i16 = 1;
const ISLAND: i16 = 2;
const SWAMP: u16 = 3;

fn clause(types: u128) -> Clause {
    Clause {
        mask: 0xffff,
        want: types,
        patch: patch::CTRL_EQ,
    }
}

fn is(id: i16, clauses: u8) -> Atom {
    Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: id,
        clauses,
    }
}

/// "A Plains or an Island you control": two clauses, one signature.
fn union() -> Filter {
    let mut f = Filter::ANY;
    f.clauses[0] = clause(LAND);
    f.clauses[1] = clause(LAND);
    f.n = 2;
    f.atoms[0] = is(PLAINS, 0b01);
    f.atoms[1] = is(ISLAND, 0b10);
    f.atoms_n = 2;
    f.with_reads()
}

fn cand(types: u128, seat: u8, sub: u16) -> Candidate {
    let mut subtypes = [0; SUBTYPE_CELLS];
    subtypes[0] = sub;
    Candidate {
        sig: types | 1u128 << (sig::CTL + u32::from(seat)),
        subtypes,
        ..Candidate::default()
    }
}

const CX: FilterCx = FilterCx {
    controller: 0,
    source: 0,
};

#[test]
fn a_later_clause_passes_what_only_it_matches() {
    let armed = gx_alloc::check::arm();
    let f = union();
    assert!(gx_prog::filter::test(
        &f,
        &cand(LAND, 0, PLAINS as u16),
        &CX
    ));
    assert!(gx_prog::filter::test(
        &f,
        &cand(LAND, 0, ISLAND as u16),
        &CX
    ));
    assert!(!gx_prog::filter::test(&f, &cand(LAND, 0, SWAMP), &CX));
    assert!(!gx_prog::filter::test(&f, &cand(LAND, 0, 0), &CX));
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_missed_signature_never_lets_its_atoms_pass() {
    let armed = gx_alloc::check::arm();
    // Clause 0: a land you control that is a Plains; clause 1: an artifact
    // you control that is an Island.
    let mut f = union();
    f.clauses[1] = clause(ARTIFACT);
    // An Island land: clause 1's atom holds but its signature misses.
    assert!(!gx_prog::filter::test(
        &f,
        &cand(LAND, 0, ISLAND as u16),
        &CX
    ));
    // An Island artifact passes through clause 1.
    assert!(gx_prog::filter::test(
        &f,
        &cand(ARTIFACT, 0, ISLAND as u16),
        &CX
    ));
    // The patch still binds: an opponent's Plains fails.
    assert!(!gx_prog::filter::test(
        &f,
        &cand(LAND, 1, PLAINS as u16),
        &CX
    ));
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_single_clause_and_a_clauseless_filter_are_unchanged() {
    let armed = gx_alloc::check::arm();
    let mut one = Filter::ANY;
    one.clauses[0] = clause(LAND);
    one.n = 1;
    one.atoms[0] = is(PLAINS, 0b01);
    one.atoms_n = 1;
    assert!(gx_prog::filter::test(
        &one,
        &cand(LAND, 0, PLAINS as u16),
        &CX
    ));
    assert!(!gx_prog::filter::test(
        &one,
        &cand(LAND, 0, ISLAND as u16),
        &CX
    ));
    let mut none = Filter::ANY;
    none.atoms[0] = is(ISLAND, 0);
    none.atoms_n = 1;
    assert!(gx_prog::filter::test(
        &none,
        &cand(LAND, 3, ISLAND as u16),
        &CX
    ));
    assert!(!gx_prog::filter::test(
        &none,
        &cand(LAND, 3, PLAINS as u16),
        &CX
    ));
    assert_eq!(armed.disarm(), 0);
}
