//! `gx-scenario::run::engine::verbs::cast_costs`: casting a spell with
//! explicit cost choices (`sacrifice`, `discard`, `exile`, `cost-mana`;
//! CR 601.2b, 601.2h, 702.66a; docs/hld/16-scenarios.md).

use super::{Answer, CostWay, Kind};
use crate::dsl::{Action, Arg};
use crate::run::Refusal;
use crate::run::engine::{CoreEngine, Either, Game, Layout, refused};
use gx_core::control::choose::several;
use gx_core::control::{DecisionKind, FrameKind, FrameRef, Topic, activate, cast, frame_at, spend};
use gx_core::legal::{class, code};
use gx_prog::casting::{self, flag as cflag};
use gx_prog::spell::{Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{facet, verify};
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_view::derive::Program;

const OBJ: usize = core::mem::offset_of!(CastFrame, obj);
const FLAGS: usize = core::mem::offset_of!(CastFrame, flags);
const CURSOR: usize = core::mem::offset_of!(CastFrame, cursor);
const ADDL_AT: usize = core::mem::offset_of!(CastFrame, plan) + 18;
const SEAT_FLAGS: usize = core::mem::offset_of!(SeatHeader, flags);
/// `gx_core::control::cast::origin::RETRACE` (CR 702.81a).
const RETRACE_CAST_AS: u8 = 21;
/// `gx_core::control::cast::origin::JUMP_START` (CR 702.133a).
const JUMP_START_CAST_AS: u8 = 24;
/// `gx_core::control::cast::origin::escape::CAST_AS` (CR 702.138a).
const ESCAPE_CAST_AS: u8 = 25;
type CostPick<'a> = (&'a str, u32);
type PendingCast = (u16, u8, u8, u8, u16);

/// Whether an object that a cast names as `kind` pays a part of kind `leg`.
fn pays(kind: &str, leg: u8) -> bool {
    match kind {
        "sacrifice" => matches!(leg, leg::SACRIFICE | spell_legs::BEHOLD | leg::TAP_UNTAPPED),
        "discard" => leg == leg::DISCARD,
        "exile" => matches!(gx_prog::part::of(leg).to, gx_prog::part::To::Exile),
        _ => false,
    }
}

/// The frame at `at`, or the cast or activation it pays when it is the pick list of one of its
/// cost parts, which lies over it (CR 601.2h).
pub(super) fn paying(frames: &[u8], used: u16, at: u16) -> Option<FrameRef> {
    let f = frame_at(frames, used, at)?;
    let paid = several::paid_by(frames, used, f).or_else(|| cast_by_power(frames, used, f));
    paid.or(Some(f))
}

/// The cast one part of whose cost taps the creatures picked in the list `f` for their total power
/// (CR 702.194a).
fn cast_by_power(frames: &[u8], used: u16, f: FrameRef) -> Option<FrameRef> {
    let dest = usize::from(f.at) + core::mem::offset_of!(FrameChoose, dest);
    let dest = [*frames.get(dest)?, *frames.get(dest + 1)?];
    (f.kind == FrameKind::Choose)
        .then(|| frame_at(frames, used, u16::from_le_bytes(dest)))
        .flatten()
        .filter(|c| c.kind == FrameKind::Cast && c.pc == cast::stage::COSTS)
}

/// Whether `a` carries any `sacrifice`, `discard`, `exile` or `cost-mana` arg.
pub(in crate::run::engine) fn has_costs(a: &Action) -> bool {
    a.args.get(1..).unwrap_or(&[]).iter().any(|x| {
        matches!(x, Arg::Word(w) if matches!(w.as_str(), "sacrifice" | "discard" | "exile" | "cost-mana"))
    })
}

/// Strips explicit self-cost arguments that `gx-core` pays automatically.
pub(super) fn strip_self_costs(legs: &[Leg], source: u32, costs: &mut Vec<(&str, u32)>) {
    for l in legs {
        let want = match l.kind {
            leg::SACRIFICE_SELF => "sacrifice",
            spell_legs::MOVE_SELF_EXILE => "exile",
            spell_legs::MOVE_SELF | spell_legs::MOVE_SELF_BOTTOM => "move",
            _ => continue,
        };
        if let Some(pos) = costs.iter().position(|&(k, s)| k == want && s == source) {
            costs.remove(pos);
        }
    }
}

impl CoreEngine {
    /// Whether the pending decision is a `Cast` or `Activate` cost stage.
    pub fn cost_stage_pending(&mut self) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.cast_stage_open(true)),
            Some(Either::N4(g)) => Some(g.cast_stage_open(true)),
            Some(Either::N8(g)) => Some(g.cast_stage_open(true)),
            None => None,
        }
    }
}

impl CoreEngine {
    /// `(cast_open, activate_closable)`: whether a `Cast` frame waits at its
    /// announce or target stage, and whether an `Activate` frame waits at its
    /// target stage with `DONE` listed (CR 601.2b, 601.2c, 602.2b).
    pub fn open_stage(&mut self) -> Option<Result<(bool, bool), Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.open_stage()),
            Some(Either::N4(g)) => Some(g.open_stage()),
            Some(Either::N8(g)) => Some(g.open_stage()),
            None => None,
        }
    }

    /// How many target slots the spell of the cast of `handle` has, across its
    /// modes (CR 115.1a, 601.2c); `None` when it has no spell or before a setup.
    pub fn spell_target_slots(&mut self, handle: &str) -> Option<usize> {
        match &mut self.game {
            Some(Either::N2(g)) => g.spell_target_slots(handle),
            Some(Either::N4(g)) => g.spell_target_slots(handle),
            Some(Either::N8(g)) => g.spell_target_slots(handle),
            None => None,
        }
    }
}

impl CoreEngine {
    /// The word of the open target place of a cast: a run of places an "up to"
    /// group continues is one word, so a word ends where the next place starts
    /// another (CR 601.2c). `None` outside a cast's target stage.
    pub fn target_word(&mut self) -> Option<Result<Option<usize>, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.target_word()),
            Some(Either::N4(g)) => Some(g.target_word()),
            Some(Either::N8(g)) => Some(g.target_word()),
            None => None,
        }
    }
}

impl<G: Layout> Game<G> {
    fn target_word(&mut self) -> Result<Option<usize>, Refusal> {
        let Some(dec) = self.pending()?.filter(|d| d.kind == DecisionKind::Choose) else {
            return Ok(None);
        };
        let r = self.g.regions();
        let Some(f) = frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::Cast && f.pc == cast::stage::TARGETS)
        else {
            return Ok(None);
        };
        let at = usize::from(f.at);
        let (Some(ob), Some(&cur)) = (
            r.frames.get(at + OBJ..at + OBJ + 4),
            r.frames.get(at + CURSOR),
        ) else {
            return Ok(None);
        };
        let o = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
        let Some(s) = r.slots.get(usize::from(o.slot)) else {
            return Ok(None);
        };
        let (card, face) = (s.card, s.face);
        let Some(sp) = self.prog.spell(card, face) else {
            return Ok(None);
        };
        let mask = self.prog.up_to_targets(sp.routine);
        let starts = (0..=usize::from(cur)).filter(|&i| i >= 8 || mask >> (8 + i) & 1 == 0);
        Ok(Some(starts.count().saturating_sub(1)))
    }

    fn open_stage(&mut self) -> Result<(bool, bool), Refusal> {
        // A hybrid or Phyrexian symbol still to announce is the adapter's to answer
        // (CR 107.4e), not a spell left incomplete.
        let symbols = match self.pending_cast_info(cast::stage::ANNOUNCE)? {
            Some((card, face, _, _, _)) => !self.prog.flex_pips(card, face).is_empty(),
            None => false,
        };
        let cast = !symbols
            && matches!(
                self.pending_kind()?,
                Some((
                    FrameKind::Cast,
                    cast::stage::ANNOUNCE | cast::stage::TARGETS
                ))
            );
        let targets = self.pending_kind()? == Some((FrameKind::Activate, activate::stage::TARGETS));
        Ok((cast, targets && self.listed(code(class::DONE, 0))?))
    }

    fn spell_target_slots(&mut self, handle: &str) -> Option<usize> {
        use gx_view::ce::part::Program as _;
        let slot = self.slot_of_card(handle).ok()?;
        let s = self.g.regions().slots.get(slot as usize).copied()?;
        self.prog.spell(s.card, s.face).map(|sp| sp.targets.len())
    }

    fn cost_args<'a>(&mut self, a: &'a Action) -> Result<(Vec<CostPick<'a>>, bool), Refusal> {
        let (mut costs, mut cost_mana) = (Vec::new(), false);
        let mut it = a.args.get(1..).unwrap_or(&[]).iter();
        while let Some(arg) = it.next() {
            let Arg::Word(w) = arg else { continue };
            match w.as_str() {
                k @ ("sacrifice" | "discard" | "exile") => match it.next() {
                    Some(Arg::Handle(h)) => costs.push((k, self.slot_of(h)? + 16)),
                    _ => return Err(refused("cost names an object @h")),
                },
                "cost-mana" => cost_mana = true,
                _ => {}
            }
        }
        Ok((costs, cost_mana))
    }

    /// Drives `Verb::Cast` with explicit cost choices (`flag::CHOICE` announce,
    /// pre-/post-mana `stage::COSTS`, and `delve`).
    pub(in crate::run::engine) fn cast_with_costs(&mut self, a: &Action) -> Result<u32, Refusal> {
        let answers = self.cast_answers(a)?;
        let (costs, cost_mana) = self.cost_args(a)?;
        let pause = self.pause_delve_autopay(a, &costs);
        let res = self.drive_cast_costs(a, &answers, (&costs, cost_mana, pause));
        if pause {
            self.set_autopay(true);
        }
        res
    }

    /// What is paid comes after the targets: "one or two target creatures" is closed with one (CR 601.2c).
    fn close_targets(&mut self, a: &Action) -> Result<u32, Refusal> {
        let open = self.pending()?.is_some_and(|d| d.topic == Topic::Target)
            && self.listed(code(class::DONE, 0))?;
        if open {
            self.answer(a, Answer::done())
        } else {
            Ok(0)
        }
    }

    fn drive_cast_costs(
        &mut self,
        a: &Action,
        answers: &[Answer],
        (costs, cost_mana, paused): (&[CostPick<'_>], bool, bool),
    ) -> Result<u32, Refusal> {
        let (verb, rest) = answers.split_first().ok_or_else(|| refused("cast @h"))?;
        let split = rest
            .iter()
            .position(|x| x.kind == Kind::Pay)
            .unwrap_or(rest.len());
        let mut n = self.answer(a, *verb)?;
        if self.cast_choice_pending()? {
            let named = costs.first().map(|(k, _)| *k);
            if (named.is_some() || cost_mana)
                && let Some(CostWay { way: Some(v), .. }) = self.cost_way(named)?
            {
                n += self.answer(a, Answer::of(Kind::Announce, code(class::CHOOSE, v)))?;
            }
        }
        for &ans in &rest[..split] {
            n += self.answer(a, ans)?;
        }
        let mut paid = costs.is_empty();
        if !paid {
            n += self.close_targets(a)?;
        }
        if !paid && self.cast_cost_leg_pending()?.is_some() {
            n += self.pay_cast_costs(a, costs)?;
            paid = true;
        }
        for &ans in &rest[split..] {
            n += self.answer(a, ans)?;
        }
        if !paid
            && costs.iter().all(|(k, _)| *k == "exile")
            && self.pending()?.is_some_and(|d| d.topic == Topic::Mana)
            && self.listed(code(class::CHOOSE, cast::delve::OPEN))?
        {
            n += self.pay_delve_costs(a, costs)?;
            paid = true;
        }
        if paused {
            self.set_autopay(true);
        }
        let hold_mana = a
            .args
            .iter()
            .any(|x| matches!(x, Arg::Word(w) if w == "hold-mana"));
        if !hold_mana && self.window_open()? {
            n += self.answer(a, Answer::done())?;
            n += self.spend_as_the_engine(a.seat.0)?;
        } else if paused
            && !hold_mana
            && self
                .pending()?
                .is_some_and(|d| d.topic == Topic::Mana && d.answerer == a.seat.0)
        {
            self.pay_window_auto(a.seat.0)?;
        }
        if !paid {
            // A line that names the cost says nothing about the mana, which is asked first.
            n += self.spend_as_the_engine(a.seat.0)?;
            n += self.pay_cast_costs(a, costs)?;
        }
        if !costs.is_empty() && !hold_mana && self.cast_stage_open(false)? {
            return Err(refused("cast cost payment incomplete"));
        }
        Ok(n)
    }

    /// Whether an activation's mana window is open, on top or under the mana
    /// abilities used in it.
    pub(in crate::run::engine) fn activation_window(&mut self) -> bool {
        let r = self.g.regions();
        let mut at = frame_at(r.frames, r.control.used, r.control.top);
        while let Some(f) = at {
            if f.kind == FrameKind::Activate && f.pc == activate::stage::MANA {
                return true;
            }
            at = frame_at(r.frames, r.control.used, f.below);
        }
        false
    }

    /// Pays an activation whose mana window this action opened (`before`: it was
    /// open already) while the pool pays it, unless the action says `hold-mana` or `pay`:
    /// the pool as set up is what a scenario pays with (CR 601.2h, 602.2b), as
    /// `finish_cast_window` does for a cast.
    pub(in crate::run::engine) fn pay_activation(
        &mut self,
        a: &Action,
        before: bool,
    ) -> Result<u32, Refusal> {
        // An action that names its payment (`pay @m`) says when it is done too.
        let hold = |x: &Arg| matches!(x, Arg::Word(w) if w == "hold-mana" || w == "pay");
        if before
            || !matches!(
                a.verb,
                crate::dsl::Verb::Activate | crate::dsl::Verb::Choose
            )
            || a.args.iter().any(hold)
            || !self.activation_window()
            || !self.window_open()?
        {
            return Ok(0);
        }
        let n = self.answer(a, Answer::done())?;
        Ok(n + self.spend_as_the_engine(a.seat.0)?)
    }

    /// Whether the pending decision asks which mana of the pool pays a cost (CR 118.3a).
    pub(in crate::run::engine) fn spend_asked(&mut self) -> Result<bool, Refusal> {
        // The top frame first, which reads only: `pending` runs the engine on, and nothing but
        // the play in progress happens while a cast or an activation is on top.
        let top = |g: &mut Self| {
            let r = g.g.regions();
            frame_at(r.frames, r.control.used, r.control.top)
        };
        let pays = |k| {
            matches!(
                k,
                FrameKind::Cast
                    | FrameKind::Activate
                    | FrameKind::DeclareAttackers
                    | FrameKind::DeclareBlockers
            )
        };
        if !top(self).is_some_and(|f| pays(f.kind)) || self.pending()?.is_none() {
            return Ok(false);
        }
        Ok(top(self).is_some_and(|f| spend::poses(f.kind, f.pc)))
    }

    /// Answers that question with the engine's own pick, after a payment the runner finished
    /// itself: a scenario that wants another one says `hold-mana` and pays by hand.
    pub(in crate::run::engine) fn spend_as_the_engine(&mut self, seat: u8) -> Result<u32, Refusal> {
        if !self.spend_asked()? {
            return Ok(0);
        }
        let r = self.g.regions();
        let cast = frame_at(r.frames, r.control.used, r.control.top)
            .is_some_and(|f| f.kind == FrameKind::Cast);
        let before = self.pool_cells(usize::from(seat));
        self.send(seat, code(class::CHOOSE, 0), Kind::Pay)?;
        if cast {
            self.refund(seat, &before);
        }
        Ok(1)
    }

    fn pause_delve_autopay(&mut self, a: &Action, costs: &[CostPick<'_>]) -> bool {
        let Some(slot) = a.args.first().and_then(|x| match x {
            Arg::Handle(h) => self.slot_of_card(h).ok(),
            _ => None,
        }) else {
            return false;
        };
        let r = self.g.regions();
        let on = r.header.seat_fields.get(SEAT_FLAGS).copied().unwrap_or(0) & verify::AUTOPAY != 0;
        let delve = r
            .slots
            .get(slot as usize)
            .is_some_and(|s| self.prog.casting(s.card, s.face).iter().any(|c| c.delve()));
        let pause = on && delve && costs.iter().any(|(k, _)| *k == "exile");
        if pause {
            self.set_autopay(false);
        }
        pause
    }

    pub(in crate::run::engine) fn autopay(&mut self) -> bool {
        self.g
            .regions()
            .header
            .seat_fields
            .get(SEAT_FLAGS)
            .is_some_and(|&b| b & verify::AUTOPAY != 0)
    }

    pub(in crate::run::engine) fn set_autopay(&mut self, on: bool) {
        if let Some(b) = self.g.regions().header.seat_fields.get_mut(SEAT_FLAGS) {
            *b = if on {
                *b | verify::AUTOPAY
            } else {
                *b & !verify::AUTOPAY
            };
        }
        self.touched(None, None, facet::TURN | facet::CONTROL);
    }

    fn pending_cast_info(&mut self, pc: u16) -> Result<Option<PendingCast>, Refusal> {
        let Some(dec) = self.pending()?.filter(|d| d.kind == DecisionKind::Choose) else {
            return Ok(None);
        };
        let r = self.g.regions();
        let f = paying(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::Cast && f.pc == pc);
        Ok(f.and_then(|f| {
            let at = usize::from(f.at);
            let ob = r.frames.get(at + OBJ..at + OBJ + 4)?;
            let ab = r.frames.get(at + ADDL_AT..at + ADDL_AT + 2)?;
            let o = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
            let s = r.slots.get(usize::from(o.slot))?;
            Some((
                s.card,
                s.face,
                s.cast_as,
                *r.frames.get(at + FLAGS)?,
                u16::from_le_bytes([ab[0], ab[1]]),
            ))
        }))
    }

    pub(in crate::run::engine) fn cast_choice_pending(&mut self) -> Result<bool, Refusal> {
        let Some((card, face, _, fl, addl)) = self.pending_cast_info(cast::stage::ANNOUNCE)? else {
            return Ok(false);
        };
        let recs = self.prog.casting(card, face);
        let alt = fl & (cast::flag::FREE | cast::flag::ALT_ASKED) == 0
            && recs.iter().any(|c| c.alternative());
        let said = cast::way_of(addl) != cast::UNSAID;
        Ok(!said && !alt && cast::nth_way(recs, 0).is_some())
    }

    /// Of the cost choice that the cast asks for, the way that the object named as `kind` pays, or with none
    /// named the first that takes no object; and whether every choice record is a reduction paid yes or no
    /// or for a count rather than one of several ways (CR 118.8b, 601.2f).
    pub(in crate::run::engine) fn cost_way(
        &mut self,
        kind: Option<&str>,
    ) -> Result<Option<CostWay>, Refusal> {
        let Some((card, face, ..)) = self.pending_cast_info(cast::stage::ANNOUNCE)? else {
            return Ok(None);
        };
        let recs = self.prog.casting(card, face);
        let special = recs.iter().all(|c| !c.choice() || c.cheaper());
        let mut legs = recs.iter().filter(|c| c.choice()).map(|c| c.alt);
        let way = match kind {
            Some(k) => legs.position(|l| pays(k, l.kind)),
            None => legs.position(|l| !l.part().picked()),
        };
        Ok(Some(CostWay {
            way: way.map(|w| w as u32),
            special,
        }))
    }

    fn cast_cost_leg_pending(&mut self) -> Result<Option<u8>, Refusal> {
        let Some((card, face, cast_as, fl, addl)) = self.pending_cast_info(cast::stage::COSTS)?
        else {
            return Ok(None);
        };
        if cast_as == RETRACE_CAST_AS || cast_as == JUMP_START_CAST_AS {
            return Ok(Some(leg::DISCARD));
        }
        // CR 702.138a, 601.3: an escape cast exiles other cards of its graveyard.
        if cast_as == ESCAPE_CAST_AS {
            return Ok(Some(spell_legs::EXILE_FROM_GRAVEYARD));
        }
        let recs = self.prog.casting(card, face);
        if fl & cast::flag::ALT != 0 {
            return Ok(recs
                .iter()
                .find(|c| c.alternative() && c.alt.kind == leg::TAP_UNTAPPED)
                .map(|c| c.alt.kind));
        }
        let kick = recs
            .iter()
            .filter(|c| c.kicker())
            .take(2)
            .enumerate()
            .find(|(i, c)| addl & casting::kick::bit(*i) != 0 && c.alt.kind == leg::SACRIFICE);
        let add = recs
            .iter()
            .filter(|c| c.flags & cflag::ADDITIONAL != 0)
            .copied()
            .chain(cast::nth_way(recs, cast::way_of(addl)))
            .find(|c| c.alt.kind != 0);
        // What asks here and is no part of the card's own is an escape it was given (CR 113.10, 702.138a).
        let given = spell_legs::EXILE_FROM_GRAVEYARD;
        Ok(kick
            .map(|(_, c)| *c)
            .or(add)
            .map_or(Some(given), |c| Some(c.alt.kind)))
    }

    fn pay_cast_costs(&mut self, a: &Action, costs: &[CostPick<'_>]) -> Result<u32, Refusal> {
        let mut n = 0;
        for &(kind, obj) in costs {
            let Some(lk) = self.cast_cost_leg_pending()? else {
                return Err(refused("cast has no pending cost choice"));
            };
            if !pays(kind, lk) {
                return Err(refused(format!(
                    "cast cost {kind} does not match pending leg"
                )));
            }
            n += self.answer(a, Answer::of(Kind::Cost, code(class::CHOOSE, obj)))?;
        }
        Ok(n)
    }

    fn pay_delve_costs(&mut self, a: &Action, costs: &[CostPick<'_>]) -> Result<u32, Refusal> {
        let open = code(class::CHOOSE, cast::delve::OPEN);
        let mut n = self.answer(a, Answer::of(Kind::Cost, open))?;
        for &(_, obj) in costs {
            n += self.answer(a, Answer::of(Kind::Cost, code(class::CHOOSE, obj)))?;
        }
        if matches!(self.pending_kind()?, Some((FrameKind::Choose, _)))
            && self.listed(code(class::DONE, 0))?
        {
            n += self.answer(a, Answer::done())?;
        }
        Ok(n)
    }

    pub(in crate::run::engine) fn pending_kind(
        &mut self,
    ) -> Result<Option<(FrameKind, u16)>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        let r = self.g.regions();
        Ok(frame_at(r.frames, r.control.used, dec.frame).map(|f| (f.kind, f.pc)))
    }

    pub(in crate::run::engine) fn cast_stage_open(
        &mut self,
        costs_only: bool,
    ) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        let r = self.g.regions();
        let Some(f) = paying(r.frames, r.control.used, dec.frame) else {
            return Ok(false);
        };
        Ok(match (f.kind, f.pc) {
            (FrameKind::Cast, cast::stage::COSTS) => true,
            (FrameKind::Activate, activate::stage::COSTS) => costs_only,
            // CR 702.122a, 702.171a: a crew or saddle pick list is a `Choose`
            // frame over an `Activate` frame in its cost stage.
            (FrameKind::Choose, _) => {
                costs_only && activate::progress(r.frames, r.control.used, f).is_some()
            }
            (FrameKind::Cast, cast::stage::MANA) => !costs_only,
            _ => false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exile_cost_leg_matches_any_exile_part() {
        assert!(pays("exile", spell_legs::EXILE_FROM_GRAVEYARD));
        assert!(pays("exile", spell_legs::EXILE_GY_X));
        assert!(pays("exile", spell_legs::EXILE_FROM_HAND));
        assert!(pays("exile", spell_legs::CRAFT_EXILE));
        assert!(!pays("exile", leg::SACRIFICE));
        assert!(!pays("exile", leg::DISCARD));
    }
}
