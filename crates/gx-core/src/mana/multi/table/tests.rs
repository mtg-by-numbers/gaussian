use gx_state::event::mana;

use super::super::{ALTS, GEN_ONLY, MULTI, ONE_TYPE, every_choice, within_bounds};
use super::Table;
use crate::cost::WidePips;
use crate::mana::{Supply, pays};

/// A seeded draw (xorshift), so a failing case can be run again.
struct Draw(u64);

impl Draw {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) % n
    }

    fn types(&mut self) -> u8 {
        1 + self.below(63) as u8
    }

    /// A key of any restriction class, type and attributes in play.
    fn key(&mut self) -> u16 {
        let class = [0, 0, 0, 1, 2, 130][self.below(6) as usize];
        let (gen_, snow) = (mana::GENERIC, mana::SNOW);
        let attr = [gen_, gen_, gen_ | snow, snow, 0][self.below(5) as usize];
        mana::key(class, self.below(6) as u8, attr)
    }

    /// At most four cells, three flexible units and three buckets of two.
    fn supply(&mut self) -> Supply {
        let mut s = Supply::of([0; mana::CELLS]);
        for _ in 0..self.below(5) {
            let w = mana::word(self.key(), 1 + self.below(3) as u8);
            crate::mana::merge(&mut s.cells, w);
        }
        for _ in 0..self.below(4) {
            let (k, m) = (self.key(), self.types());
            assert!(s.flex.push_counted(k, m));
        }
        for _ in 0..1 + self.below(3) {
            let (mut k, mut a, mut m) = ([0; ALTS], [0; ALTS], [0; ALTS]);
            let n = 1 + self.below(ALTS as u64) as usize;
            for j in 0..n {
                (k[j], a[j]) = (self.key(), 1 + self.below(3) as u8);
                m[j] = match self.below(6) {
                    0 | 1 => 0,
                    2 => self.types(),
                    3 => GEN_ONLY,
                    _ => self.types() | ONE_TYPE,
                };
            }
            for _ in 0..1 + self.below(2) {
                assert!(s.multi.push_with(&k[..n], &a[..n], &m[..n]));
            }
        }
        s
    }

    fn cost(&mut self) -> WidePips {
        let mut typed = [0; 7];
        for t in &mut typed {
            *t = [0, 0, 1, 1, 2, 3][self.below(6) as usize];
        }
        if self.below(3) != 0 {
            typed[6] = 0;
        }
        WidePips {
            typed,
            generic: self.below(6) as u16,
        }
    }
}

/// CR 601.2g, 106.1, 106.6: the table answers as the search through every
/// choice does, on small random supplies and costs.
#[test]
fn the_table_answers_as_every_choice_does() {
    let mut d = Draw(0x4205);
    let (mut yes, mut no, mut found) = (0u32, 0u32, 0u32);
    while yes < 1000 || no < 1000 {
        let (s, p) = (d.supply(), d.cost());
        let admit = [0, 0, 0b10, 0b110][d.below(4) as usize];
        let want = every_choice(&s, &p, admit);
        if !within_bounds(&s, &p, admit) {
            assert!(!want, "the bound refuses {s:?} {p:?} {admit:b}");
            continue;
        }
        let mut t = Table::new(&p).expect("a small cost");
        let quick = t.greedy(&s, admit);
        assert!(
            want || !quick,
            "greedy pays what nothing does: {s:?} {p:?} {admit:b}"
        );
        found += u32::from(quick);
        assert_eq!(t.pays(&s, admit), want, "{s:?} {p:?} {admit:b}");
        *(if want { &mut yes } else { &mut no }) += 1;
    }
    assert!(found * 4 > yes * 3, "greedy found {found} of {yes}");
}

const fn pips(typed: [u8; 7], generic: u16) -> WidePips {
    WidePips { typed, generic }
}

/// #4205, the supply of a recorded decision: sixteen lands, each one unit of
/// its own types or two units of any one type under a class the cost does not
/// admit (CR 106.6). The old search tried the restricted half first and every
/// land multiplied its choices by up to six: over a million before it saw that
/// the recorded cost (seven generic) is paid, 1.4e10 to refuse one.
#[test]
fn a_recorded_board_is_decided_in_bounded_work() {
    let key = |class, ty| mana::key(class, ty, mana::GENERIC);
    let mut s = Supply::of([0; mana::CELLS]);
    s.cells[0] = mana::word(key(0, 5), 1);
    s.cells[1] = mana::word(key(0, 0), 1);
    for mask in [42, 11, 35, 31, 31] {
        assert!(s.flex.push_counted(key(0, 0), mask));
    }
    let lands = [
        (4, 1, 0),
        (3, 0, 9),
        (1, 0, 10),
        (1, 0, 0),
        (2, 5, 0),
        (2, 3, 0),
        (1, 0, 41),
        (2, 0, 3),
    ];
    for (n, ty, mask) in lands {
        for _ in 0..n {
            let keys = [key(0, ty), key(40, 0)];
            assert!(s.multi.push_with(&keys, &[1, 2], &[mask, 0x1f | ONE_TYPE]));
        }
    }
    // Twenty-three units in all: the recorded cost, one that takes every
    // unit, and one more than that.
    let admit = 0xffff00;
    for (generic, want) in [(7, true), (20, true), (21, false)] {
        let p = pips([1, 1, 0, 1, 0, 0, 0], generic);
        assert_eq!(pays(&s, &p, admit), want);
        let mut t = Table::new(&p).expect("8 states");
        assert_eq!(t.pays(&s, admit), want);
        assert!(t.reads <= 23 * 8 * 5, "{}", t.reads);
    }
}

/// Full buckets of `each` sources that make 3, 5, 7, ... units of one type
/// each picks.
fn one_type_board(each: u8) -> Supply {
    let mut s = Supply::of([0; mana::CELLS]);
    for b in 0..MULTI as u8 {
        for _ in 0..each {
            let key = mana::key(0, 0, mana::GENERIC);
            let units = 3 + 2 * b;
            assert!(s.multi.push_with(&[key], &[units], &[0x1f | ONE_TYPE]));
        }
    }
    s
}

/// #4205: the work grows with the sources, not with the product of their
/// choices. Five types of which the board's last cannot be paid, so nothing
/// stops early.
#[test]
fn the_work_is_linear_in_the_sources() {
    let reads = |each: u8| {
        let s = one_type_board(each);
        // `{C}` is in no source's mask: the dearest answer is the refusal.
        let p = pips([2, 2, 2, 2, 2, 1, 0], 9);
        let mut t = Table::new(&p).expect("486 states");
        assert!(!t.pays(&s, 0));
        t.reads
    };
    let (one, two, three) = (reads(1), reads(2), reads(3));
    assert_eq!((two, three), (2 * one, 3 * one));
    // 8 sources, 486 states, 5 types, at most 3 ways to split one's units.
    assert!(one <= 8 * 486 * 5 * 3, "{one}");
}

/// CR 601.2g, 605.3a: sources that pay no pip never stand in the way of one
/// that does, however many there are.
#[test]
fn idle_sources_do_not_hide_a_payment() {
    let mut s = Supply::of([0; mana::CELLS]);
    let key = mana::key(0, 0, mana::GENERIC);
    for (units, mask) in [(2, 0b1001), (2, 0b1001), (2, 0b0011)] {
        assert!(s.multi.push_with(&[key], &[units], &[mask | ONE_TYPE]));
    }
    // `{U}{U}`: the first two sources make white or red only.
    assert!(pays(&s, &pips([0, 2, 0, 0, 0, 0, 0], 0), 0));
}

/// CR 601.2g: two pips of each of five types (243 states) and wide sources
/// are paid by the first look; the table is never read.
#[test]
fn five_colours_twice_are_found_without_the_table() {
    let mut s = Supply::of([0; mana::CELLS]);
    let key = mana::key(0, 0, mana::GENERIC);
    for _ in 0..5 {
        assert!(s.multi.push_with(&[key], &[2], &[0x1f | ONE_TYPE]));
    }
    let p = pips([2, 2, 2, 2, 2, 0, 0], 0);
    let t = Table::new(&p).expect("243 states");
    assert!(t.wide() && t.greedy(&s, 0));
    assert_eq!(t.reads, 0);
    assert!(pays(&s, &p, 0));
}

/// CR 106.6: a unit the cost does not admit pays nothing, so the first look
/// does not take it.
#[test]
fn a_unit_the_cost_does_not_admit_is_not_taken() {
    let mut s = Supply::of([0; mana::CELLS]);
    let restricted = mana::key(40, 0, mana::GENERIC);
    assert!(s.multi.push_with(&[restricted], &[2], &[0x1f | ONE_TYPE]));
    let p = pips([1, 1, 0, 0, 0, 0, 0], 0);
    let t = Table::new(&p).expect("small");
    assert!(!t.greedy(&s, 0));
    assert!(!every_choice(&s, &p, 0));
}

/// A source with several ways to pay is taken once: one source of two units
/// cannot pay four pips whichever way the first look turns.
#[test]
fn a_source_is_taken_once() {
    let mut s = Supply::of([0; mana::CELLS]);
    let (a, b) = (
        mana::key(0, 0, mana::GENERIC),
        mana::key(0, 1, mana::GENERIC),
    );
    assert!(s.multi.push_with(&[a, b], &[2, 2], &[0, 0]));
    let p = pips([1, 1, 0, 0, 0, 0, 0], 2);
    let t = Table::new(&p).expect("small");
    assert!(!t.greedy(&s, 0));
    assert!(!every_choice(&s, &p, 0));
}

/// `ONE_TYPE`: all of a source's units are one type, so two units of one
/// type cannot pay one pip each of two types.
#[test]
fn one_type_for_all_units() {
    let mut s = Supply::of([0; mana::CELLS]);
    let key = mana::key(0, 0, mana::GENERIC);
    assert!(s.multi.push_with(&[key], &[2], &[0b11 | ONE_TYPE]));
    let p = pips([1, 1, 0, 0, 0, 0, 0], 0);
    let t = Table::new(&p).expect("small");
    assert!(!t.greedy(&s, 0));
    assert!(!pays(&s, &p, 0));
    let p = pips([2, 0, 0, 0, 0, 0, 0], 0);
    assert!(Table::new(&p).expect("small").greedy(&s, 0));
}
