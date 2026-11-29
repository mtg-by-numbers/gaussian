//! Claims to be a core crate but reaches for std: `#![no_std]` is missing.

/// A heap string: needs std, which `x86_64-unknown-none` does not have.
pub fn name() -> std::string::String {
    std::string::String::from("std")
}
