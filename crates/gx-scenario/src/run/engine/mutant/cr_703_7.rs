//! `gx-scenario::run::engine::mutant::cr_703_7`: the mutations of the
//! turn-based actions and of random results (CR 703.1, 703.4c, 703.4d,
//! 703.4n, 703.4p, 705.1, 705.2, 706.1, 706.1a, 706.2, 706.3c, 706.4). Each leaves
//! the store as the broken rule would, after the action ran. A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::event::emit::leave_cause;
use gx_state::event::{Event, EventKind};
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
    /// A die's result is read wrongly: the effect takes the wrong row of its
    /// results table, so a life change after a roll goes the other way (CR
    /// 706.1, 706.1a: the dice rolled, 706.2, 706.3a: the table's striations,
    /// 706.4).
    DieResultMisread,
    /// "Roll again" is ignored once the second die has been drawn: the life
    /// the reroll's result gave is undone, as if the first result stood
    /// (CR 706.3c).
    RollAgainIgnored,
    /// A step-begin watcher resolves at once as the step begins, like a
    /// turn-based action: no `TriggerPend`, nothing on the stack (CR 703.1a).
    StepWatcherResolvesAtOnce,
    /// One object dies per state-based-action check: of the objects one check
    /// put into a graveyard, only the first stays there and the rest go back to
    /// the battlefield, so priority comes back with some of them alive (CR
    /// 704.1: they happen without the stack, before priority; 704.8: leave
    /// triggers see the one state before the whole check).
    OneDeathPerCheck,
    /// An ability that watches for a game state is performed at once, as a
    /// state-based action would be: no `TriggerPend` is left and nothing
    /// waits on the stack (CR 704.1a: such abilities are triggered abilities,
    /// not state-based actions).
    StateWatcherActsAtOnce,
    /// A seat that meets two losing conditions in one check leaves once for
    /// each: a second `SeatLeaves` is logged for a seat at 0 life that also
    /// holds ten poison counters (CR 704.7: state-based actions with the same
    /// result are treated as one).
    SameResultTwice,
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
    (M::DieResultMisread, &["706.1", "706.1a", "706.2", "706.3a", "706.4"]),
    (M::RollAgainIgnored, &["706.3c"]),
    (M::StepWatcherResolvesAtOnce, &["703.1a"]),
    (M::OneDeathPerCheck, &["704.1", "704.8"]),
    (M::StateWatcherActsAtOnce, &["704.1a"]),
    (M::SameResultTwice, &["704.7"]),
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
            Mutation::RollAgainIgnored => {
                if self.log.of(EventKind::Chance as u8) >= 2 {
                    self.lives_after_chance(b, false);
                }
            }
            Mutation::StepWatcherResolvesAtOnce => self.resolve_step_watcher(b)?,
            Mutation::OneDeathPerCheck => self.one_death_per_check(b)?,
            Mutation::StateWatcherActsAtOnce => self.state_watcher_at_once()?,
            Mutation::SameResultTwice => self.same_result_twice(),
            _ => {}
        }
        Ok(())
    }

    /// Every permanent the action untapped is tapped again.
    fn retap(&mut self, b: &Before) {        for (s, o) in self.g.regions().slots.iter_mut().zip(&b.slots) {
            if o.status & status::TAPPED != 0 && s.zone == o.zone {
                s.status |= status::TAPPED;
            }
        }
    }

    /// Every copy on the stack is made a card (its copy mark is cleared).
    fn copies_are_cards(&mut self) {        let n = self.n();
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

    /// [`Mutation::OneDeathPerCheck`]: the first object the check put into a
    /// graveyard stays there; every other one goes back to the battlefield
    /// (CR 704.1, 704.8 broken).
    fn one_death_per_check(&mut self, b: &Before) -> Result<(), Refusal> {
        let n = self.n();
        let (field, seats) = (zone::battlefield(n), self.seats as usize);
        let mut kept = false;
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = self.g.regions().slots.get(i).map(|s| s.zone) else {
                continue;
            };
            if old.zone != field || !in_graveyard(now, seats) {
                continue;
            }
            if kept {
                self.move_slot_dirty(i, now, field, zone::Pos::Top)?;
            } else {
                kept = true;
            }
        }
        Ok(())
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

    /// A trigger this action left pending is resolved at once, with no
    /// `TriggerPend` kept, as if it were a state-based action (704.1a broken).
    fn state_watcher_at_once(&mut self) -> Result<(), Refusal> {
        if self.log.of(EventKind::TriggerPend as u8) == 0 || self.stack_len() == 0 {
            return Ok(());
        }
        self.pass_until_stack_empty()?;
        self.log.clear_kind(EventKind::TriggerPend as u8);
        Ok(())
    }

    /// [`Mutation::SameResultTwice`]: each seat at 0 life with ten poison
    /// counters that left in this check has a second `SeatLeaves` logged
    /// (704.7 broken: two losing results are not treated as one).
    fn same_result_twice(&mut self) {
        let kind = EventKind::SeatLeaves as u8;
        if self.log.of(kind) != 1 {
            return;
        }
        let both = self
            .g
            .regions()
            .seats
            .iter()
            .position(|x| x.life <= 0 && x.poison >= 10);
        if let Some(seat) = both {
            let ev = Event::new(EventKind::SeatLeaves, 0)
                .with_b(1u32 << seat)
                .with_cause(leave_cause::LOSE);
            gx_state::journal::FullLog::append(&mut self.log, &ev);
        }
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

/// Whether zone `z` is a seat's graveyard (CR 404.1).
fn in_graveyard(z: u8, seats: usize) -> bool {
    (0..seats).any(|s| z == zone::graveyard(s))
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// The scenario the state-based-action wrong engine must kill, and the
    /// `[expect]` line it dies on.
    #[test]
    fn one_death_per_check_fails_the_batch() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let file = "704/all-state-based-actions-happen-at-once.scn";
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name("OneDeathPerCheck").expect("registered");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("expected Fail, got {:?}", bad.outcome);
        };
        assert_eq!(ps[0].line, 28, "{}", ps[0].msg);
        assert_eq!(
            ps[0].msg, "expected Count(Seat(0), Graveyard, 2), engine has count 1",
            "line {}",
            ps[0].line
        );
    }

    /// CR 706.3a: a die's result is read by its results table, so a wrong row
    /// changes what the effect does.
    #[test]
    fn a_results_table_reads_the_roll_it_branches_on() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let file = "706/a-die-roll-result-is-read-by-a-results-table.scn";
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name("DieResultMisread").expect("registered");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("expected Fail, got {:?}", bad.outcome);
        };
        assert_eq!((ps[0].line, ps[0].msg.as_str()), (33, "expected Life(Seat(0), 25), engine has life 15"));
    }

    /// CR 706.1, 706.1a: a roll names its die and how many, so the life an
    /// effect gains from the dice it rolled changes when the result is misread.
    #[test]
    fn a_roll_names_its_die_and_how_many() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let file = "706/a-roll-names-its-die-and-how-many.scn";
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name("DieResultMisread").expect("registered");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    }

    /// CR 706.3c: "roll again" rolls the same die again and the effect reads
    /// the new result, so a reroll whose result is dropped changes the life.
    #[test]
    fn a_roll_again_reads_the_second_roll() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let file = "706/a-roll-again-rolls-the-same-die-again.scn";
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name("RollAgainIgnored").expect("registered");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    }

    /// CR 704.7: a seat with two losing conditions leaves once, so a second
    /// `SeatLeaves` for it changes the count `events SeatLeaves 1` reads.
    #[test]
    fn two_losing_reasons_leave_once() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let file = "704/a-seat-with-two-losing-reasons-loses-once.scn";
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name("SameResultTwice").expect("registered");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    }
}
