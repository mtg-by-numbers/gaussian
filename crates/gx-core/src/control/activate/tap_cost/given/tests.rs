//! Tests of which questions one listing of the window asks (CR 601.2g).

use super::*;

/// Objects 0, 2 and 3 are equal, and so are 1 and 4.
fn like() -> [u32; OBJS] {
    let mut like = [0; OBJS];
    for (x, l) in like.iter_mut().enumerate().take(5) {
        *l = if matches!(x, 1 | 4) { 0b10010 } else { 0b01101 };
    }
    like
}

#[test]
fn sets_that_differ_in_equal_objects_are_one() {
    let low = |of| lowest(&like(), of);
    assert_eq!([0, 0b00001, 0b00100, 0b01000].map(low), [0, 1, 1, 1]);
    assert_eq!([0b01100, 0b01001, 0b01101].map(low), [0b101, 0b101, 0b1101]);
    // One of each group is not two of one; an object like no other stays.
    assert_eq!([0b11000, 0b00011, 0b10010].map(low), [0b11, 0b11, 0b10010]);
    assert_eq!(low(1 << 31 | 1 << 4), 1 << 31 | 0b10);
}

#[test]
fn an_equal_source_answers_for_the_same_rows_only() {
    let mut s = Seen {
        now: Said::Pays,
        slots: [u16::MAX; OBJS],
        like: like(),
        rows: [0b11; OBJS],
        got: [None; OBJS],
    };
    for (x, slot) in s.slots.iter_mut().enumerate().take(5) {
        *slot = 40 + x as u16;
    }
    s.got[0] = Some((1, 2, 3));
    assert_eq!((s.object(42, 0b11), s.object(42, 0b101)), (Some(2), None));
    assert_eq!(s.object(50, 1), None);
    assert_eq!(s.equal(2, (1, 2), |slot| slot == 40), Some(3));
    // Other rows, another card, an object that is not equal, one with other abilities.
    assert_eq!(s.equal(2, (3, 0), |_| true), None);
    assert_eq!(s.equal(2, (1, 2), |_| false), None);
    assert_eq!(s.equal(1, (1, 2), |_| true), None);
    s.rows[2] = 0b1;
    assert_eq!(s.equal(2, (1, 2), |_| true), None);
}
