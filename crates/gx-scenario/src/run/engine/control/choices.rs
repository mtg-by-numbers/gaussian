//! The decision verbs' reads of pending `Choose` frames (entry choices,
//! card names) and the bare-`DISCARD` hand choice, split from
//! [`super`] (docs/hld/16-scenarios.md, 04).

use super::super::verbs::{Answer, Kind};
use super::super::{Counts, Game, Layout, ScenarioTape, refused};
use crate::dsl::{Action, Arg};
use crate::run::Refusal;
use gx_core::control::{self as ctl, Ctx, FrameKind, StepError};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, class, class_of, code};
use gx_state::journal::Full;
use gx_state::store::d04_control_stack::FrameChoose;

/// Whether a `Verb::Choose` action uses a pick-list form: `choose list ...`,
/// `choose ordinals ...`, or a multi-handle/seat list `choose @h1 @h2 ...`.
pub(super) fn is_choose_list(args: &[Arg]) -> bool {
    match args {
        [Arg::Word(w), ..] if w == "list" || w == "ordinals" => true,
        a if a.len() >= 2 && a.iter().all(|x| matches!(x, Arg::Handle(_) | Arg::Seat(_))) => true,
        _ => false,
    }
}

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

    /// All legal action codes of the pending decision `dec`, in canonical order.
    fn legal_codes(&mut self, dec: &ctl::Decision) -> Result<Vec<u32>, Refusal> {
        if let Some(codes) = self.posed(dec) {
            return Ok(codes.to_vec());
        }
        let n = usize::from(dec.count);
        let mut out = vec![0u32; n];
        let mut len = 0usize;
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
            for i in 0..u32::from(dec.count) {
                if let Some(c) = legal::nth(&mut cx, posing, dec.kind, i)
                    && let Some(dst) = out.get_mut(len)
                {
                    *dst = c;
                    len += 1;
                }
            }
            Ok(())
        })?;
        out.truncate(len);
        Ok(out)
    }

    /// The `CHOOSE` code for the candidate of a pending `Replace` frame whose
    /// source is `slot` (CR 616.1).
    fn replacement_code(&mut self, dec: &ctl::Decision, slot: usize) -> Result<u32, Refusal> {
        let entry = self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
            super::entry_of_source(&mut cx, posing, slot)
        })?;
        entry
            .map(|i| code(class::CHOOSE, i as u32))
            .ok_or_else(|| refused("replacement source is not offered"))
    }

    /// `(min, max, picked)` when `dec`'s posing frame is `FrameKind::Choose`.
    fn choose_frame_bounds(&mut self, dec: &ctl::Decision) -> Option<(u8, u8, u8)> {
        let r = self.g.regions();
        let f = ctl::frame_at(r.frames, r.control.used, dec.frame)?;
        if f.kind != FrameKind::Choose {
            return None;
        }
        let at = usize::from(f.at);
        let byte = |off: usize| r.frames.get(at + off).copied().unwrap_or(0);
        Some((
            byte(core::mem::offset_of!(FrameChoose, min)),
            byte(core::mem::offset_of!(FrameChoose, max)),
            byte(core::mem::offset_of!(FrameChoose, picked)),
        ))
    }

    /// Resolves one item of a pick list (ordinal or target) to its `CHOOSE` code.
    fn resolve_list_item(
        &mut self,
        dec: &ctl::Decision,
        offered: &[u32],
        ordinals: bool,
        item: &Arg,
    ) -> Result<u32, Refusal> {
        if ordinals {
            let Arg::Int(n) = item else {
                return Err(refused(format!("choose ordinal {item:?}")));
            };
            let idx = usize::try_from(*n)
                .ok()
                .and_then(|v| v.checked_sub(1))
                .ok_or_else(|| refused(format!("choose ordinal {n} out of range")))?;
            return offered.get(idx).copied().ok_or_else(|| {
                refused(format!("choose ordinal {n} past {} offered", offered.len()))
            });
        }
        let c = match item {
            Arg::Seat(s) => code(class::CHOOSE, u32::from(s.0)),
            Arg::Handle(h) => {
                let slot = self
                    .live_slot(h)
                    .or_else(|| self.follow(h))
                    .ok_or_else(|| refused(format!("@{h} is gone")))?;
                match dec.topic {
                    ctl::Topic::Library => code(class::CHOOSE, slot as u32),
                    ctl::Topic::Replacement => self.replacement_code(dec, slot)?,
                    _ => code(class::CHOOSE, OBJECT_BASE + slot as u32),
                }
            }
            other => return Err(refused(format!("choose list item {other:?}"))),
        };
        if !offered.contains(&c) {
            return Err(refused(format!(
                "choose list item {item:?} is not legal at this decision"
            )));
        }
        Ok(c)
    }

    /// Resolves one pick-list `Verb::Choose` action into the sequence of
    /// single-pick answers (and trailing `DONE` when the frame stays open)
    /// that completes that single decision (CR 608.2d, 700.2). Never answers
    /// a yes/no or mana decision, and never spills into a second decision.
    pub(super) fn choose_list_answers(&mut self, a: &Action) -> Result<Vec<Answer>, Refusal> {
        let (ordinals, items) = match a.args.as_slice() {
            [Arg::Word(w), rest @ ..] if w == "list" => (false, rest),
            [Arg::Word(w), rest @ ..] if w == "ordinals" => (true, rest),
            rest => (false, rest),
        };
        let dec = self.pending()?.ok_or_else(|| refused("the game is over"))?;
        if dec.answerer != a.seat.0 {
            return Err(refused(format!(
                "p{} acts but p{} decides",
                a.seat.0 + 1,
                dec.answerer + 1
            )));
        }
        if dec.kind != ctl::DecisionKind::Choose
            || matches!(dec.topic, ctl::Topic::YesNo | ctl::Topic::Mana)
        {
            return Err(refused(format!(
                "choose list is not legal at this {:?}/{:?} decision",
                dec.kind, dec.topic
            )));
        }
        let legal = self.legal_codes(&dec)?;
        let done_legal = legal.contains(&code(class::DONE, 0));
        let offered: Vec<u32> = legal
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE)
            .collect();
        if items.is_empty() {
            return if done_legal {
                Ok(vec![Answer::done()])
            } else {
                Err(refused("empty choose list is not legal at this decision"))
            };
        }
        let need_done =
            check_list_count(self.choose_frame_bounds(&dec), items.len(), offered.len())?;
        let mut codes = Vec::with_capacity(items.len());
        for item in items {
            let c = self.resolve_list_item(&dec, &offered, ordinals, item)?;
            if codes.contains(&c) {
                return Err(refused(format!("duplicate choose list item {item:?}")));
            }
            codes.push(c);
        }
        let kind = if dec.topic == ctl::Topic::Target {
            Kind::Target
        } else {
            Kind::Verb
        };
        let mut out: Vec<Answer> = codes
            .into_iter()
            .map(|want| Answer {
                want,
                alt: None,
                kind,
            })
            .collect();
        if need_done {
            out.push(Answer::done());
        }
        Ok(out)
    }
}

/// Validates pick count `k` against frame bounds `(min, max, picked)` and
/// `offered`, returning whether a trailing `DONE` is needed to close the frame.
fn check_list_count(
    bounds: Option<(u8, u8, u8)>,
    k: usize,
    offered: usize,
) -> Result<bool, Refusal> {
    match bounds {
        Some((min, max, picked)) => {
            let rem_max = usize::from(max.saturating_sub(picked));
            let rem_min = usize::from(min.saturating_sub(picked));
            if k > rem_max {
                return Err(refused(format!(
                    "choose list has {k} picks, at most {rem_max} allowed"
                )));
            }
            let need = k < rem_max && k < offered;
            if need && k < rem_min {
                return Err(refused(format!(
                    "choose list has {k} picks, at least {rem_min} required"
                )));
            }
            Ok(need)
        }
        None if k > 1 => Err(refused(format!(
            "choose list of {k} is not legal at this decision"
        ))),
        None => Ok(false),
    }
}
