//! `gx-scenario::run::trials`: every list of a run made with real steps tried and taken back inside
//! it, and made again from warm, emptied and zeroed `derived` (docs/hld/05-cast-resolve.md,
//! "Real steps inside a listing"; [16-scenarios.md](../../../../docs/hld/16-scenarios.md)).
//!
//! While a thread runs inside [`checked`], each transition of a scenario on the real engine makes
//! its trials (`gx_core::control::real::probe`), and each decision it ends at is listed again
//! ([`super::engine`]'s `lists`). What differs is a finding; a run's verdict never changes.

use gx_state::mutant::trial as sw;
pub use gx_state::mutant::trial::{Wrong, go_wrong};
#[cfg(debug_assertions)]
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

#[cfg(debug_assertions)]
thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static FOUND: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static LISTS: Cell<u64> = const { Cell::new(0) };
    static COMPARED: RefCell<BTreeMap<String, u64>> = const { RefCell::new(BTreeMap::new()) };
}

/// What the checks of one [`checked`] call saw.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// What differed, in order.
    pub found: Vec<String>,
    /// Decisions listed again.
    pub lists: u64,
    /// Listed mana abilities made as a trial and by the player's answers (under ""), and those a
    /// trial does not make, by what became of it.
    pub compared: BTreeMap<String, u64>,
    /// The trials, by `gx_core::control::real::probe::place`.
    pub trials: [u64; sw::COUNTS],
}

/// Runs `f` with the checks on.
pub fn checked<R>(f: impl FnOnce() -> R) -> (R, Seen) {
    #[cfg(debug_assertions)]
    {
        // What a run that panicked left behind is not this one's.
        let _ = (sw::take(), FOUND.take(), LISTS.take(), COMPARED.take());
        ON.set(true);
        let r = f();
        ON.set(false);
        let seen = Seen {
            found: FOUND.take(),
            lists: LISTS.take(),
            compared: COMPARED.take(),
            trials: sw::take(),
        };
        (r, seen)
    }
    #[cfg(not(debug_assertions))]
    {
        (f(), Seen::default())
    }
}

/// Whether this thread checks.
#[cfg(debug_assertions)]
pub(super) fn on() -> bool {
    ON.get()
}

/// Notes one decision listed again and what differed.
#[cfg(debug_assertions)]
pub(super) fn note(r: Result<(), String>) {
    LISTS.set(LISTS.get() + 1);
    if let Err(what) = r {
        FOUND.with_borrow_mut(|v| v.push(what));
    }
}

/// Notes a listed mana ability that a trial made, or what became of it.
#[cfg(debug_assertions)]
pub(super) fn compared(why: Option<&String>) {
    let why = why.cloned().unwrap_or_default();
    COMPARED.with_borrow_mut(|m| *m.entry(why).or_default() += 1);
}
