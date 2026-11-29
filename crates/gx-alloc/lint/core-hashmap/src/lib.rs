//! A core-crate stand-in (`#![no_std]`, like gx-core) that reaches for a
//! HashMap. `crates/gx-alloc/lint/check.sh` expects clippy to reject it.

#![no_std]

extern crate std;

use std::collections::HashMap;

/// Counts by key: iteration order of this map could reach an event.
pub fn counts(keys: &[u32]) -> usize {
    let mut m: HashMap<u32, u32> = HashMap::new();
    for &k in keys {
        *m.entry(k).or_default() += 1;
    }
    m.len()
}
