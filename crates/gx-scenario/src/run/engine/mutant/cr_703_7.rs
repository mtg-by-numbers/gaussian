//! `gx-scenario::run::engine::mutant::cr_703_7`: the mutations of the
//! turn-based actions and of random results (CR 703.1, 703.4c, 703.4d,
//! 703.4n, 703.4p, 705.1, 705.2, 706.2, 706.4). Each leaves the store as
//! the broken rule would, after the action ran. A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::event::EventKind;
use gx_state::zone::{self, ZoneKind, status};

group! {
    Cr7037;
    /// The untap step untaps nothing: what a turn began by untapping is
    /// tapped again (CR 703.4c, 703.1).
    UntapStepLost,
    /// The draw step draws nothing: a card drawn from the library into
    /// hand goes back (CR 703.4d, 703.1).
    DrawStepLost,
    /// Cleanup discards nothing down to the hand size: a card discarded
    /// from hand goes back (CR 703.4n).
    HandSizeIgnored,
    /// Cleanup removes no damage: marked damage that was cleared is
    /// marked again (CR 703.4p).
    DamageKept,
    /// Declaring attackers declares none: a creature newly attacking is
    /// not (CR 703.4i).
    AttackersNotDeclared,
    /// Declaring blockers declares none: a creature newly blocking is not
    /// (CR 703.4j).
    BlockersNotDeclared,
    /// Combat damage is dealt one creature at a time: a blocker killed
    /// first deals none, so the damage it marked is gone (CR 703.4m).
    DamageInSequence,
    /// A random result changes nothing the effect does: every life change
    /// after a coin or die was drawn is undone (CR 705.2, effects that
    /// care about heads or tails).
    FlipBranchLost,
    /// A copy of a spell is a card once made: it no longer ceases to
    /// exist off the stack but goes to a graveyard (CR 704.5e, 707.10a).
    CopyKeptAsCard,
    /// A coin's two sides are read the wrong way round: a life change
    /// after a flip goes the other way (CR 705.1).
    CoinSidesSwapped,
    /// A die's result is read wrongly: a life change after a roll goes
    /// the other way (CR 706.2, 706.4).
    DieResultMisread,
    /// A step-begin watcher resolves at once as the step begins, like a
    /// turn-based action: no `TriggerPend`, nothing on the stack (CR 703.1a).
    StepWatcherResolvesAtOnce,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::UntapStepLost, &["703.4c", "703.1"]),
    (M::DrawStepLost, &["703.4d"]),
    (M::DamageInSequence, &["703.4m"]),
    (M::AttackersNotDeclared, &["703.4i"]),
    (M::BlockersNotDeclared, &["703.4j"]),
    (M::HandSizeIgnored, &["703.4n"]),
    (M::DamageKept, &["703.4p"]),
    (M::FlipBranchLost, &["705.2"]),
    (M::CopyKeptAsCard, &["704.5e", "707.10a"]),
    (M::CoinSidesSwapped, &["705.1"]),
    (M::DieResultMisread, &["706.2", "706.4"]),
    (M::StepWatcherResolvesAtOnce, &["703.1a"]),
];

impl<G: Layout> Game<G> {
    /// After an action, breaks the turn-based action or the random
    /// result the mutation names.
    pub(super) fn cr_703_7_after(&mut self, b: &Before) -> Result<(), Refusal> {
        match self.mutation {
            Mutation::UntapStepLost => self.retap(b),
            Mutation::DrawStepLost => self.undo_moves(b, ZoneKind::Library, ZoneKind::Hand)?,
            Mutation::HandSizeIgnored => self.undo_moves(b, ZoneKind::Hand, ZoneKind::Graveyard)?,
            Mutation::DamageKept => self.mark_again(b),
            Mutation::DamageInSequence => self.unmark_attackers(b),
            Mutation::AttackersNotDeclared => self.undeclare(b, status::ATTACKING),
            Mutation::BlockersNotDeclared => self.undeclare(b, status::BLOCKING),
            Mutation::CopyKeptAsCard => self.copies_are_cards(),
            Mutation::FlipBranchLost => self.lives_after_chance(b, false),
            Mutation::CoinSidesSwapped | Mutation::DieResultMisread => {
                self.lives_after_chance(b, true);
            }
            Mutation::StepWatcherResolvesAtOnce => self.resolve_step_watcher(b)?,
            _ => {}
        }
        Ok(())
    }

    /// Every permanent the action untapped is tapped again.
    fn retap(&mut self, b: &Before) {
        for (s, o) in self.g.regions().slots.iter_mut().zip(&b.slots) {
            if o.status & status::TAPPED != 0 && s.zone == o.zone {
                s.status |= status::TAPPED;
            }
        }
    }

    /// Every copy on the stack is made a card (its copy mark is cleared).
    fn copies_are_cards(&mut self) {
        let n = self.n();
        for s in self.g.regions().slots.iter_mut() {
            if s.zone == zone::stack(n) {
                s.status &= !status::COPY;
            }
        }
    }

    /// Every permanent the action put into combat in the `role` is out of it.
    fn undeclare(&mut self, b: &Before, role: u16) {
        for (s, o) in self.g.regions().slots.iter_mut().zip(&b.slots) {
            if o.status & role == 0 && s.status & role != 0 {
                s.status &= !role;
            }
        }
    }

    /// Every attacking creature has only the damage it had before the action.
    fn unmark_attackers(&mut self, b: &Before) {
        for (s, o) in self.g.regions().slots.iter_mut().zip(&b.slots) {
            if s.status & status::ATTACKING != 0 && s.damage > o.damage && s.zone == o.zone {
                s.damage = o.damage;
            }
        }
    }

    /// Every permanent whose damage the action cleared has it again.
    fn mark_again(&mut self, b: &Before) {
        for (s, o) in self.g.regions().slots.iter_mut().zip(&b.slots) {
            if o.damage > 0 && s.damage == 0 && s.zone == o.zone {
                s.damage = o.damage;
            }
        }
    }

    /// Once a coin or die has been drawn, a life change of the action is
    /// undone, or with `reverse` goes the other way.
    fn lives_after_chance(&mut self, b: &Before, reverse: bool) {
        if self.log.of(EventKind::Chance as u8) == 0 {
            return;
        }
        for (i, old) in b.lives.iter().enumerate() {
            let now = self.g.regions().seats.get(i).map_or(*old, |s| s.life);
            let to = if reverse { old - (now - old) } else { *old };
            if to != now {
                self.set_life(i, to);
            }
        }
    }

    /// Resolves any trigger put on the stack as a new step began and clears
    /// `TriggerPend`, as if the step-begin watcher ran as a turn-based action
    /// (CR 703.1a).
    fn resolve_step_watcher(&mut self, b: &Before) -> Result<(), Refusal> {
        if self.g.regions().turn_plan.cursor == b.cursor || self.stack_len() == 0 {
            return Ok(());
        }
        self.pass_until_stack_empty()?;
        self.log.clear_kind(EventKind::TriggerPend as u8);
        Ok(())
    }

    /// Passes priority around the table until the stack is empty (fixture
    /// helper for mutants where a trigger or spell resolves without the stack).
    pub(super) fn pass_until_stack_empty(&mut self) -> Result<(), Refusal> {
        for _ in 0..32 {
            if self.stack_len() == 0 {
                return Ok(());
            }
            let Some(d) = self.pending()? else {
                return Ok(());
            };
            if d.kind != gx_core::control::DecisionKind::Priority {
                return Ok(());
            }
            let pass = crate::dsl::Action {
                seat: crate::dsl::Seat(d.answerer),
                verb: crate::dsl::Verb::Pass,
                args: Vec::new(),
            };
            let ans = super::super::verbs::Answer {
                want: gx_core::legal::code(gx_core::legal::class::PASS, 0),
                alt: None,
                kind: super::super::verbs::Kind::Verb,
            };
            self.answer(&pass, ans)?;
        }
        Ok(())
    }
}
