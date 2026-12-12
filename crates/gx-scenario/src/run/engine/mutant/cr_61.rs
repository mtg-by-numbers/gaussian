//! `gx-scenario::run::engine::mutant::cr_61`: mutations of the cr-61 lane
//! (CR 603 to 612). Each reads a card-table row wrongly when it is compiled
//! (`program::ability`, `program::statics`): a trigger that matches the
//! wrong event or none, or a static that works in every zone. A fixture,
//! never a game.

use super::super::verbs::{Answer, Kind};
use super::super::{Game, Layout};
use super::Mutation;
use crate::dsl::{Action, Seat, Verb};
use crate::run::Refusal;
use gx_core::control::DecisionKind;
use gx_core::legal::{class, code};
use gx_prog::spell::On;

group! {
    Cr61;
    /// A triggered ability never matches an event: nothing triggers, so
    /// nothing is put on the stack (CR 603.1, 603.3).
    TriggersNeverMatch,
    /// "At the beginning of your upkeep" listens to the draw step (CR 603.2b).
    UpkeepReadAsDraw,
    /// "When this enters" listens to a permanent dying (CR 603.6).
    EnterReadAsDie,
    /// "Dies" listens to a permanent leaving the battlefield for any zone, so
    /// an exiled creature "dies" too (CR 700.4).
    DiesReadAsLeave,
    /// A static ability works in every zone, so its effect outlives its
    /// source's leaving the battlefield (CR 611.3, 611.3b, 604.7).
    StaticWorksEverywhere,
    /// A counted filter names no zone, so cards in a graveyard count too
    /// (CR 609.2).
    CountsEveryZone,
    /// The top of the stack resolves after one pass: every other seat is
    /// taken to have passed too (CR 608.1, 117.4).
    ResolvesOnFirstPass,
    /// A spell's statements run last to first, `RET` kept at the end (CR 608.2).
    StatementsReversed,
    /// A spell's copy is never made (CR 707.10). Nothing checks that a copy
    /// enters as a token, so it proves nothing of 608.3f (#807).
    PermanentCopyLost,
    /// "Attached" in a static reads as the source itself (CR 604.4).
    AttachedStaticOnSource,
    /// A state trigger never triggers (CR 603.8).
    StateTriggersIgnored,
    /// No trigger, compiled or built in, ever triggers, so none is put on the
    /// stack at the next opportunity (CR 603.3).
    NothingTriggers,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::TriggersNeverMatch, &["603.1"]),
    (M::UpkeepReadAsDraw, &["603.2b"]),
    (M::EnterReadAsDie, &["603.6"]),
    (M::DiesReadAsLeave, &["700.4"]),
    (M::StaticWorksEverywhere, &["611.3", "611.3b", "604.7"]),
    (M::CountsEveryZone, &["609.2"]),
    (M::ResolvesOnFirstPass, &["608.1"]),
    (M::StatementsReversed, &["608.2"]),
    (M::PermanentCopyLost, &["707.10"]),
    (M::AttachedStaticOnSource, &["604.4"]),
    (M::StateTriggersIgnored, &["603.8"]),
    (M::NothingTriggers, &["603.3"]),
];

impl Mutation {
    /// The event a `triggered` row listens to, as this lane's mutation reads it.
    pub(in crate::run::engine) fn cr61_on(self, on: On) -> On {
        match (self, on) {
            (Self::TriggersNeverMatch | Self::NothingTriggers, _) => On::Step(0xFF),
            // CR 603.8: a compiled state row never triggers.
            (Self::StateTriggersIgnored, On::State) => On::Step(0xFF),
            (Self::UpkeepReadAsDraw, On::Step(1)) => On::Step(2),
            (Self::EnterReadAsDie, On::Enter) => On::Die,
            (Self::DiesReadAsLeave, On::Die) => On::Leave,
            // CR 603.6c: a "put into a graveyard from anywhere" row is a leave
            // row too: the wrong engine never hears it.
            (Self::LeaveTriggersIgnored, On::ToGraveyard) => On::Step(0xFF),
            // CR 603.2: the wrong event, for a compiled row as for the damage
            // words and death-watch stubs `rules::TriggerEventMisread` reads.
            (Self::TriggerEventMisread, On::Enter) => On::Die,
            (Self::TriggerEventMisread, On::Die) => On::Enter,
            // CR 701.21a: a sacrifice row reads as a death row.
            (Self::TriggerEventMisread, On::Sacrifice) => On::Die,
            // CR 603.10a: a graveyard-leaving row reads as a death row.
            (Self::TriggerEventMisread, On::LeaveGraveyard) => On::Die,
            // CR 603.2: a becomes-a-target row reads as an attack row.
            (Self::TriggerEventMisread, On::BecomesTarget) => On::Attacks,
            // CR 508.3a, 603.2: an attack row reads as a blocks row, as the
            // per-recipient damage words already do.
            (Self::TriggerEventMisread, On::Attacks) => On::Blocks,
            // CR 603.2: a player event reads as the other player event it is
            // easy to confuse, so a draw trigger waits on a life gain and the
            // other way round.
            (Self::TriggerEventMisread, On::Draw) => On::GainLife,
            (Self::TriggerEventMisread, On::GainLife) => On::Draw,
            _ => on,
        }
    }

    /// A routine's text as this lane's mutation reads it.
    pub(in crate::run::engine) fn cr61_text(self, t: &str) -> String {
        match self {
            Self::StatementsReversed => {
                let mut parts: Vec<&str> = t.split(';').collect();
                let last = parts.pop();
                parts.reverse();
                parts.extend(last);
                parts.join(";")
            }
            Self::PermanentCopyLost => t.replace("COPY_STACK_OBJECT r1, r0, ctx.controller", "RET"),
            _ => t.to_string(),
        }
    }

    /// A counted filter's zone literal is dropped (CR 609.2).
    pub(in crate::run::engine) fn cr61_count_any_zone(self) -> bool {
        self == Self::CountsEveryZone
    }

    /// A static's zone mask (CR 604.5; 0 is the battlefield only).
    pub(in crate::run::engine) fn cr61_zones(self) -> u8 {
        if self == Self::StaticWorksEverywhere {
            0xFF
        } else {
            0
        }
    }
}

impl<G: Layout> Game<G> {
    /// [`Mutation::ResolvesOnFirstPass`]: after a pass that left the stack as
    /// it was, each seat still holding priority passes at once until the top
    /// object resolves.
    pub(in crate::run::engine) fn cr61_passes(
        &mut self,
        verb: Verb,
        stack: usize,
    ) -> Result<(), Refusal> {
        if self.mutation != Mutation::ResolvesOnFirstPass
            || verb != Verb::Pass
            || stack == 0
            || self.stack_len() != stack
        {
            return Ok(());
        }
        for _ in 0..8 {
            let Some(d) = self.pending()? else {
                return Ok(());
            };
            if d.kind != DecisionKind::Priority || self.stack_len() != stack {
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
}
