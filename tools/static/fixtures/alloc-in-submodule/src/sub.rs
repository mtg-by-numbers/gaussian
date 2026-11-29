//! The evasion the old lib.rs-only text search missed.
extern crate alloc;

pub fn boxed() -> alloc::boxed::Box<u8> {
    alloc::boxed::Box::new(0)
}
