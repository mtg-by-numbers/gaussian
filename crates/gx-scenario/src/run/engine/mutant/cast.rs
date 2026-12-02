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
    (M::PassSkipsSeat, &["117.3d", "117.3"]),
    (M::OnePassEndsStep, &["500.2"]),
    (M::SorceryAnyTime, &["307.1", "505.6a"]),
    (M::AnnounceIgnored, &["107.3a"]),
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
    seat: u8,
    /// Its object targets (players are never stale).
    targets: Vec<u32>,
    regs: [u32; 8],
}

impl<G: Layout> Game<G> {
    /// [`Mutation::XLeftOut`]: X colourless units back after the cast.
    pub(in crate::run::engine) fn x_refund(&mut self, a: &Action) -> Result<(), Refusal> {
        if self.mutation != Mutation::XLeftOut {
            return Ok(());
        }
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
            let Some(ops) = self.prog.spell(s.card, 0).map(|sp| sp.ops.to_vec()) else {
                continue;
            };
            let _ = self.exec(s.seat, s.regs, &ops)?;
        }
        Ok(())
    }
}
