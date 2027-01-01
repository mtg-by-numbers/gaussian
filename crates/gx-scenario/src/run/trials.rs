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
    static PACKED: Cell<bool> = const { Cell::new(false) };
    static ASKS: Cell<bool> = const { Cell::new(false) };
    static LEAVE: Cell<bool> = const { Cell::new(false) };
    static OF: Cell<Option<Play>> = const { Cell::new(None) };
    static SAID: RefCell<Vec<Question>> = const { RefCell::new(Vec::new()) };
    static APART: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static FOUND: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static LISTS: Cell<u64> = const { Cell::new(0) };
    static LAST: RefCell<Option<(u32, Vec<u8>)>> = const { RefCell::new(None) };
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
        LAST.set(None);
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

/// What [`packed`] saw.
#[derive(Clone, Debug, Default)]
pub struct Held {
    /// The packed steps that came apart from the rules code, in order.
    pub apart: Vec<String>,
    /// The counts of `gx_state::mutant::trial::held`.
    pub counts: [u64; sw::COUNTS],
}

/// Runs `f`, and at each decision holds the packed rows of the seat that decides against the rules
/// code (`gx_core::control::activate::rows::held`). `wrong` is what the builder of the rows forgets.
pub fn packed<R>(wrong: Option<sw::Forgets>, f: impl FnOnce() -> R) -> (R, Held) {
    #[cfg(debug_assertions)]
    {
        let _ = (sw::take_held(), sw::take_apart(), APART.take());
        sw::forget(wrong);
        PACKED.set(true);
        let r = f();
        PACKED.set(false);
        sw::forget(None);
        let held = Held {
            apart: APART.take(),
            counts: sw::take_held(),
        };
        (r, held)
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = wrong;
        (f(), Held::default())
    }
}

/// What the packed search said of one payment question, and what the game says.
#[derive(Clone, Debug)]
pub struct Question {
    /// The play, or `None` for a payment window.
    pub code: Option<u32>,
    /// The handle of what is played.
    pub name: String,
    /// Whether the game lists the play; for a window whether it is open.
    pub listed: bool,
    /// The answer: yes, no, or neither.
    pub answer: Option<bool>,
    /// Why there is no answer.
    pub why: String,
    /// What became of the plan of a yes, played to the end by the rules code; of a no, what trying every
    /// answer there says, where it was tried.
    pub ends: String,
    /// Whether the play was paid then.
    pub paid: Option<bool>,
    /// Real steps made for the answer.
    pub made: u32,
}

/// Runs `f`, and at each decision asks the packed search about every payment that the listing asks the
/// judge about or lists, and about the payment that is open. A debug build only.
pub fn asked<R>(f: impl FnOnce() -> R) -> (R, Vec<Question>) {
    #[cfg(debug_assertions)]
    {
        SAID.take();
        ASKS.set(true);
        let r = f();
        ASKS.set(false);
        (r, SAID.take())
    }
    #[cfg(not(debug_assertions))]
    {
        (f(), Vec::new())
    }
}

/// Runs `f`, and at each question lets each player leave, on copies of the game (CR 104.3a,
/// 800.4a); with priority, takes each special action offered, on copies too. How many times either was
/// done, and what was wrong: a question with no answer, an answer that the game lists and does not
/// take, or a special action that leaves the game as it was. A debug build only.
pub fn leaves<R>(f: impl FnOnce() -> R) -> (R, u64, Vec<String>) {
    #[cfg(debug_assertions)]
    {
        let _ = (FOUND.take(), LISTS.take());
        LAST.set(None);
        LEAVE.set(true);
        let r = f();
        LEAVE.set(false);
        (r, LISTS.take(), FOUND.take())
    }
    #[cfg(not(debug_assertions))]
    {
        (f(), 0, Vec::new())
    }
}

/// Whether players leave on this thread.
#[cfg(debug_assertions)]
pub(super) fn leave() -> bool {
    LEAVE.get()
}

/// Notes the `n` leavings at one question and what was wrong.
#[cfg(debug_assertions)]
pub(super) fn left(n: u64, wrong: Result<(), String>) {
    LISTS.set(LISTS.get() + n);
    if let Err(what) = wrong {
        FOUND.with_borrow_mut(|v| v.push(what));
    }
}

/// One play: the handle of the card or the permanent, and the ability that is activated, or `None` to
/// cast it.
pub type Play = (&'static str, Option<u8>);

/// [`asked`] about `play` alone, whether the game lists it or not.
pub fn asked_of<R>(play: Play, f: impl FnOnce() -> R) -> (R, Vec<Question>) {
    #[cfg(debug_assertions)]
    OF.set(Some(play));
    let r = asked(f);
    #[cfg(debug_assertions)]
    OF.set(None);
    #[cfg(not(debug_assertions))]
    let _ = play;
    r
}

/// The one play that this thread asks about.
#[cfg(debug_assertions)]
pub(super) fn of() -> Option<Play> {
    OF.get()
}

/// Whether this thread asks.
#[cfg(debug_assertions)]
pub(super) fn asks() -> bool {
    ASKS.get()
}

/// Notes one question.
#[cfg(debug_assertions)]
pub(super) fn said(q: Question) {
    SAID.with_borrow_mut(|v| v.push(q));
}

/// Whether this thread holds the packed rows.
#[cfg(debug_assertions)]
pub(super) fn holds() -> bool {
    PACKED.get()
}

/// Notes what [`sw::apart`] kept at the decision `at`.
#[cfg(debug_assertions)]
pub(super) fn came_apart(at: &str) {
    if let Some(x) = sw::take_apart() {
        APART.with_borrow_mut(|v| v.push(format!("{at}: {x:?}")));
    }
}

/// Whether this thread checks.
#[cfg(debug_assertions)]
pub(super) fn on() -> bool {
    ON.get()
}

/// Whether the decision with number `tag` of the game whose store is `store` is another one than the last.
#[cfg(debug_assertions)]
pub(super) fn first(tag: u32, store: &[u8]) -> bool {
    LAST.with_borrow_mut(|last| {
        let again = (last.as_ref()).is_some_and(|(t, s)| *t == tag && s.as_slice() == store);
        if !again {
            *last = Some((tag, store.to_vec()));
        }
        !again
    })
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
