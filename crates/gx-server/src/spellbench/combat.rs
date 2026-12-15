//! Exact sequential per-creature combat declaration codec for SpellBench v2
//! (`DeclareAttackers`, `DeclareBlockers`) backed by `gx_core::control::combat`.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md) (`§1`, `§4`, `§5`).

use gx_core::control::combat::{self, SlotSet};
use gx_core::control::{Ctx, Decision, DecisionKind as DK, GameStore, StepError as CoreErr};
use gx_core::legal::{Sink, arg_of, class, class_of};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

const EMPTY: SlotSet = [0; _];

/// One dense choice exposed for the currently focused creature in a combat group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CombatChoice {
    Skip(u16),
    Code { raw_idx: u16, code: u32 },
}

/// Result of rebuilding a [`CombatGroup`] against the current combat decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CombatStep {
    Focused,
    AutoDone(u16),
}

/// Active sequential combat declaration group state.
#[derive(Clone, Debug)]
pub(crate) struct CombatGroup {
    key: (u16, DK, u8),
    excluded: SlotSet,
    focus_slot: Option<u16>,
    choices: Vec<CombatChoice>,
}

pub(crate) const fn is_combat(kind: DK) -> bool {
    matches!(kind, DK::DeclareAttackers | DK::DeclareBlockers)
}

pub(crate) const fn skip_type(kind: DK) -> &'static str {
    match kind {
        DK::DeclareAttackers => "skip_attack",
        _ => "skip_block",
    }
}

impl CombatGroup {
    pub(crate) fn new(d: Decision) -> Self {
        Self {
            key: (d.frame, d.kind, d.answerer),
            excluded: EMPTY,
            focus_slot: None,
            choices: Vec::new(),
        }
    }

    pub(crate) fn choices(&self) -> &[CombatChoice] {
        &self.choices
    }

    pub(crate) fn len(&self) -> usize {
        self.choices.len()
    }

    pub(crate) fn skip(&mut self, slot: u16) {
        combat::set_slot(&mut self.excluded, slot);
    }

    /// Recomputes focused choices via `combat::options_excluding` and `combat::can_skip`.
    pub(crate) fn rebuild<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        d: Decision,
        raw: &[u32],
    ) -> Result<CombatStep, CoreErr> {
        let key = (d.frame, d.kind, d.answerer);
        if self.key != key {
            (self.key, self.excluded) = (key, EMPTY);
        }
        self.focus_slot = None;
        self.choices.clear();
        let f = cx.frame(d.frame).ok_or(CoreErr::OutOfRange)?;
        let mut buf = vec![0u32; raw.len()];
        let mut sink = Sink::all(&mut buf);
        let can_done = combat::options_excluding(cx, f, d.kind, &self.excluded, &mut sink)?;
        let n = sink.count() as usize;
        let opts = buf.get(..n).unwrap_or(&[]);
        self.focus_slot = opts
            .iter()
            .map(|&c| combat::split(arg_of(c)).0)
            .filter(|&s| !combat::has_slot(&self.excluded, s))
            .min();
        let Some(slot) = self.focus_slot else {
            let pos = can_done
                .then(|| raw.iter().position(|&c| class_of(c) == class::DONE))
                .flatten()
                .and_then(|i| u16::try_from(i).ok())
                .ok_or(CoreErr::OutOfRange)?;
            return Ok(CombatStep::AutoDone(pos));
        };
        if combat::can_skip(cx, f, d.kind, slot, &self.excluded)? {
            self.choices.push(CombatChoice::Skip(slot));
        }
        for &code in opts {
            if combat::split(arg_of(code)).0 == slot
                && let Some(raw_idx) = raw
                    .iter()
                    .position(|&r| r == code)
                    .and_then(|i| u16::try_from(i).ok())
            {
                self.choices.push(CombatChoice::Code { raw_idx, code });
            }
        }
        Ok(CombatStep::Focused)
    }
}
