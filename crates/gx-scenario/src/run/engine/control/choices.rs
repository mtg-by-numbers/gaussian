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

/// The word part of a [`Game::trigger_place`] that stands for all its words.
pub(super) const ANY_WORD: u32 = 0xff;
/// `gx_core::control::trigger::targets::{BASE, DIVIDE_BASE}`: the frame pcs of
/// a trigger's targets.
const TARGET_PCS: core::ops::Range<u16> = 0x100..0x200;

/// Whether a `Verb::Choose` action uses a pick-list or ordered-list form:
/// `choose list ...`, `choose ordinals ...`, `choose ordered-list ...`,
/// `choose ordered-ordinals ...`, or a multi-handle/seat list `choose @h1 @h2 ...`.
pub(super) fn is_choose_list(args: &[Arg]) -> bool {
    match args {
        [Arg::Word(w), ..]
            if matches!(
                w.as_str(),
                "list"
                    | "word-list"
                    | "ordinals"
                    | "ordered-list"
                    | "ordered-ordinals"
                    | "ordered-next"
            ) =>
        {
            true
        }
        a if a.len() >= 2 && a.iter().all(|x| matches!(x, Arg::Handle(_) | Arg::Seat(_))) => true,
        _ => false,
    }
}

/// Whether a `Verb::Choose` action carries an `ordered` pick list.
pub(super) fn is_ordered_choose(args: &[Arg]) -> bool {
    matches!(
        args.first(),
        Some(Arg::Word(w)) if w == "ordered-list" || w == "ordered-ordinals" || w == "ordered-next"
    )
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

    /// The `CHOOSE` code of `w`, the name of a counter kind, when the open question is which kind
    /// of counter on an object or player (CR 122.1, 608.2d); `None` when it is another question.
    pub(in crate::run::engine) fn counter_kind_code(
        &mut self,
        w: &str,
    ) -> Result<Option<u32>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        let r = self.g.regions();
        if !ctl::choose::option::is_counter_kind(r.frames, r.control.used, dec.frame) {
            return Ok(None);
        }
        let id = self
            .counters
            .get(w)
            .ok_or_else(|| refused(format!("choose {w:?}: no counter kind of that name")))?;
        Ok(Some(code(class::CHOOSE, u32::from(*id))))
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
    pub(in crate::run::engine) fn legal_codes(
        &mut self,
        dec: &ctl::Decision,
    ) -> Result<Vec<u32>, Refusal> {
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
    pub(in crate::run::engine) fn replacement_code(
        &mut self,
        dec: &ctl::Decision,
        slot: usize,
    ) -> Result<u32, Refusal> {
        let entry = self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
            super::entry_of_source(&mut cx, posing, slot)
        })?;
        entry
            .map(|i| code(class::CHOOSE, i as u32))
            .ok_or_else(|| refused("replacement source is not offered"))
    }

    /// Tracks the library decisions of a scry or a surveil (CR 701.22a), so
    /// the answers of its ordering loop count from the top.
    pub(in crate::run::engine) fn note_library_pick(&mut self, dec: &ctl::Decision) {
        self.note_forced(dec); // `gx-ledger --forced-picks` (`pending::forced`)
        if dec.kind == ctl::DecisionKind::Choose && dec.topic != ctl::Topic::Library {
            self.log.scry_offered = None;
        } else if dec.kind == ctl::DecisionKind::Choose {
            self.note_any_number(dec);
        }
    }

    /// Remembers the cards of an any-number library choice over all of them
    /// (a scry's or a surveil's look), and forgets it at any other choice
    /// that is not its ordering loop.
    #[cold]
    #[inline(never)]
    fn note_any_number(&mut self, dec: &ctl::Decision) {
        let bounds = self.choose_frame_bounds(dec);
        let offered: Vec<u32> = self
            .legal_codes(dec)
            .unwrap_or_default()
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE)
            .collect();
        match bounds {
            Some((1, 1, 0)) => {}
            Some((0, max, 0)) if usize::from(max) == offered.len() => {
                self.log.scry_offered = Some(offered);
            }
            Some((0, _, picked)) if picked > 0 => {}
            _ => self.log.scry_offered = None,
        }
    }

    /// Whether the pending decision is the ordering loop of a scry or a
    /// surveil (CR 701.22a, 701.25a): its cards are the look's.
    pub(in crate::run::engine) fn scry_loop_pending(&mut self) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        let Some(looked) = self.log.scry_offered.clone() else {
            return Ok(false);
        };
        let offered = self.legal_codes(&dec)?;
        // A look that exiles cards is neither.
        let mut slots = looked.iter().map(|&c| (c & 0x00ff_ffff) as usize);
        if slots.any(|s| self.log.left_library(s) && !self.log.put_into_graveyard(s)) {
            return Ok(false);
        }
        Ok(offered
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE)
            .all(|c| looked.contains(&c)))
    }

    /// `(min, max, picked)` when `dec`'s posing frame is `FrameKind::Choose`.
    pub(in crate::run::engine) fn choose_frame_bounds(
        &mut self,
        dec: &ctl::Decision,
    ) -> Option<(u8, u8, u8)> {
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
                    .chosen_slot(h)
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

    /// Resolves an `ordered [i1, i2, ...]` answer at a `TriggerOrder` decision
    /// (CR 603.3b): one-based ordinals in bottom-to-top stack placement order.
    /// The last trigger is placed automatically by `TriggerOrder::run`.
    fn trigger_order_answers(
        &mut self,
        dec: &ctl::Decision,
        ordered: bool,
        ordinals: bool,
        items: &[Arg],
    ) -> Result<Vec<Answer>, Refusal> {
        if !ordered || !ordinals {
            return Err(refused("trigger order requires ordered ordinals"));
        }
        let offered: Vec<u32> = self
            .legal_codes(dec)?
            .into_iter()
            .filter(|&c| class_of(c) == class::ORDER)
            .collect();
        if offered.len() < 2 || items.len() != offered.len() {
            return Err(refused(format!(
                "trigger order has {} items, expected {}",
                items.len(),
                offered.len()
            )));
        }
        let mut codes = Vec::with_capacity(items.len());
        for item in items {
            let Arg::Int(n) = item else {
                return Err(refused(format!("trigger order ordinal {item:?}")));
            };
            let idx = usize::try_from(*n)
                .ok()
                .and_then(|v| v.checked_sub(1))
                .ok_or_else(|| refused(format!("trigger order ordinal {n} out of range")))?;
            let c = offered.get(idx).copied().ok_or_else(|| {
                refused(format!(
                    "trigger order ordinal {n} past {} offered",
                    offered.len()
                ))
            })?;
            if codes.contains(&c) {
                return Err(refused(format!("duplicate trigger order ordinal {n}")));
            }
            codes.push(c);
        }
        Ok(codes
            .into_iter()
            .take(offered.len() - 1)
            .map(|want| Answer {
                want,
                alt: None,
                kind: Kind::Verb,
            })
            .collect())
    }

    /// Resolves every item of a pick list to its unique `CHOOSE` code.
    fn resolve_unique_items(
        &mut self,
        dec: &ctl::Decision,
        offered: &[u32],
        ordinals: bool,
        items: &[Arg],
    ) -> Result<Vec<u32>, Refusal> {
        let mut codes = Vec::with_capacity(items.len());
        for item in items {
            let c = self.resolve_list_item(dec, offered, ordinals, item)?;
            if codes.contains(&c) {
                return Err(refused(format!("duplicate choose list item {item:?}")));
            }
            codes.push(c);
        }
        Ok(codes)
    }

    /// Resolves a multi-step ordering loop (`min = max = 1`, e.g. scry/surveil
    /// top ordering or library-placement ordering): requires a full permutation
    /// of `offered` and leaves the last card to be placed automatically.
    fn ordered_loop_answers(
        &mut self,
        dec: &ctl::Decision,
        offered: &[u32],
        ordinals: bool,
        items: &[Arg],
        kind: Kind,
    ) -> Result<Vec<Answer>, Refusal> {
        if items.len() != offered.len() {
            return Err(refused(format!(
                "ordered list has {} items, expected {}",
                items.len(),
                offered.len()
            )));
        }
        let codes = self.resolve_unique_items(dec, offered, ordinals, items)?;
        Ok(codes
            .into_iter()
            .take(offered.len() - 1)
            .map(|want| Answer {
                want,
                alt: None,
                kind,
            })
            .collect())
    }

    /// Where the target stage of a trigger being put on the stack stands: the
    /// ability's slot and the word of the target asked, or [`ANY_WORD`]
    /// (CR 603.3d, 601.2c). `None` at any other decision.
    pub(super) fn trigger_place(&mut self, dec: &ctl::Decision, any: bool) -> Option<u32> {
        let r = self.g.regions();
        let f = ctl::frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::TriggerOrder && TARGET_PCS.contains(&f.pc))?;
        let stack = gx_state::zone::stack(r.n);
        let slot = *gx_state::zone::segment(r.order, r.zones, r.index, stack).first()?;
        let word = if any {
            ANY_WORD
        } else {
            // A pick past the eight places belongs to the run word.
            let i = (f.pc - TARGET_PCS.start).min(8);
            let ability = r.slots.get(usize::from(slot))?.stack_ability;
            let mask = gx_view::derive::Program::up_to_targets(&self.prog, ability);
            (1..=i)
                .filter(|&j| j >= 8 || mask >> (8 + j) & 1 == 0)
                .count() as u32
        };
        Some(u32::from(slot) << 8 | word)
    }

    /// Whether the open pick is of "one of each": it ends once each is there, which can be before its most
    /// (CR 608.2d), and the engine says when.
    fn one_of_each(&mut self, dec: &ctl::Decision) -> bool {
        self.choose_byte(dec, true, core::mem::offset_of!(FrameChoose, ckind))
            .is_some_and(|k| k & 0x0f == ctl::choose::kind::SET)
    }

    /// Resolves one pick-list or ordered-list `Verb::Choose` action into the
    /// sequence of answers (and trailing `DONE` when the frame stays open)
    /// that completes that decision (CR 603.3b, 608.2d, 700.2, 701.22, 701.25).
    /// Also returns the library-slot `CHOOSE` codes when an ordered selection
    /// of 2+ cards may be followed by a library-ordering loop.
    pub(super) fn choose_list_answers(
        &mut self,
        a: &Action,
    ) -> Result<(Vec<Answer>, Option<Vec<u32>>), Refusal> {
        let (ordered, ordinals, items) = parse_list_args(&a.args);
        let dec = self.pending()?.ok_or_else(|| refused("the game is over"))?;
        if dec.answerer != a.seat.0 {
            return Err(refused(format!(
                "p{} acts but p{} decides",
                a.seat.0 + 1,
                dec.answerer + 1
            )));
        }
        if dec.kind == ctl::DecisionKind::TriggerOrder {
            let mut answers = self.trigger_order_answers(&dec, ordered, ordinals, items)?;
            // The next one alone: its targets come before the one after it.
            if matches!(a.args.first(), Some(Arg::Word(w)) if w == "ordered-next") {
                answers.truncate(1);
            }
            return Ok((answers, None));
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
                Ok((vec![Answer::done()], None))
            } else {
                Err(refused("empty choose list is not legal at this decision"))
            };
        }
        let bounds = self.choose_frame_bounds(&dec);
        let kind = if dec.topic == ctl::Topic::Target {
            Kind::Target
        } else {
            Kind::Verb
        };
        if ordered && bounds == Some((1, 1, 0)) && items.len() >= 2 {
            return Ok((
                self.ordered_loop_answers(&dec, &offered, ordinals, items, kind)?,
                None,
            ));
        }
        // A trigger's (or an ability's) target stage poses one decision per
        // target slot and carries no pick bounds (CR 603.3d, 601.2c): the
        // list answers each slot in turn, then closes an "up to" stage that
        // is still open once the picks run out.
        let sequential = bounds.is_none() && dec.topic == ctl::Topic::Target;
        let bounds = bounds.map(|(lo, hi, n)| (if self.one_of_each(&dec) { 0 } else { lo }, hi, n));
        let need_done = !sequential && check_list_count(bounds, items.len(), offered.len())?;
        let codes = self.resolve_unique_items(&dec, &offered, ordinals, items)?;
        let follow_bottom = ordered_library_follow(ordered, dec.topic, &codes);
        let mut out: Vec<Answer> = codes
            .into_iter()
            .map(|want| Answer {
                want,
                alt: None,
                kind,
            })
            .collect();
        if need_done {
            out.push(Answer::done_of_list());
        } else if sequential {
            // `word-list` leaves the next word of the same ability to the next
            // answer; the others leave the rest of its words unchosen.
            let one_word = matches!(a.args.first(), Some(Arg::Word(w)) if w == "word-list");
            out.push(Answer::done_if_open(self.trigger_place(&dec, !one_word)));
        }
        Ok((out, follow_bottom))
    }

    /// Whether the pending decision is a `min = max = 1` `Library` ordering
    /// prompt for `seat` whose offered codes are the exact set `codes`.
    fn matches_library_order(&mut self, seat: u8, codes: &[u32]) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        if dec.answerer != seat
            || dec.kind != ctl::DecisionKind::Choose
            || dec.topic != ctl::Topic::Library
            || self.choose_frame_bounds(&dec) != Some((1, 1, 0))
        {
            return Ok(false);
        }
        let offered: Vec<u32> = self
            .legal_codes(&dec)?
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE)
            .collect();
        Ok(offered.len() == codes.len() && codes.iter().all(|c| offered.contains(c)))
    }

    /// Feeds scry bottom-ordering picks in reverse of the fixture's
    /// bottom-to-top order (`scry.rs` expects highest-of-bottom first, placing
    /// the deepest card automatically; CR 701.22a).
    fn apply_scry_bottom(&mut self, a: &Action, bottom: &[u32]) -> Result<u32, Refusal> {
        let mut n = 0;
        for &want in bottom.iter().rev().take(bottom.len().saturating_sub(1)) {
            n += self.answer(
                a,
                Answer {
                    want,
                    alt: None,
                    kind: Kind::Verb,
                },
            )?;
        }
        Ok(n)
    }

    /// After an ordered `Library` selection of 2+ cards, either answers an
    /// immediate scry bottom-ordering loop or stashes the bottom order if
    /// scry posed top ordering first.
    pub(super) fn apply_or_stash_scry_bottom(
        &mut self,
        a: &Action,
        bottom: Vec<u32>,
    ) -> Result<u32, Refusal> {
        self.pending_scry_bottom = None;
        if self.matches_library_order(a.seat.0, &bottom)? {
            return self.apply_scry_bottom(a, &bottom);
        }
        if let Some(dec) = self.pending()?
            && dec.answerer == a.seat.0
            && dec.kind == ctl::DecisionKind::Choose
            && dec.topic == ctl::Topic::Library
            && self.choose_frame_bounds(&dec) == Some((1, 1, 0))
        {
            self.pending_scry_bottom = Some((a.seat.0, bottom));
        }
        Ok(0)
    }

    /// Completes any stashed scry bottom order once top ordering finishes.
    pub(super) fn drain_stashed_scry_bottom(&mut self, a: &Action) -> Result<u32, Refusal> {
        let Some((seat, bottom)) = self.pending_scry_bottom.take() else {
            return Ok(0);
        };
        if seat == a.seat.0 && self.matches_library_order(seat, &bottom)? {
            return self.apply_scry_bottom(a, &bottom);
        }
        Ok(0)
    }
}

/// Splits a pick-list `Verb::Choose` argument slice into `(ordered, ordinals, items)`.
fn parse_list_args(args: &[Arg]) -> (bool, bool, &[Arg]) {
    match args {
        [Arg::Word(w), rest @ ..] if w == "list" || w == "word-list" => (false, false, rest),
        [Arg::Word(w), rest @ ..] if w == "ordinals" => (false, true, rest),
        [Arg::Word(w), rest @ ..] if w == "ordered-list" => (true, false, rest),
        [Arg::Word(w), rest @ ..] if w == "ordered-ordinals" || w == "ordered-next" => {
            (true, true, rest)
        }
        rest => (false, false, rest),
    }
}

/// Converts selected `CHOOSE` codes into library-slot `CHOOSE` codes when an
/// ordered selection of 2+ cards may be followed by a library-ordering loop.
fn ordered_library_follow(ordered: bool, topic: ctl::Topic, codes: &[u32]) -> Option<Vec<u32>> {
    let eligible = ordered
        && matches!(
            topic,
            ctl::Topic::Library | ctl::Topic::Permanent | ctl::Topic::Hand
        )
        && codes.len() >= 2;
    eligible.then(|| {
        codes
            .iter()
            .map(|&c| {
                let op = c & 0x00ff_ffff;
                let slot = if topic == ctl::Topic::Library {
                    op
                } else {
                    op.saturating_sub(OBJECT_BASE)
                };
                code(class::CHOOSE, slot)
            })
            .collect()
    })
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

#[cfg(test)]
mod tests;
