//! `gx-scenario::run::engine::pending`: what the pending `Choose` decision
//! is, for the corpus adapter (docs/compliance.md), which must translate a
//! fixture's answer to the engine's own numbering (CR 700.2a, 105.1, 702.136a).

use super::snapshot::{resolve_dest, resolve_obj, source_slot};
use super::{CoreEngine, Either, Game, Layout};
use crate::run::Refusal;
use gx_core::control::{self as ctl, FrameKind};
use gx_core::legal::class;

/// The shape of a pending `Choose` decision as the adapter sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingChoice {
    /// The decision's topic, as a name.
    pub topic: &'static str,
    /// The posing `Choose` frame's kind (the low nibble of `ckind`), if it is one.
    pub ckind: Option<u8>,
    /// The `CHOOSE` arguments the legal list offers, in canonical order.
    pub choices: Vec<u32>,
    /// Whether `DONE` is legal.
    pub done: bool,
    /// Whether the decision asks a mode (CR 700.2a): a modal spell's or a
    /// modal triggered ability's.
    pub mode: bool,
}

/// The `ckind` values the adapter tells apart.
pub mod ckind {
    /// An entry colour choice (CR 105.1, 614.12).
    pub const COLOUR: u8 = gx_core::control::choose::kind::COLOUR;
    /// A two-word entry choice, riot's among them (CR 702.136a).
    pub const WORD: u8 = gx_core::control::choose::kind::WORD;
    /// An option list (`ChooseOne`, CR 700.2a, 608.2d).
    pub const OPTION: u8 = gx_core::control::choose::kind::OPTION;
}

impl CoreEngine {
    /// The pending `Choose` decision's shape; `None` before a setup or when
    /// no `Choose` decision is pending.
    pub fn pending_choice(&mut self) -> Option<Result<PendingChoice, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => g.pending_choice().transpose(),
            Some(Either::N4(g)) => g.pending_choice().transpose(),
            Some(Either::N8(g)) => g.pending_choice().transpose(),
            None => None,
        }
    }
}

impl CoreEngine {
    /// Whether `handle` is the source of the pending `Choose` decision (the
    /// ability or spell that poses it); `None` before a setup.
    pub fn is_decision_source(&mut self, handle: &str) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.is_decision_source(handle)),
            Some(Either::N4(g)) => Some(g.is_decision_source(handle)),
            Some(Either::N8(g)) => Some(g.is_decision_source(handle)),
            None => None,
        }
    }
}

impl<G: Layout> Game<G> {
    fn is_decision_source(&mut self, handle: &str) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        let Some(slot) = self.live_slot(handle).or_else(|| self.follow(handle)) else {
            return Ok(false);
        };
        let r = self.g.regions();
        let obj = resolve_dest(r.frames, r.control.used, dec.frame)
            .and_then(|res| resolve_obj(r.frames, res));
        Ok(obj.is_some_and(|o| source_slot(r.slots, o) == Some(slot)))
    }

    fn pending_choice(&mut self) -> Result<Option<PendingChoice>, Refusal> {
        use gx_core::control::{DecisionKind, Topic};
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if dec.kind != DecisionKind::Choose {
            return Ok(None);
        }
        let ckind = {
            let r = self.g.regions();
            ctl::frame_at(r.frames, r.control.used, dec.frame)
                .filter(|f| f.kind == FrameKind::Choose)
                .and_then(|f| {
                    let off = core::mem::offset_of!(
                        gx_state::store::d04_control_stack::FrameChoose,
                        ckind
                    );
                    r.frames.get(usize::from(f.at) + off).copied()
                })
                .map(|c| c & 0x0f)
        };
        let mut choices = Vec::new();
        let mut done = false;
        for c in self.legal_codes(&dec)? {
            if gx_core::legal::class_of(c) == class::CHOOSE {
                choices.push(gx_core::legal::arg_of(c));
            } else if gx_core::legal::class_of(c) == class::DONE {
                done = true;
            }
        }
        let topic = match dec.topic {
            Topic::Plain => "plain",
            Topic::Mana => "mana",
            Topic::Target => "target",
            Topic::Announce => "announce",
            Topic::Hand => "hand",
            Topic::Permanent => "permanent",
            Topic::YesNo => "yesno",
            Topic::Replacement => "replacement",
            Topic::StateBased => "statebased",
            Topic::Library => "library",
        };
        // A modal trigger's mode is the `TriggerOrder` frame's announce stage
        // (CR 603.3c); a spell's is the cast frame's (CR 601.2b).
        let trigger = {
            let r = self.g.regions();
            ctl::frame_at(r.frames, r.control.used, dec.frame)
                .is_some_and(|f| f.kind == FrameKind::TriggerOrder)
        };
        let mode = (trigger && dec.topic == Topic::Announce)
            || matches!(
                gx_core::control::cast::asked(&mut *self.g, &self.prog, dec.frame),
                Some(gx_core::control::cast::Asked::Mode)
            );
        Ok(Some(PendingChoice {
            topic,
            ckind,
            choices,
            done,
            mode,
        }))
    }
}
