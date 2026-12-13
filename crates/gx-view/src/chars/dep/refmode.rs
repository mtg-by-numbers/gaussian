//! A debug-only switch for the tests: with it on, every round fills every row
//! (the order as the rule is written) and gives each group only itself as its
//! twin, and the rounds are counted; with it off, the early pick and the twins
//! run. Release builds have neither.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Dependency order").

#[cfg(debug_assertions)]
mod imp {
    use core::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    pub static ON: AtomicBool = AtomicBool::new(false);
    pub static ROUNDS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
    pub fn on() -> bool {
        ON.load(Relaxed)
    }
    pub fn round(wide: bool, later: bool) {
        if let Some(c) = ROUNDS.get(usize::from(wide) * 2 + usize::from(later)) {
            c.fetch_add(1, Relaxed);
        }
    }
}
#[cfg(debug_assertions)]
pub use imp::{ON, ROUNDS};
#[cfg(debug_assertions)]
pub(super) use imp::{on, round};
#[cfg(not(debug_assertions))]
pub(super) const fn on() -> bool {
    false
}
#[cfg(not(debug_assertions))]
pub(super) const fn round(_wide: bool, _later: bool) {}
