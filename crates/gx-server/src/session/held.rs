//! `gx-server::session::held`: how far each recipient has been told, and when what it is told waits.
//!
//! The rows of the collector ([`crate::record::Collect`]) carry the objects they name as each event
//! left them, so what a seat may see of an event is what it saw as it happened, however late it is
//! written (CR 400.2, 701.20a). A question may be asked only because its seat holds a certain card. So
//! one that is asked in the middle of something holds the rows back from the others: a message that
//! ended where the question stood would tell that it was asked. They are written at the next question
//! to that recipient, or once no such question is open, as in a game in which nobody was asked. A
//! rollback takes the rows it undid with it, told or not. The numbers a recipient is told for objects
//! ([`view::Numbers`]) go on with the rows it is told of, so they wait with them.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use std::sync::Arc;

use gx_core::control::DecisionKind;
use gx_view::ce::part::Program;

use super::{Buffers, Defs, Dv, N, Session, St, State};
use crate::view;

/// What one recipient, a seat or the viewer that is no seat, has been told.
#[derive(Clone, Default)]
pub(super) struct Told {
    /// The number of events of the game it was told of, or passed by.
    upto: u64,
    /// An event it was told of has been undone since (CR 734).
    rolled: bool,
    /// The game as it was before the rows it waits for: what a view asked for meanwhile shows.
    before: Option<Arc<St>>,
}

impl<P: Program> Session<P> {
    /// Whether what `to` (a seat, or a viewer) would be told now waits for another seat's answer: it does
    /// at every question inside a cast, an activation, a resolution or a check. Such a question may be
    /// asked only because of a hidden card, and what it offers does not say so. Priority and mulligans are
    /// asked in every game, so nothing waits there. Attacks and blocks are asked because of what all can
    /// see as long as no card gives mana from the hand (a tax on each of them is asked for only of who
    /// can pay); `tests/hidden_questions.rs` fails as soon as one does.
    pub(super) fn waits(&self, to: u8) -> bool {
        let State::Posed(p) = &self.state else {
            return false;
        };
        let inside = matches!(
            p.decision.kind,
            DecisionKind::Choose | DecisionKind::TriggerOrder
        );
        inside && to != view::ALL && to != p.decision.answerer
    }

    /// Takes up a rollback: whoever was told of an event that it undid is told so, and goes on from there.
    pub(super) fn undo_told(&mut self) {
        if let Some(low) = self.log.undone.take() {
            for t in self.told_of.iter_mut().filter(|t| t.upto > low) {
                (t.upto, t.rolled) = (low, true);
            }
        }
    }

    /// The `update` that `to` is written after a transition from `before`: every event it was not told
    /// of. `None` when it may see none of them, or when they wait.
    pub(super) fn tell(
        &mut self,
        to: u8,
        defs: &mut Defs,
        before: Option<&Arc<St>>,
    ) -> Option<String> {
        let at = usize::from(to).min(N);
        if self.waits(to) {
            self.pass_by(to, before);
            return None;
        }
        let end = self.log.end();
        let t = core::mem::replace(
            &mut self.told_of[at],
            Told {
                upto: end,
                ..Told::default()
            },
        );
        let rows = core::mem::take(&mut self.log.rows);
        let from = t.upto.saturating_sub(self.log.base) as usize;
        let line = self.update(to, defs, rows.get(from..).unwrap_or_default(), t.rolled);
        self.log.rows = rows;
        line
    }

    /// Writes nothing to `to`. What waits for it stays, with the game before it, also for a viewer that
    /// is not there yet; the rest is not told later either.
    pub(super) fn pass_by(&mut self, to: u8, before: Option<&Arc<St>>) {
        let (waits, upto) = (self.waits(to), self.log.end());
        let t = &mut self.told_of[usize::from(to).min(N)];
        if !waits {
            // Its numbers are those of the game all the same: a view may be asked for.
            let from = t.upto.saturating_sub(self.log.base) as usize;
            let rows = self.log.rows.get(from..).unwrap_or_default();
            self.nums.follow(to, rows, |_, _| ());
            self.nums.catch_up(to, &mut self.g);
        }
        if waits {
            t.before = t.before.take().or_else(|| before.cloned());
        } else {
            *t = Told {
                upto,
                ..Told::default()
            };
        }
    }

    /// Drops the rows that every recipient was told of.
    pub(super) fn drop_told(&mut self) {
        let all = self.told_of.iter().map(|t| t.upto).min();
        self.log.drop_to(all.unwrap_or(0));
    }

    /// Runs `f` over the game as `to` may see it now: as it is, or, while rows wait for it, as it was
    /// before them.
    pub(super) fn as_told<T>(&mut self, to: u8, f: impl FnOnce(&mut Self) -> T) -> T {
        let t = &self.told_of[usize::from(to).min(N)];
        let Some(before) = t.before.clone() else {
            return f(self);
        };
        let mut other: Buffers = (Box::new(*before), Box::new(Dv::ZERO));
        core::mem::swap(&mut self.g, &mut other.0);
        core::mem::swap(&mut self.d, &mut other.1);
        let out = f(self);
        (self.g, self.d) = other;
        out
    }
}
