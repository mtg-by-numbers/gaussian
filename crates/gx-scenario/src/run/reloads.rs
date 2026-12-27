//! `gx-scenario::run::reloads`: a run whose game is saved and loaded after its setup and after every
//! action, and goes on as the loaded one ([16-scenarios.md](../../../../docs/hld/16-scenarios.md)).
//!
//! While a thread runs inside [`checked`], the played and the loaded game are held against each other
//! at every load ([`super::engine`]'s `reload`). A debug build only.

#[cfg(debug_assertions)]
use std::cell::{Cell, RefCell};

/// What a wrong load gets wrong, for the test that the check sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spoil {
    /// A seat's life total is another one.
    Store,
    /// The empty views count as made, as for a reader that does not ask for them.
    Views,
}

/// What the checks of one [`checked`] call saw.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    /// What differed, in order, with the number of the load.
    pub found: Vec<String>,
    /// How often the game was saved and loaded.
    pub loads: u64,
    /// Answers given in both games.
    pub answers: u64,
}

#[cfg(debug_assertions)]
thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    static SPOILS: Cell<Option<Spoil>> = const { Cell::new(None) };
    static SEEN: RefCell<Seen> = const { RefCell::new(Seen { found: Vec::new(), loads: 0, answers: 0 }) };
}

/// Runs `f` with a load after each action, each spoiled as `spoil` says.
pub fn checked<R>(spoil: Option<Spoil>, f: impl FnOnce() -> R) -> (R, Seen) {
    #[cfg(debug_assertions)]
    {
        SEEN.take();
        SPOILS.set(spoil);
        ON.set(true);
        let r = f();
        ON.set(false);
        (r, SEEN.take())
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = spoil;
        (f(), Seen::default())
    }
}

/// Whether this thread loads its games.
#[cfg(debug_assertions)]
pub(super) fn on() -> bool {
    ON.get()
}

/// How this thread's loads go wrong.
#[cfg(debug_assertions)]
pub(super) fn spoils() -> Option<Spoil> {
    SPOILS.get()
}

/// Notes one load: how many answers were compared and what differs.
#[cfg(debug_assertions)]
pub(super) fn note((answers, wrong): (u64, Vec<String>)) {
    SEEN.with_borrow_mut(|s| {
        let at = s.loads;
        s.loads += 1;
        s.answers += answers;
        s.found
            .extend(wrong.into_iter().map(|w| format!("load {at}: {w}")));
    });
}
