//! A core-crate stand-in that can panic and has a fn with too many arguments.
#![no_std]

mod generated;
mod literal;

/// Indexes without a check.
pub fn first(v: &[u8]) -> u8 {
    v[0]
}

/// Unwraps.
pub fn parse(v: Option<u8>) -> u8 {
    v.unwrap()
}

/// Eight arguments.
#[allow(clippy::too_many_arguments)]
pub fn sum(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) -> u8 {
    a ^ b ^ c ^ d ^ e ^ f ^ g ^ h
}

/// Eight arguments, unhidden.
pub fn mix(a: u8, b: u8, c: u8, d: u8, e: u8, f: u8, g: u8, h: u8) -> u8 {
    a | b | c | d | e | f | g | h
}
