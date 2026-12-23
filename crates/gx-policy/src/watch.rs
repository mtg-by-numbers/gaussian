//! What a driver counts about a whole game beside its result: actions undone
//! after they began, one action repeated at one position, decisions with no
//! legal answer (CR 732.2a, 104.4b, 734.1; issues #6577, #6578, #6734).
//!
//! Design: `docs/hld/26-policies.md` ("Watched games"). A driver calls
//! [`Watch::choice`] once for each decision, with the [`key`] of the position
//! the answer was given at; the watch only reads. Fixed size, no allocation.
//!
//! - **Undone**: a seat takes an action at a priority decision, and the next
//!   priority decision of the game is that seat's again at the same position:
//!   the engine took the action back (CR 734.1). A payment window's abandon
//!   answer is no way out a player chose, since the window lists it only once
//!   nothing can pay (05), so it counts too.
//! - **Repeat**: how often one answer was given at one position in one turn,
//!   with a priority decision between two of them. Counted for actions at
//!   priority and for choices with two or more options; a pass and the combat
//!   declarations are not actions a loop is made of.
//!
//! A position is [`key`]: [`repeat::state_key`] and the step. It is what the
//! answering seat sees, so an action that changes only what no seat sees (the
//! order of a library, a shield, a "once each turn" mark) counts as no change.

use gx_core::control::{Decision, DecisionKind};
use gx_core::legal::{class, class_of};
use gx_encode::{Board, SeatView};
use gx_state::event::EmitStore;
use gx_view::derive::View;

use crate::repeat;

/// Answers remembered in a turn, a ring: a loop of more tracked answers than
/// this is not seen (its game still ends at the driver's cap).
const SEEN: usize = 64;

/// A repeat this long is a finding: the action was taken, taken again, and
/// nothing had come of it either time.
pub const REPEATS: u32 = 3;

/// The position `seat` answers from; `chars` as the driver pulled it.
pub fn key<S: EmitStore + ?Sized>(g: &S, chars: Option<View<'_>>, seat: u8) -> u64 {
    let v = SeatView::new(Board::from_ref(g, chars), seat);
    mix(repeat::state_key(&v), u64::from(v.step()))
}

const fn mix(a: u64, b: u64) -> u64 {
    let z = (a ^ b.wrapping_add(0x9E37_79B9_7F4A_7C15)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z ^ (z >> 31)
}

/// What one game, or a whole run, counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Actions taken at a priority decision (casts, activations, land plays).
    pub actions: u64,
    /// Those undone after they began.
    pub undone: u64,
    /// The most times one answer was given at one position in one turn.
    pub repeat: u32,
    /// Decisions posed with no legal answer.
    pub no_answer: u64,
}

/// One game's or one run's counts, as a runner's one-line summary prints them.
impl core::fmt::Display for Counts {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "{} of {} actions undone, longest repeat of one action {}, {} decisions with no answer",
            self.undone, self.actions, self.repeat, self.no_answer
        )
    }
}

impl Counts {
    /// Adds a game to a run's counts.
    pub fn add(&mut self, o: &Counts) {
        self.actions += o.actions;
        self.undone += o.undone;
        self.repeat = self.repeat.max(o.repeat);
        self.no_answer += o.no_answer;
    }
}

/// What a decision showed that a game should not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// The action taken at decision `at` with `code` was undone.
    Undone {
        /// The number of its priority decision.
        at: u64,
        /// The action.
        code: u32,
    },
    /// This answer has now been given [`REPEATS`] times at this position.
    /// Said once, when the count gets there.
    Repeat {
        /// The answer.
        code: u32,
    },
    /// The decision has no legal answer.
    NoAnswer,
}

/// An action that began and may still be undone.
#[derive(Clone, Copy, Debug)]
struct Open {
    at: u64,
    seat: u8,
    key: u64,
    code: u32,
}

/// One answer at one position: how often it was given, and after which
/// priority decision last.
#[derive(Clone, Copy, Debug)]
struct Given {
    what: u64,
    n: u32,
    after: u64,
}

/// The watch over one game.
#[derive(Clone, Debug)]
pub struct Watch {
    counts: Counts,
    /// Decisions seen.
    at: u64,
    /// Priority decisions seen.
    priorities: u64,
    turn: u32,
    open: Option<Open>,
    given: [Given; SEEN],
    next: usize,
}

impl Default for Watch {
    fn default() -> Self {
        Self::NEW
    }
}

impl Watch {
    /// A game not begun.
    pub const NEW: Self = Self {
        counts: Counts {
            actions: 0,
            undone: 0,
            repeat: 0,
            no_answer: 0,
        },
        at: 0,
        priorities: 0,
        turn: 0,
        open: None,
        given: [Given {
            what: 0,
            n: 0,
            after: 0,
        }; SEEN],
        next: 0,
    };

    /// The game's counts so far.
    pub const fn counts(&self) -> Counts {
        self.counts
    }

    /// Whether [`Self::choice`] may ask for the key at `d` with `n` options,
    /// whatever is answered: for a driver that learns the answer only once the
    /// position is gone.
    pub fn may_ask(&self, d: &Decision, n: usize) -> bool {
        match d.kind {
            DecisionKind::Priority => n > 1 || self.open.is_some_and(|o| o.seat == d.answerer),
            DecisionKind::Choose => n > 1,
            _ => false,
        }
    }

    /// Decision `d` of turn `turn`, with `n` options, is answered with action
    /// code `c` (`None`: it has no option). `key` is the position's [`key`] for
    /// `d.answerer`; it is asked for only where a count needs it. Both an
    /// undone action and a repeat can be seen at once.
    pub fn choice(
        &mut self,
        turn: u32,
        d: &Decision,
        n: usize,
        c: Option<u32>,
        key: impl FnOnce() -> u64,
    ) -> [Option<Seen>; 2] {
        let at = self.at;
        self.at += 1;
        if turn != self.turn {
            self.turn = turn;
            self.given.iter_mut().for_each(|g| g.n = 0);
        }
        let Some(c) = c else {
            self.counts.no_answer += 1;
            return [Some(Seen::NoAnswer), None];
        };
        let priority = d.kind == DecisionKind::Priority;
        let action = priority && class_of(c) != class::PASS;
        let began = if priority {
            self.priorities += 1;
            self.open.take().filter(|o| o.seat == d.answerer)
        } else {
            None
        };
        let choice = d.kind == DecisionKind::Choose && n > 1;
        if !(action || choice || began.is_some()) {
            return [None, None];
        }
        let key = key();
        let undone = began
            .filter(|o| o.key == key)
            .map(|Open { at, code, .. }| Seen::Undone { at, code });
        self.counts.undone += u64::from(undone.is_some());
        let mut repeat = None;
        if action || choice {
            let topic = u64::from(d.kind as u8) << 40 | u64::from(d.topic as u8) << 32;
            let what = mix(mix(key, u64::from(d.answerer)), topic | u64::from(c));
            let times = self.give(what);
            self.counts.repeat = self.counts.repeat.max(times);
            repeat = (times == REPEATS).then_some(Seen::Repeat { code: c });
        }
        if action {
            self.counts.actions += 1;
            self.open = Some(Open {
                at,
                seat: d.answerer,
                key,
                code: c,
            });
        }
        [undone, repeat]
    }

    /// Counts `what`, once between two priority decisions; how often this turn.
    fn give(&mut self, what: u64) -> u32 {
        let after = self.priorities;
        if let Some(g) = self.given.iter_mut().find(|g| g.n > 0 && g.what == what) {
            g.n += u32::from(g.after != after);
            g.after = after;
            return g.n;
        }
        if let Some(g) = self.given.get_mut(self.next) {
            *g = Given { what, n: 1, after };
        }
        self.next = (self.next + 1) % SEEN;
        1
    }
}

#[cfg(test)]
mod tests {
    use super::{Counts, REPEATS, Seen, Watch};
    use gx_core::control::{Decision, DecisionKind, Topic};
    use gx_core::legal::{class, code};

    const PASS: u32 = code(class::PASS, 0);
    const CAST: u32 = code(class::CAST, 7);

    fn dec(kind: DecisionKind, seat: u8) -> Decision {
        Decision {
            seat,
            answerer: seat,
            kind,
            topic: Topic::Plain,
            frame: 0,
            count: 2,
            tag: 0,
        }
    }

    fn priority(w: &mut Watch, seat: u8, c: u32, key: u64) -> [Option<Seen>; 2] {
        w.choice(1, &dec(DecisionKind::Priority, seat), 2, Some(c), || key)
    }

    fn choose(w: &mut Watch, c: u32, key: u64) -> [Option<Seen>; 2] {
        w.choice(1, &dec(DecisionKind::Choose, 0), 2, Some(c), || key)
    }

    #[test]
    fn an_action_back_at_its_own_position_is_undone() {
        let mut w = Watch::NEW;
        for n in 1..=5u64 {
            let [undone, repeat] = priority(&mut w, 0, CAST, 10);
            // Decision 0 is the first cast, 2 the second, and so on.
            let want = (n > 1).then(|| Seen::Undone {
                at: (n - 2) * 2,
                code: CAST,
            });
            assert_eq!(undone, want, "cast {n}");
            assert_eq!(repeat.is_some(), n == u64::from(REPEATS), "said once");
            choose(&mut w, code(class::CHOOSE, 3), 11);
        }
        let c = w.counts();
        assert_eq!((c.actions, c.undone, c.repeat), (5, 4, 5));
    }

    #[test]
    fn an_action_that_did_something_is_not() {
        let mut w = Watch::NEW;
        // It went on the stack (a new position); the next cast is another one.
        priority(&mut w, 0, CAST, 10);
        priority(&mut w, 0, CAST, 20);
        // Another seat had priority in between: it resolved without effect.
        priority(&mut w, 1, PASS, 21);
        priority(&mut w, 0, CAST, 20);
        let c = w.counts();
        assert_eq!((c.actions, c.undone, c.repeat), (3, 0, 2));
    }

    #[test]
    fn a_choice_repeats_only_across_priority_and_within_a_turn() {
        let mut w = Watch::NEW;
        // The same answer for each of three objects of one effect: one event.
        for _ in 0..3 {
            choose(&mut w, CAST, 5);
        }
        assert_eq!(w.counts().repeat, 1);
        for _ in 0..3 {
            priority(&mut w, 1, PASS, 6);
            choose(&mut w, CAST, 5);
        }
        assert_eq!(w.counts().repeat, 4);
        let mut w = Watch::NEW;
        for turn in 1..9 {
            w.choice(turn, &dec(DecisionKind::Priority, 0), 1, Some(CAST), || 5);
            w.choice(turn, &dec(DecisionKind::Priority, 1), 1, Some(PASS), || 5);
        }
        assert_eq!(w.counts().repeat, 1);
    }

    #[test]
    fn an_empty_list_is_counted_and_runs_add_up() {
        let mut w = Watch::NEW;
        let d = dec(DecisionKind::Choose, 0);
        assert_eq!(w.choice(1, &d, 0, None, || 0)[0], Some(Seen::NoAnswer));
        let one = Counts {
            actions: 3,
            undone: 1,
            repeat: 7,
            no_answer: 0,
        };
        let mut run = w.counts();
        run.add(&one);
        assert_eq!(
            run,
            Counts {
                no_answer: 1,
                ..one
            }
        );
    }
}
