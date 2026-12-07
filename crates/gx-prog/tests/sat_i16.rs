//! CR 107.3a, 107.1b: an announced X or a routine register wider than `i16`
//! saturates at the `i16` bound; it never wraps to a negative value.

gx_alloc::install!();

use gx_prog::filter::{sat_i16, x_i16};

#[test]
fn x_past_the_i16_range_saturates() {
    assert_eq!(x_i16(0), 0);
    assert_eq!(x_i16(32767), i16::MAX);
    assert_eq!(x_i16(32768), i16::MAX);
    assert_eq!(x_i16(40000), i16::MAX);
    assert_eq!(x_i16(u32::MAX), i16::MAX);
}

#[test]
fn a_register_past_the_i16_range_saturates_both_ways() {
    assert_eq!(sat_i16(-5), -5);
    assert_eq!(sat_i16(40000), i16::MAX);
    assert_eq!(sat_i16(-40000), i16::MIN);
    assert_eq!(sat_i16(i32::MIN), i16::MIN);
}
