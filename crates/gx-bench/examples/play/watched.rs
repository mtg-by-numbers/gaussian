//! The watch over a game of the bench world (`gx_policy::watch`): actions
//! undone after they began, one action repeated at one position, decisions
//! with no answer. It reads the position before the step and the answer after
//! it, since the world picks its own policy's answer inside the step.

use std::sync::Mutex;

use gx_bench::transition::n4::RealWorld;
use gx_core::control::Decision;
use gx_policy::watch::{self, Counts, Watch};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::Derived;
use gx_view::derive::Buffer;

use super::rows::Row;

/// What the run's games counted; the rows do not carry it, so a resumed run
/// says only what it played itself.
static RUN: Mutex<Counts> = Mutex::new(Counts {
    actions: 0,
    undone: 0,
    repeat: 0,
    no_answer: 0,
});

/// Adds a finished game to the run's counts.
pub fn add(c: &Counts) {
    RUN.lock().unwrap_or_else(|e| e.into_inner()).add(c);
}

/// What the run's games counted so far (the soak's line: its summary has the
/// endings of its games).
pub fn counts() -> String {
    let c = *RUN.lock().unwrap_or_else(|e| e.into_inner());
    format!("play: watched: {c}")
}

/// The run's one line: the watch's counts, and how its games ended badly.
pub fn line(rows: &[Row]) -> String {
    let n = |outcome: &str| rows.iter().filter(|r| r.outcome == outcome).count();
    format!(
        "{}; games ended by the decision cap {}, by the turn cap {}, in an error {}, in a panic {}",
        counts(),
        n("deccap"),
        n("turncap"),
        n("error"),
        n("panic"),
    )
}

/// The position a decision is answered at.
#[derive(Clone, Copy)]
pub struct At {
    turn: u32,
    options: usize,
    key: u64,
}

/// One game's watch, and the buffers its `chars` are pulled in: the world
/// lends its own shared.
pub struct Eye {
    watch: Watch,
    d: Box<Derived>,
    x: Box<Scratch>,
}

impl Eye {
    pub fn new() -> Self {
        Eye {
            watch: Watch::NEW,
            d: Box::new(Derived::ZERO),
            x: Box::new(Scratch::ZERO),
        }
    }

    /// Reads the position `d` is posed at, before it is answered.
    pub fn look(&mut self, w: &mut RealWorld, d: &Decision) -> At {
        let mut codes = [0u32; 512];
        let (g, dv, program, n) = w.posed(d, &mut codes);
        let key = if self.watch.may_ask(d, n) {
            *self.d = *dv;
            let pulled = gx_view::chars::pull(g, &mut *self.d, &program, &mut *self.x).is_ok();
            watch::key(g, pulled.then(|| self.d.view()), d.answerer)
        } else {
            0
        };
        At {
            turn: g.turn_plan.turn_no,
            options: n,
            key,
        }
    }

    /// `d`, posed at `at`, was answered with action `code`.
    pub fn answered(&mut self, at: At, d: &Decision, code: u32) {
        let code = (at.options > 0).then_some(code);
        self.watch.choice(at.turn, d, at.options, code, || at.key);
    }

    pub fn counts(&self) -> Counts {
        self.watch.counts()
    }
}
