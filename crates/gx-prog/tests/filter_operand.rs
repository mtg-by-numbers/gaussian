//! Filter operands and the earlier-target atom: which operand an atom reads
//! (CR 107.3a, 601.2b), "another target" (CR 115.3), the needs bits, and the
//! encoded form that carries them.

gx_alloc::install!();

use gx_prog::filter::operand::{Operand, kind};
use gx_prog::filter::{
    Atom, Candidate, Filter, FilterCx, MAX_WORDS, X_UNANNOUNCED, atom, cmp, needs, test,
};

fn power_atom(code: u8, value: i16) -> Atom {
    Atom {
        kind: atom::POWER,
        cmp: code,
        value,
        clauses: 0xff,
    }
}

fn filter(atoms: &[Atom], ops: &[Operand]) -> Filter {
    let mut f = Filter::ANY;
    for (slot, a) in f.atoms.iter_mut().zip(atoms) {
        *slot = *a;
    }
    f.atoms_n = atoms.len() as u8;
    for (slot, o) in f.ops.iter_mut().zip(ops) {
        *slot = *o;
    }
    f.ops_n = ops.len() as u8;
    f.with_reads()
}

fn power(p: i16) -> Candidate {
    Candidate {
        power: p,
        ..Candidate::default()
    }
}

fn reg(r: u8) -> Operand {
    Operand {
        kind: kind::REG,
        reg: r,
        ..Operand::NONE
    }
}

#[test]
fn operand_zero_reads_x_and_one_reads_x1() {
    let f0 = filter(&[power_atom(cmp::LE | cmp::OPND0, 1)], &[]);
    let f1 = filter(&[power_atom(cmp::LE | cmp::OPND1, 1)], &[reg(3), reg(4)]);
    let cx = FilterCx {
        x: 2,
        x1: 7,
        ..FilterCx::default()
    };
    // Operand 0: power <= x + 1 = 3; operand 1: power <= x1 + 1 = 8.
    assert!(test(&f0, &power(3), &cx) && !test(&f0, &power(4), &cx));
    assert!(test(&f1, &power(8), &cx) && !test(&f1, &power(9), &cx));
    // `cmp::X` is operand 0 under its first name.
    assert_eq!(cmp::X, cmp::OPND0);
}

#[test]
fn an_unprepared_operand_holds() {
    let f0 = filter(&[power_atom(cmp::EQ | cmp::OPND0, 0)], &[]);
    let f1 = filter(&[power_atom(cmp::EQ | cmp::OPND1, 0)], &[reg(0), reg(1)]);
    let cx = FilterCx {
        x: X_UNANNOUNCED,
        x1: X_UNANNOUNCED,
        ..FilterCx::default()
    };
    assert!(test(&f0, &power(99), &cx) && test(&f1, &power(99), &cx));
}

#[test]
fn needs_name_the_operand_inputs() {
    let x = filter(&[power_atom(cmp::LE | cmp::OPND0, 0)], &[]);
    assert!(x.reads_x() && x.needs & needs::OPERANDS == 0);
    let x_stored = filter(
        &[power_atom(cmp::LE | cmp::OPND0, 0)],
        &[Operand {
            kind: kind::X,
            ..Operand::NONE
        }],
    );
    assert!(x_stored.reads_x() && x_stored.needs & needs::OPERANDS == 0);
    let r = filter(&[power_atom(cmp::LE | cmp::OPND0, 0)], &[reg(2)]);
    assert!(r.needs & needs::OPERANDS != 0 && !r.reads_x());
    let plain = filter(&[power_atom(cmp::LE, 3)], &[]);
    assert_eq!(
        plain.needs & (needs::OPERANDS | needs::X | needs::TARGETS),
        0
    );
}

/// A property of an earlier target (CR 115.3, 601.2c): register `1 + place` names the target, 0 the
/// source. The filter needs the targets then, and says which place it reads.
#[test]
fn an_operand_can_name_an_earlier_target() {
    let of = |reg| Operand {
        kind: kind::PROP_OF,
        prop: atom::POWER,
        reg,
        ..Operand::NONE
    };
    let read = |reg| filter(&[power_atom(cmp::LE | cmp::OPND0, 0)], &[of(reg)]);
    assert_eq!((of(0).of_target(), of(3).of_target()), (None, Some(2)));
    assert_eq!(read(0).needs & needs::TARGETS, 0);
    assert_eq!(read(3).needs & needs::TARGETS, needs::TARGETS);
    assert_eq!((read(0).target_places(), read(3).target_places()), (0, 0b100));
    let both = filter(&[power_atom(cmp::LE | cmp::OPND0, 0), target_ref(cmp::NE, 0)], &[of(2)]);
    assert_eq!(both.target_places(), 0b11);
}

fn target_ref(code: u8, i: i16) -> Atom {
    Atom {
        kind: atom::TARGET_REF,
        cmp: code,
        value: i,
        clauses: 0xff,
    }
}

fn obj(o: u32) -> Candidate {
    Candidate {
        obj: o,
        ..Candidate::default()
    }
}

#[test]
fn target_ref_is_the_earlier_target() {
    let eq = filter(&[target_ref(cmp::EQ, 1)], &[]);
    let ne = filter(&[target_ref(cmp::NE, 1)], &[]);
    let cx = FilterCx {
        targets: [10, 20, 0, 0],
        ..FilterCx::default()
    };
    assert!(test(&eq, &obj(20), &cx) && !test(&eq, &obj(10), &cx));
    assert!(!test(&ne, &obj(20), &cx) && test(&ne, &obj(10), &cx));
    // A target not chosen yet (0) is no object: "another" holds for any candidate.
    let eq2 = filter(&[target_ref(cmp::EQ, 2)], &[]);
    let ne2 = filter(&[target_ref(cmp::NE, 2)], &[]);
    assert!(!test(&eq2, &obj(5), &cx) && test(&ne2, &obj(5), &cx));
    assert_eq!(eq.needs & needs::TARGETS, needs::TARGETS);
    // It reads no characteristic of the candidate.
    assert_eq!(eq.chars_reads, 0);
}

#[test]
fn encode_round_trips_two_operands_and_a_target_atom() {
    let ops = [
        Operand {
            ext: 0,
            kind: kind::PROP_OF,
            prop: atom::MANA_VALUE,
            reg: 9,
            arg: 0,
        },
        Operand {
            ext: 0xA5C3,
            kind: kind::COUNT,
            prop: 0,
            reg: 0,
            arg: 0xdead_beef_0123_4567,
        },
    ];
    let f = filter(
        &[
            power_atom(cmp::GE | cmp::OPND0, 2),
            target_ref(cmp::NE, 3),
            power_atom(cmp::LT | cmp::OPND1, -1),
        ],
        &ops,
    );
    assert_eq!(
        f.needs & (needs::OPERANDS | needs::TARGETS),
        needs::OPERANDS | needs::TARGETS
    );
    let mut buf = [0u32; MAX_WORDS];
    let n = f.encode(&mut buf);
    assert_eq!(n, f.words());
    let g = Filter::decode(&buf[..n]).expect("decodes");
    assert_eq!((g.ops, g.ops_n), (ops, 2));
    assert_eq!(g.atoms, f.atoms);
    assert_eq!(g.needs, f.needs);
    assert!(Filter::decode(&buf[..n - 1]).is_none());
    // A filter with no operand is the words it had before.
    let plain = filter(&[power_atom(cmp::EQ, 1)], &[]);
    assert_eq!(plain.words(), 1 + 2);
    assert!(f.encode(&mut buf[..n - 1]) == 0);
}
