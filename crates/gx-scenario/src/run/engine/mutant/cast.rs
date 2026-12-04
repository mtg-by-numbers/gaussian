//! `gx-scenario::run::engine::mutant::cast`: the casting and priority
//! mutations (601.2f, 117.3a, 117.3b, 117.3c, 608.2b). Each emulates a wrong engine
//! around one decision verb (117.3c covers activations too): mana given back, a pass forced on the seat that
//! should hold priority, or a fizzled spell's effect run anyway. A fixture,
//! never a game.

use super::super::verbs::{Answer, Kind};
use super::super::{Game, Layout};
use super::Mutation;
use crate::dsl::{Action, Arg, Seat, Verb};
use crate::run::Refusal;
use gx_core::control::DecisionKind;
use gx_core::legal::{class, code};
use gx_state::event::{Event, EventKind, mana};
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::ce::part::Program;

group! {
    Cast;
    /// A pass changes nothing: priority stays, the step never ends (CR 117.3d, 117.4, 500.2).
    PassIgnored,
    /// A target choice takes another candidate than the one chosen (CR 601.2c).
    TargetIgnored,
    /// A mode or X announcement takes another value than the one chosen (CR 601.2b).
    AnnounceIgnored,
    /// A divided amount's list starts at 0: each share but the last reads
    /// one lower, the last takes the rest (CR 601.2d).
    ShareShifted,
    /// X is left out of the total cost: X units come back after the cast (CR 601.2f).
    XLeftOut,
    /// After a cast the caster passes at once: priority goes to the next seat (CR 117.3c).
    CastPassesPriority,
    /// After a resolution the active seat passes at once (CR 117.3b).
    ResolvePassesPriority,
    /// A spell whose targets are all illegal resolves anyway: its effect
    /// runs on what it can (CR 608.2b).
    NoTargetRecheck,
    /// A step that gives priority gives it first to the seat after the
    /// active one: the active seat passes at once (CR 117.3a, 117.3).
    StepPassesPriority,
    /// A pass gives priority to the seat after the next: the next seat passes at once (CR 117.3d, 117.3).
    PassSkipsSeat,
    /// The active seat's pass with an empty stack ends the step: the others pass at once (CR 500.2).
    OnePassEndsStep,
    /// Every spell has instant timing: a sorcery is cast at any priority (CR 307.1).
    SorceryAnyTime,
    /// A mana ability's mana leaves the pool again after the action that
    /// activated it, so a mana ability pays a cost only when it is activated
    /// inside the payment itself (CR 117.1d).
    ManaAbilityAtPriorityProducesNothing,
    /// An additional cost is left out of the total: the generic mana it takes
    /// comes back to the pool after the cast (CR 118.8a, 601.2f).
    AdditionalCostSkipped,
    /// The mana window takes its mana without activating anything: the
    /// source named for the payment is still untapped afterwards (CR 118.2).
    ManaWindowIgnoresSources,
    /// A cast that cannot be paid for is reversed but its payment is not: the
    /// mana the abandoned activation added stays in the pool (CR 601.6).
    RollbackNotUndone,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::PassIgnored, &["117.4"]),
    (M::TargetIgnored, &["601.2c"]),
    (M::ShareShifted, &["601.2d"]),
    (M::AnnounceIgnored, &["601.2b"]),
    (M::CastPassesPriority, &["117.3c"]),
    (M::ResolvePassesPriority, &["117.3b"]),
    (M::NoTargetRecheck, &["608.2b"]),
    (M::StepPassesPriority, &["117.3a", "117.3"]),
    (M::PassSkipsSeat, &["117.3d", "117.3", "117.1"]),
    (M::OnePassEndsStep, &["500.2"]),
    (M::SorceryAnyTime, &["307.1", "505.6a"]),
    (M::AnnounceIgnored, &["107.3a", "118.4"]),
    (M::ManaAbilityAtPriorityProducesNothing, &["117.1d"]),
    (M::AdditionalCostSkipped, &["118.8a"]),
    (M::ManaWindowIgnoresSources, &["118.2"]),
    (M::RollbackNotUndone, &["601.6"]),
];

/// Claim-scoped wrong engines of this group, each with its CR ids and the
/// scenario stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::XLeftOut,
    &["601.2f"],
    &["x-is-announced-and-paid"],
)];

/// A spell on the stack before a pass, for [`Mutation::NoTargetRecheck`].
pub(in crate::run::engine) struct OnStack {
    obj: ObjRef,
    card: u16,
    /// Which face is on the stack (an Adventure is not face 0).
    face: u8,
    /// Cast fused (CR 702.102): its halves' routines run, not face 0's.
    fused: bool,
    seat: u8,
    /// Its object targets (players are never stale).
    targets: Vec<u32>,
    regs: [u32; 8],
}

impl<G: Layout> Game<G> {
    /// The cost mutations' post-cast hook, run after every `cast`:
    /// [`Mutation::XLeftOut`], [`Mutation::AdditionalCostSkipped`] and
    /// [`Mutation::ManaWindowIgnoresSources`].
    pub(in crate::run::engine) fn x_refund(&mut self, a: &Action) -> Result<(), Refusal> {
        match self.mutation {
            Mutation::XLeftOut => self.x_left_out(a),
            Mutation::AdditionalCostSkipped => self.generic_back(a, 1),
            Mutation::ManaWindowIgnoresSources => self.untap_payers(a),
            _ => Ok(()),
        }
    }

    /// [`Mutation::AdditionalCostSkipped`]: `n` colourless units back to the
    /// caster's pool, as an engine that never added the additional cost to the
    /// total would leave them there.
    fn generic_back(&mut self, a: &Action, n: u8) -> Result<(), Refusal> {
        let key = mana::key(0, 5, mana::GENERIC);
        let ev = Event::new(EventKind::AddMana, 0)
            .with_seat(a.seat.0)
            .with_c(mana::word(key, n));
        self.emit(ev).map(|_| ())
    }

    /// [`Mutation::ManaWindowIgnoresSources`]: every source the cast named for
    /// its payment is untapped again, so the mana window's activation never
    /// happened.
    fn untap_payers(&mut self, a: &Action) -> Result<(), Refusal> {
        let slots: Vec<usize> = a
            .args
            .windows(2)
            .filter_map(|w| match w {
                [Arg::Word(k), Arg::Handle(h)] if k == "pay" => self.live_slot(h),
                _ => None,
            })
            .collect();
        for slot in slots {
            let Some(s) = self.g.regions().slots.get(slot).copied() else {
                continue;
            };
            let obj = ObjRef {
                slot: slot as u16,
                incarnation: s.incarnation,
            };
            self.emit(Event::untap(0, obj.to_u32()))?;
        }
        Ok(())
    }

    /// [`Mutation::XLeftOut`]: X colourless units back after the cast.
    fn x_left_out(&mut self, a: &Action) -> Result<(), Refusal> {
        let x = a
            .args
            .windows(2)
            .find_map(|w| match w {
                [Arg::Word(k), Arg::Int(v)] if k == "x" => u8::try_from(*v).ok(),
                _ => None,
            })
            .unwrap_or(0);
        if x > 0 {
            let key = mana::key(0, 5, mana::GENERIC);
            let ev = Event::new(EventKind::AddMana, 0)
                .with_seat(a.seat.0)
                .with_c(mana::word(key, x));
            self.emit(ev)?;
        }
        Ok(())
    }

    /// [`Mutation::ManaAbilityAtPriorityProducesNothing`]: the mana a seat's
    /// mana ability just added is taken out of the pool again, so an engine
    /// that credits a mana ability only inside a cost payment (CR 117.1d)
    /// pays nothing for an ability activated with priority.
    pub(in crate::run::engine) fn priority_produced_nothing(&mut self) -> Result<(), Refusal> {
        if self.mutation != Mutation::ManaAbilityAtPriorityProducesNothing {
            return Ok(());
        }
        let Some(d) = self.pending()? else {
            return Ok(());
        };
        let seat = d.answerer;
        for c in self.pool_cells(seat as usize) {
            let n = mana::count(c);
            if n == 0 {
                continue;
            }
            let ev = Event::new(EventKind::SpendMana, 0)
                .with_seat(seat)
                .with_c(mana::word(mana::key_of(c), n.min(255) as u8));
            self.emit(ev)?;
        }
        Ok(())
    }

    /// [`Mutation::RollbackNotUndone`]: the mana an activation added is left
    /// in the pool even when the cast that asked for it was reversed, so the
    /// pool is no longer what it was before the cast (CR 601.6).
    fn rollback_not_undone(&mut self) -> Result<(), Refusal> {
        let Some(d) = self.pending()? else {
            return Ok(());
        };
        let key = mana::key(0, 5, mana::GENERIC);
        let ev = Event::new(EventKind::AddMana, 0)
            .with_seat(d.answerer)
            .with_c(mana::word(key, 1));
        self.emit(ev)?;
        Ok(())
    }

    /// [`Mutation::CastPassesPriority`] after a cast, and
    /// [`Mutation::ResolvePassesPriority`] after a pass that resolved: the
    /// seat given priority passes it at once.
    pub(in crate::run::engine) fn priority_mutation(
        &mut self,
        verb: Verb,
        [stack, steps]: [usize; 2],
    ) -> Result<(), Refusal> {
        let now = self.stack_len();
        let began = self.log.of(EventKind::StepBegin as u8) as usize > steps;
        let active = self.g.regions().turn_plan.active;
        if self.mutation == Mutation::ManaAbilityAtPriorityProducesNothing && verb == Verb::Activate {
            self.priority_produced_nothing()?;
            return Ok(());
        }
        if self.mutation == Mutation::RollbackNotUndone && verb == Verb::Activate {
            self.rollback_not_undone()?;
            return Ok(());
        }
        let hit = match self.mutation {
            Mutation::StepPassesPriority => began,
            Mutation::CastPassesPriority => {
                matches!(verb, Verb::Cast | Verb::Activate) && now > stack
            }
            Mutation::ResolvePassesPriority => verb == Verb::Pass && now < stack,
            Mutation::PassSkipsSeat => verb == Verb::Pass && now == stack && !began,
            Mutation::OnePassEndsStep => {
                return self.one_pass_ends(verb, now, steps);
            }
            _ => false,
        };
        if !hit {
            return Ok(());
        }
        let Some(d) = self.pending()? else {
            return Ok(());
        };
        if d.kind != DecisionKind::Priority
            || (self.mutation == Mutation::StepPassesPriority && d.answerer != active)
        {
            return Ok(());
        }
        let pass = Action {
            seat: Seat(d.answerer),
            verb: Verb::Pass,
            args: Vec::new(),
        };
        let ans = Answer {
            want: code(class::PASS, 0),
            alt: None,
            kind: Kind::Verb,
        };
        self.answer(&pass, ans).map(|_| ())
    }

    /// [`Mutation::OnePassEndsStep`]: after the active seat's pass with an
    /// empty stack, every other seat passes until a step begins.
    fn one_pass_ends(&mut self, verb: Verb, now: usize, steps: usize) -> Result<(), Refusal> {
        let active = self.g.regions().turn_plan.active;
        if verb != Verb::Pass || now != 0 {
            return Ok(());
        }
        for _ in 0..8 {
            if self.log.of(EventKind::StepBegin as u8) as usize > steps {
                return Ok(());
            }
            let Some(d) = self.pending()? else {
                return Ok(());
            };
            if d.kind != DecisionKind::Priority || d.answerer == active {
                return Ok(());
            }
            let pass = Action {
                seat: Seat(d.answerer),
                verb: Verb::Pass,
                args: Vec::new(),
            };
            let ans = Answer {
                want: code(class::PASS, 0),
                alt: None,
                kind: Kind::Verb,
            };
            self.answer(&pass, ans)?;
        }
        Ok(())
    }

    /// The spells on the stack before a pass, when the mutation skips the
    /// target recheck.
    pub(in crate::run::engine) fn unchecked_targets(&mut self, verb: Verb) -> Vec<OnStack> {
        if self.mutation != Mutation::NoTargetRecheck || verb != Verb::Pass {
            return Vec::new();
        }
        let n = self.n();
        let slots: Vec<u16> = {
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::stack(n)).to_vec()
        };
        let mut out = Vec::new();
        for sl in slots {
            let Some(s) = self.g.regions().slots.get(sl as usize).copied() else {
                continue;
            };
            let Some(spell) = self.prog.spell(s.card, s.face) else {
                continue;
            };
            let count = spell.targets.len();
            let players: Vec<bool> = spell.targets.iter().map(|t| t.players).collect();
            let obj = ObjRef {
                slot: sl,
                incarnation: s.incarnation,
            };
            let regs = gx_core::control::cast::targets_of(&mut *self.g, obj, count);
            let targets = regs
                .iter()
                .zip(&players)
                .filter(|(_, p)| !**p)
                .map(|(t, _)| *t)
                .collect();
            out.push(OnStack {
                obj,
                card: s.card,
                face: s.face,
                fused: s.cast_as == gx_state::event::emit::cast_as::FUSED,
                seat: s.controller(),
                targets,
                regs,
            });
        }
        out
    }

    /// Runs the effect of every spell that left the stack with all its
    /// object targets gone: what an engine without 608.2b's recheck does.
    pub(in crate::run::engine) fn resolve_unchecked(
        &mut self,
        list: Vec<OnStack>,
    ) -> Result<(), Refusal> {
        for s in list {
            let gone = store::resolve(self.g.regions().slots, s.obj).is_none();

            let slots = self.g.regions().slots;
            let fizzled = !s.targets.is_empty()
                && s.targets
                    .iter()
                    .all(|t| store::resolve(slots, ObjRef::from_u32(*t)).is_none());
            if !gone || !fizzled {
                continue;
            }
            if s.fused {
                // CR 702.102d: the left half's routine, then the right's, whose
                // registers start past the left half's targets.
                let n1 = self.prog.spell(s.card, 1).map_or(0, |sp| sp.targets.len());
                let mut right = [0; 8];
                for (i, r) in right.iter_mut().enumerate() {
                    *r = s.regs.get(n1 + i).copied().unwrap_or(0);
                }
                for (face, regs) in [(1, s.regs), (2, right)] {
                    if let Some(ops) = self.prog.spell(s.card, face).map(|sp| sp.ops.to_vec()) {
                        let _ = self.exec(s.seat, regs, &ops)?;
                    }
                }
                continue;
            }
            let Some(ops) = self.prog.spell(s.card, s.face).map(|sp| sp.ops.to_vec()) else {
                continue;
            };
            let _ = self.exec(s.seat, s.regs, &ops)?;
        }
        Ok(())
    }
}
