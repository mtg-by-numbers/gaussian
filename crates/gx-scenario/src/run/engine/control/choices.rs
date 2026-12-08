//! The decision verbs' reads of pending `Choose` frames (entry choices,
//! card names) and the bare-`DISCARD` hand choice, split from
//! [`super`] (docs/hld/16-scenarios.md, 04).

use super::super::{Counts, Game, Layout, ScenarioTape, refused};
use crate::run::Refusal;
use gx_core::control::{self as ctl, Ctx, FrameKind, StepError};
use gx_core::legal::{class, code};
use gx_state::journal::Full;

impl<G: Layout> Game<G> {
    /// The pending decision when it is a `Choose` frame of an entry-choice
    /// kind (`kind::TYPE`, `kind::COLOUR`), else `None` (CR 614.1c, 614.12).
    pub(in crate::run::engine) fn entry_choice_pending(&mut self) -> Result<Option<u8>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if dec.kind != ctl::DecisionKind::Choose {
            return Ok(None);
        }
        let r = self.g.regions();
        let Some(f) = ctl::frame_at(r.frames, r.control.used, dec.frame) else {
            return Ok(None);
        };
        if f.kind != FrameKind::Choose {
            return Ok(None);
        }
        let ckind_off =
            core::mem::offset_of!(gx_state::store::d04_control_stack::FrameChoose, ckind);
        let ck = r.frames.get(usize::from(f.at) + ckind_off).copied();
        Ok(ck
            .filter(|&c| {
                matches!(
                    c & 0x0f,
                    ctl::choose::kind::TYPE | ctl::choose::kind::COLOUR | ctl::choose::kind::WORD
                )
            })
            .map(|c| c & 0x0f))
    }

    /// The `CHOOSE` code of the word `w` in the pending entry choice: a
    /// subtype id (CR 205.3m) or a colour index (CR 105.1).
    pub(super) fn entry_choice_code(&mut self, w: &str) -> Result<u32, Refusal> {
        match self.entry_choice_pending()? {
            Some(ctl::choose::kind::COLOUR) => {
                let i = gx_core::chosen::colour::index(w)
                    .ok_or_else(|| refused(format!("choose {w:?}: W, U, B, R or G")))?;
                Ok(code(class::CHOOSE, u32::from(i)))
            }
            Some(_) => {
                let id = self
                    .prog
                    .subtype_id(w)
                    .ok_or_else(|| refused(format!("choose {w:?}: no def names that subtype")))?;
                Ok(code(class::CHOOSE, u32::from(id)))
            }
            None => Err(refused(format!("choose {w:?}: no entry choice is pending"))),
        }
    }

    /// The pending decision when it is a `Choose` frame of `kind::NAME`, else `None`.
    pub(in crate::run::engine) fn name_choice_pending(
        &mut self,
    ) -> Result<Option<ctl::Decision>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if dec.kind != ctl::DecisionKind::Choose {
            return Ok(None);
        }
        let r = self.g.regions();
        let Some(f) = ctl::frame_at(r.frames, r.control.used, dec.frame) else {
            return Ok(None);
        };
        if f.kind != FrameKind::Choose {
            return Ok(None);
        }
        let ckind_off =
            core::mem::offset_of!(gx_state::store::d04_control_stack::FrameChoose, ckind);
        let is_name = r
            .frames
            .get(usize::from(f.at) + ckind_off)
            .is_some_and(|&c| c & 0x0f == ctl::choose::kind::NAME);
        Ok(is_name.then_some(dec))
    }

    /// The `CHOOSE` operand index for choosing card-name `id` in the pending
    /// `kind::NAME` decision: its shortlist index (`0..S`) if present in the
    /// game, else its universe index (`S + id - 1`) when `1 <= id <= Program::name_count()`.
    pub(super) fn name_choice_index(&self, id: u32) -> Option<u32> {
        let shortlist = gx_view::ce::part::Program::choosable_names(&self.prog);
        if let Some(idx) = shortlist.iter().position(|&x| x == id) {
            return Some(idx as u32);
        }
        let u = gx_view::ce::part::Program::name_count(&self.prog);
        (id >= 1 && id <= u).then(|| shortlist.len() as u32 + id - 1)
    }

    /// Whether the pending `kind::NAME` decision offers the card named `name`.
    pub(in crate::run::engine) fn name_choice_offered(
        &mut self,
        name: &str,
    ) -> Result<bool, Refusal> {
        if self.name_choice_pending()?.is_none() {
            return Ok(false);
        }
        let Some(id) = self.prog.name_id(name) else {
            return Ok(false);
        };
        let Some(idx) = self.name_choice_index(id) else {
            return Ok(false);
        };
        self.listed(code(class::CHOOSE, idx))
    }

    /// Pushes a `HAND` `Choose` frame for a bare `DISCARD` op that suspended
    /// on a choice (CR 701.9b): enters the turn first if no frame is live yet
    /// so the `Step` frame receives the discarded cards as one batch.
    pub(in crate::run::engine) fn push_hand_choose(
        &mut self,
        seat: u8,
        min: u8,
        max: u8,
        reg: u8,
    ) -> Result<(), Refusal> {
        if self.g.regions().control.depth == 0 {
            let cursor = self.g.regions().turn_plan.cursor;
            self.control(|g, d, log, env| {
                let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                ctl::turn::enter(&mut cx, cursor)
            })?;
        }
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let mut dest = None;
            let mut cur = cx.top();
            while let Some(f) = cur {
                if f.kind == FrameKind::Step {
                    dest = Some(f.at);
                    break;
                }
                cur = if f.below == gx_state::event::emit::frame::NONE_BELOW {
                    None
                } else {
                    cx.frame(f.below)
                };
            }
            let dest = dest.ok_or(StepError::BadSetup)?;
            let spec = ctl::choose::Spec {
                kind: ctl::choose::kind::HAND,
                seat,
                min,
                max,
                apnap: reg != 0,
                dest,
                reg,
            };
            ctl::choose::push(&mut cx, &spec).map(|_| ())
        })
    }
}
