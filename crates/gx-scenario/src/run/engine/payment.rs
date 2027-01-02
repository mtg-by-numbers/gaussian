//! `gx-scenario::run::engine::payment`: payment queries and window-close
//! answers on [`CoreEngine`] (CR 118.12, 601.2g, 601.2h).

mod convoke;
mod copy;
mod one_of;
mod ordered;

pub use one_of::OneOfAsk;

use super::verbs::{Answer, Kind};
use super::{Counts, Full, Game, Layout, ScenarioTape, not_impl, refused};
use crate::dsl::{Action, Seat, Verb};
use crate::run::{CoreEngine, Refusal};
use core::mem::offset_of;
use gx_core::control::cast::{self, ABANDON, Asked, autopay, convoke as cast_convoke, delve};
use gx_core::control::choose::kind as ck;
use gx_core::control::{self as ctl, DecisionKind, FrameKind, Topic, activate};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{arg_of, class, class_of, code};
use gx_core::mana;
use gx_prog::casting::Casting;
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::store::{ObjRef, d04_control_stack::FrameChoose};
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

/// Pending payment decision in the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentPending {
    None,
    Ask(u8),
    Window {
        seat: u8,
        commit: bool,
        abandon: bool,
    },
}

macro_rules! on_game {
    ($s:expr, $g:ident => $b:expr) => {
        match &mut $s.game {
            Some(super::Either::N2($g)) => Some($b),
            Some(super::Either::N4($g)) => Some($b),
            Some(super::Either::N8($g)) => Some($b),
            None => None,
        }
    };
}

impl CoreEngine {
    /// Reads the pending payment decision, if any; `None` before setup.
    pub fn payment_state(&mut self) -> Option<Result<PaymentPending, Refusal>> {
        on_game!(self, g => g.payment_state())
    }

    /// Reads both legs of a pending `CostPart::OneOf` `kind::PAY` ask, if any.
    pub fn pay_ask_one_of(&mut self) -> Option<Result<Option<OneOfAsk>, Refusal>> {
        on_game!(self, g => g.pay_ask_one_of())
    }

    /// Reads `seat`'s mana pool counts indexed by `[W, U, B, R, G, C]`.
    pub fn pool_by_colour(&mut self, seat: u8) -> Option<[u32; unit::TYPES]> {
        on_game!(self, g => g.pool_by_colour(seat))
    }

    /// Answers an open `Topic::Mana` window with `DONE 0` or `DONE ABANDON`.
    pub fn pay_window_done(&mut self, seat: u8, abandon: bool) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.pay_window_done(seat, abandon))
    }

    pub fn set_autopay(&mut self, on: bool) {
        let _ = on_game!(self, g => g.set_autopay(on));
    }
    pub fn turn_step(&mut self) -> Option<(u32, u8)> {
        on_game!(self, g => {
            let t = &g.g.regions().turn_plan;
            (t.turn_no, t.step_no)
        })
    }
    pub fn add_pool_mana(&mut self, s: u8, u: &[u32; unit::TYPES]) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.add_pool_mana(s, u))
    }
    /// Puts the printed starting loyalty (CR 306.5b) on the planeswalker `handle`
    /// names; `None` before a game, `Ok` and no counters for any other object.
    pub fn seed_printed_loyalty(&mut self, handle: &str) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.seed_printed_loyalty(handle))
    }
    /// Queues one extra turn for `seat` (CR 500.7), ahead of those queued before it.
    pub fn queue_extra_turn(&mut self, seat: u8) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.queue_extra_turn(seat))
    }
    /// Counts the turn a state is in, and those before it, as turns the players have had (CR 500.1).
    pub fn count_turns_begun(&mut self) {
        let _ = on_game!(self, g => g.count_turns_begun());
    }
    pub fn mark_battlefield_echo(&mut self) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.mark_battlefield_echo())
    }
    /// Gives every permanent currently on the battlefield the same initial
    /// timestamp (CR 704.5k, 613.7), strictly older than any later entry.
    pub fn tie_battlefield_timestamps(&mut self) {
        let _ = on_game!(self, g => g.tie_battlefield_timestamps());
    }
    pub fn pay_window_activate(
        &mut self,
        s: u8,
        src: &str,
        sac: Option<&str>,
        plan: &[u32; unit::TYPES],
    ) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.pay_window_activate(s, src, sac, plan))
    }
    pub fn pay_window_auto(&mut self, seat: u8) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.pay_window_auto_mode(seat, &[], false))
    }
    pub fn pay_window_auto_avoiding(
        &mut self,
        seat: u8,
        avoid: &[u16],
    ) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.pay_window_auto_mode(seat, avoid, true))
    }
    pub fn cancel_decision(&mut self, seat: u8) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.cancel_decision(seat))
    }
}

impl<G: Layout> Game<G> {
    fn pool_by_colour(&mut self, seat: u8) -> [u32; unit::TYPES] {
        let mut out = [0u32; unit::TYPES];
        for c in gx_core::mana::pool(&mut *self.g, seat) {
            let ty = usize::from(unit::ty(unit::key_of(c)));
            out[ty] += u32::from(unit::count(c));
        }
        out
    }

    pub(super) fn is_pay_ask(&mut self, dec: &ctl::Decision) -> bool {
        if (dec.kind, dec.topic) != (DecisionKind::Choose, Topic::YesNo) {
            return false;
        }
        let r = self.g.regions();
        ctl::frame_at(r.frames, r.control.used, dec.frame).is_some_and(|f| {
            let at = usize::from(f.at) + offset_of!(FrameChoose, ckind);
            f.kind == FrameKind::Choose && r.frames.get(at).is_some_and(|&c| c & 0x0f == ck::PAY)
        })
    }

    fn payment_state(&mut self) -> Result<PaymentPending, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(PaymentPending::None);
        };
        if dec.kind != DecisionKind::Choose {
            return Ok(PaymentPending::None);
        }
        Ok(match dec.topic {
            Topic::YesNo if self.is_pay_ask(&dec) => PaymentPending::Ask(dec.answerer),
            Topic::Mana => PaymentPending::Window {
                seat: dec.answerer,
                commit: self.listed(code(class::DONE, 0))?,
                abandon: self.listed(code(class::DONE, ABANDON))?,
            },
            _ => PaymentPending::None,
        })
    }

    fn pay_window_done(&mut self, seat: u8, abandon: bool) -> Result<(), Refusal> {
        let dec = self.pending()?.ok_or_else(|| refused("the game is over"))?;
        let open = dec.kind == DecisionKind::Choose
            && dec.answerer == seat
            && (dec.topic == Topic::Mana || self.is_pay_ask(&dec));
        if !open {
            return Err(refused("no mana window is open"));
        }
        let a = Action {
            seat: Seat(seat),
            verb: Verb::Choose,
            args: Vec::new(),
        };
        let want = code(class::DONE, u32::from(abandon) * ABANDON);
        self.answer(
            &a,
            Answer {
                want,
                alt: None,
                kind: Kind::Pay,
            },
        )
        .map(|_| ())
    }

    pub(in crate::run::engine) fn send(
        &mut self,
        seat: u8,
        want: u32,
        kind: Kind,
    ) -> Result<(), Refusal> {
        let a = Action {
            seat: Seat(seat),
            verb: Verb::Choose,
            args: Vec::new(),
        };
        self.answer(
            &a,
            Answer {
                want,
                alt: None,
                kind,
            },
        )
        .map(|_| ())
    }

    fn add_pool_mana(&mut self, seat: u8, units: &[u32; unit::TYPES]) -> Result<(), Refusal> {
        let since = self.log.next_row();
        let mut left = *units;
        while left.iter().any(|&n| n > 0) {
            let chunk = core::array::from_fn(|i| {
                let n = left[i].min(255) as u8;
                left[i] -= u32::from(n);
                n
            });
            self.add_mana_units(seat, chunk)?;
        }
        self.log.returned_since(since);
        self.control(|g, d, log, env| {
            let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            ctl::priority::after_injected(&mut cx)
        })
    }

    fn seed_printed_loyalty(&mut self, handle: &str) -> Result<(), Refusal> {
        let obj = self.handle(handle)?;
        let s = self.g.regions().slots[obj.slot as usize];
        let is_pw =
            gx_view::ce::part::Program::face(&self.prog, s.card, s.face).types & (1 << 11) != 0;
        let n = gx_view::ce::part::Program::printed_loyalty(&self.prog, s.card, s.face);
        if !is_pw || n <= 0 {
            return Ok(());
        }
        let kind = "loyalty".to_string();
        self.flags(obj, &[crate::dsl::Flag::Counter(kind, n as u32)])
    }

    fn queue_extra_turn(&mut self, seat: u8) -> Result<(), Refusal> {
        use gx_state::event::{Event, EventKind};
        self.emit(Event::new(EventKind::AddTurn, 1).with_seat(seat))
            .map(|_| ())
    }

    fn count_turns_begun(&mut self) {
        let r = self.g.regions();
        let (n, active) = (r.n as u32, u32::from(r.turn_plan.active));
        for (seat, f) in (0u32..n).zip(r.seat_facts.iter_mut()) {
            // This seat's last turn was `ago` turns before this one.
            let ago = (active + n - seat) % n;
            let turns = (r.turn_plan.turn_no + n - 1).saturating_sub(ago) / n;
            f.turns_taken = u16::try_from(turns).unwrap_or(u16::MAX);
        }
        for seat in 0..n as usize {
            self.touched(None, Some(seat), gx_state::event::facet::TURN);
        }
    }

    fn mark_battlefield_echo(&mut self) -> Result<(), Refusal> {
        let r = self.g.regions();
        let bf = zone::battlefield(r.n);
        let rows: Vec<_> = r
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.zone == bf && gx_core::act::echo::is_echo(&self.prog, s.card, s.face)
            })
            .map(|(i, s)| ((u32::from(s.incarnation) << 16) | i as u32, s.controller()))
            .collect();
        for (obj, ctl) in rows {
            self.emit(gx_core::act::echo::seat_row(obj, ctl, 0))?;
        }
        Ok(())
    }

    fn tie_battlefield_timestamps(&mut self) {
        let (bf, hi, base) = {
            let r = self.g.regions();
            let bf = zone::battlefield(r.n);
            let hi = usize::from(r.header.slot_high).min(r.slots.len());
            let Some(base) = r.slots[..hi]
                .iter()
                .filter(|s| s.zone == bf)
                .map(|s| s.timestamp)
                .min()
            else {
                return;
            };
            (bf, hi, base)
        };
        for si in 0..hi {
            let needs = {
                let s = self.g.regions().slots[si];
                s.zone == bf && s.timestamp != base
            };
            if needs {
                self.write_slot(si, |s| s.timestamp = base);
            }
        }
    }

    fn pay_window_activate(
        &mut self,
        seat: u8,
        src: &str,
        sac: Option<&str>,
        planned: &[u32; unit::TYPES],
    ) -> Result<(), Refusal> {
        let dec = self.pending()?.ok_or_else(|| refused("the game is over"))?;
        let open = dec.kind == DecisionKind::Choose
            && dec.answerer == seat
            && (dec.topic == Topic::Mana || self.is_pay_ask(&dec));
        if !open {
            return Err(refused("no mana window is open"));
        }
        let slot = self.slot_of(src)? as u16;
        let sac_slot = sac.map(|h| self.slot_of(h)).transpose()?;
        let legal = self.legal_codes(&dec)?;
        let want = legal
            .iter()
            .copied()
            .find(|&c| class_of(c) == class::MANA && activate::split(arg_of(c)).0 == slot);
        let (open, done) = (
            code(class::CHOOSE, cast_convoke::OPEN),
            code(class::DONE, 0),
        );
        if want.is_none() && sac_slot.is_none() && legal.contains(&open) {
            let _ = planned;
            self.send(seat, open, Kind::Pay)?;
            let pick = code(class::CHOOSE, OBJECT_BASE + u32::from(slot));
            if !self.listed(pick)? {
                return Err(refused("source cannot be activated in payment"));
            }
            self.send(seat, pick, Kind::Pay)?;
            if self.pending()?.is_some_and(|d| d.topic != Topic::Mana) && self.listed(done)? {
                self.send(seat, done, Kind::Pay)?;
            }
            return Ok(());
        }
        let want = want.ok_or_else(|| refused("source cannot be activated in payment"))?;
        self.send(seat, want, Kind::Pay)?;
        if let Some(ss) = sac_slot {
            if self.cast_stage_open(true)? {
                self.send(seat, code(class::CHOOSE, OBJECT_BASE + ss), Kind::Cost)?;
            } else if ss != u32::from(slot) {
                return Err(refused("source does not require that sacrifice"));
            }
        }
        Ok(())
    }

    pub(in crate::run::engine) fn pay_window_auto(&mut self, seat: u8) -> Result<(), Refusal> {
        self.pay_window_auto_mode(seat, &[], false)
    }

    pub(in crate::run::engine) fn pay_window_auto_mode(
        &mut self,
        seat: u8,
        avoid: &[u16],
        strict: bool,
    ) -> Result<(), Refusal> {
        let was_on = cast::autopay_on(&mut *self.g);
        self.set_autopay(false);
        let res = self.pay_window_auto_loop(seat, avoid, strict);
        if was_on {
            self.set_autopay(true);
        }
        res
    }

    fn pay_window_auto_loop(
        &mut self,
        seat: u8,
        avoid: &[u16],
        strict: bool,
    ) -> Result<(), Refusal> {
        let mut tried = (false, false);
        for _ in 0..64 {
            let Some(dec) = self.pending()? else {
                return Ok(());
            };
            if (dec.kind, dec.topic, dec.answerer) != (DecisionKind::Choose, Topic::Mana, seat) {
                // A window that closed by itself can still ask which mana is spent (CR 118.3a).
                return self.spend_as_the_engine(seat).map(|_| ());
            }
            if self.listed(code(class::DONE, 0))? {
                self.send(seat, code(class::DONE, 0), Kind::Pay)?;
                return self.spend_as_the_engine(seat).map(|_| ());
            }
            self.pay_window_auto_step(seat, &dec, &mut tried, (avoid, strict))?;
        }
        Err(refused("mana window did not settle"))
    }

    fn pay_window_auto_step(
        &mut self,
        seat: u8,
        dec: &ctl::Decision,
        tried: &mut (bool, bool),
        (avoid, strict): (&[u16], bool),
    ) -> Result<(), Refusal> {
        let legal = self.legal_codes(dec)?;
        let helper_ready = (!tried.0 && legal.contains(&code(class::CHOOSE, delve::OPEN)))
            || (!tried.1 && legal.contains(&code(class::CHOOSE, cast_convoke::OPEN)));
        let mut plan = None;
        if let Some(info) = self.mana_window_info(seat, dec.frame, (&legal, avoid, helper_ready))? {
            plan = Some(info.1);
            if let Some(c) = auto_step_code(info.4, &legal) {
                let c = self.order_mana_pick(seat, &info.1, &legal, c, avoid)?;
                let c = self.spare_later_colours(seat, &info.1, &legal, c, avoid)?;
                return self.send(seat, c, Kind::Pay);
            }
            if self.try_window_helper(seat, &info, &legal, tried, (avoid, strict))? {
                return Ok(());
            }
        }
        let want = self
            .any_mana_pick(seat, plan.as_ref(), &legal, avoid)
            .ok_or_else(|| refused("cannot auto-pay pending mana window"))?;
        self.send(seat, want, Kind::Pay)
    }

    fn try_window_helper(
        &mut self,
        seat: u8,
        info: &WindowInfo,
        legal: &[u32],
        (delve_tried, convoke_tried): &mut (bool, bool),
        (avoid, strict): (&[u16], bool),
    ) -> Result<bool, Refusal> {
        if !*delve_tried && legal.contains(&code(class::CHOOSE, delve::OPEN)) {
            if self.auto_delve(seat, info)? == 0 {
                *delve_tried = true;
            } else {
                *convoke_tried = false;
            }
            return Ok(true);
        }
        if !*convoke_tried && legal.contains(&code(class::CHOOSE, cast_convoke::OPEN)) {
            if self.auto_convoke(seat, info, legal, (avoid, strict))? == 0 {
                *convoke_tried = true;
            } else {
                *delve_tried = false;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn mana_window_info(
        &mut self,
        seat: u8,
        frame: u16,
        (legal, avoid, defer_avoid): (&[u32], &[u16], bool),
    ) -> Result<Option<WindowInfo>, Refusal> {
        self.control(|g, d, log, env| {
            let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            cx.pull(ViewId::Chars)?;
            cx.pull(ViewId::SbaCand)?;
            let Some(f) = cx.frame(frame) else {
                return Ok(None);
            };
            let Some(Asked::Mana(obj, _, plan)) = cast::asked(cx.g, cx.env.derive.prog, frame)
            else {
                return Ok(None);
            };
            let wide = cast::asked_plan(cx.g, frame)
                .unwrap_or_else(|| gx_core::cost::PipCost::wide(&plan));
            let admit = {
                let v = cx.d.view();
                cast::asked_admit(cx.g, Some(&v), cx.env.derive.prog, frame)
            };
            let bar = if f.kind == FrameKind::Activate {
                activate::frame_bar(&mut cx, f)
            } else {
                activate::Bar::NONE
            };
            let (auto, supply, sources) = ordered::plan_and_supply(
                &mut cx,
                seat,
                &wide,
                (bar, admit),
                (legal, avoid, defer_avoid),
            );
            Ok(Some((obj, plan, admit, supply, auto, sources)))
        })
    }

    fn pick_and_close(
        &mut self,
        seat: u8,
        choose_at: u16,
        picks: &[u32],
    ) -> Result<usize, Refusal> {
        let mut picked = 0usize;
        for &c in picks {
            if !self.pending()?.is_some_and(|d| d.frame == choose_at) {
                break;
            }
            if self.listed(c)? {
                self.send(seat, c, Kind::Pay)?;
                picked += 1;
            }
        }
        if self.pending()?.is_some_and(|d| d.frame == choose_at)
            && self.listed(code(class::DONE, 0))?
        {
            self.send(seat, code(class::DONE, 0), Kind::Pay)?;
        }
        Ok(picked)
    }

    fn auto_delve(&mut self, seat: u8, info: &WindowInfo) -> Result<usize, Refusal> {
        let need = usize::from(delve_need(&info.3, &info.1, info.2));
        if need == 0 {
            return Ok(0);
        }
        self.send(seat, code(class::CHOOSE, delve::OPEN), Kind::Pay)?;
        let Some(dec) = self.pending()?.filter(|d| d.topic != Topic::Mana) else {
            return Ok(0);
        };
        let picks: Vec<u32> = self
            .legal_codes(&dec)?
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE)
            .take(need)
            .collect();
        self.pick_and_close(seat, dec.frame, &picks)
    }

    fn auto_convoke(
        &mut self,
        seat: u8,
        info: &WindowInfo,
        legal: &[u32],
        (avoid, strict): (&[u16], bool),
    ) -> Result<usize, Refusal> {
        let (recs, n_recs) =
            cast_convoke::spell_records(&mut *self.g, &self.d.view(), &self.prog, info.0);
        // Only a part of its cost lets permanents help to pay for an ability, each for a generic mana
        // (CR 701.67a), and the engine lists none but those.
        let ability = self
            .pending_kind()?
            .is_some_and(|(k, _)| k == FrameKind::Activate);
        if n_recs == 0 && !ability {
            return Ok(0);
        }
        let has_convoke = recs[..n_recs]
            .iter()
            .any(|r| r.per_types & gx_compile::layout::types::CREATURE != 0);
        self.send(seat, code(class::CHOOSE, cast_convoke::OPEN), Kind::Pay)?;
        let Some(dec) = self.pending()?.filter(|d| d.topic != Topic::Mana) else {
            return Ok(0);
        };
        let mana_slots: Vec<u16> = legal
            .iter()
            .copied()
            .filter(|&c| class_of(c) == class::MANA)
            .map(|c| activate::split(arg_of(c)).0)
            .collect();
        let raw_slots: Vec<u16> = self
            .legal_codes(&dec)?
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE && arg_of(c) >= OBJECT_BASE)
            .map(|c| (arg_of(c) - OBJECT_BASE) as u16)
            .collect();
        let mut cands: Vec<(u16, u8, bool)> = {
            let v = self.d.view();
            raw_slots
                .into_iter()
                .filter_map(|slot| {
                    let e = chars::get(&v, usize::from(slot))?;
                    let allow = if ability {
                        1 << GENERIC
                    } else {
                        allowed_pips(&recs[..n_recs], chars::types(&e), chars::colours(&e))
                    };
                    (allow != 0).then(|| (slot, allow, mana_slots.contains(&slot)))
                })
                .collect()
        };
        let picks = if strict && has_convoke {
            convoke::plan_first(&cands, (&info.1, info.2, &info.3), info.5.as_ref(), avoid)
        } else {
            plan_convoke(&mut cands, &info.1, info.2, &info.3, avoid)
        };
        self.pick_and_close(seat, dec.frame, &picks)
    }

    fn cancel_decision(&mut self, seat: u8) -> Result<(), Refusal> {
        let dec = self.pending()?.ok_or_else(|| refused("the game is over"))?;
        if dec.kind != DecisionKind::Choose || dec.answerer != seat {
            return Err(refused("no cancellable decision pending"));
        }
        let r = self.g.regions();
        let cast_like = ctl::frame_at(r.frames, r.control.used, dec.frame).is_some_and(|f| {
            matches!(f.kind, FrameKind::Cast | FrameKind::Activate)
                || ctl::activate::progress(r.frames, r.control.used, f).is_some()
                || ctl::choose::several::paid_by(r.frames, r.control.used, f).is_some()
        });
        let want = match dec.topic {
            Topic::YesNo => code(class::CHOOSE, 0),
            Topic::Mana if self.listed(code(class::DONE, ABANDON))? => code(class::DONE, ABANDON),
            Topic::Mana => return Err(not_impl("cancel cast")),
            _ if self.listed(code(class::DONE, 0))? => code(class::DONE, 0),
            _ if cast_like => return Err(not_impl("cancel cast")),
            _ if self.asks_copy(&dec)? => code(class::CHOOSE, 0),
            _ => return Err(refused("decision cannot be cancelled")),
        };
        self.send(seat, want, Kind::Verb)
    }
}

type WindowInfo = (
    ObjRef,
    Pips,
    u128,
    mana::Supply,
    autopay::Auto,
    Option<ordered::ManaSources>,
);

fn auto_step_code(auto: autopay::Auto, legal: &[u32]) -> Option<u32> {
    let want = match auto {
        autopay::Auto::Pay => code(class::DONE, 0),
        autopay::Auto::Activate(s, i) => code(class::MANA, activate::operand(s, i)),
        autopay::Auto::Ask => return None,
    };
    legal.contains(&want).then_some(want)
}

fn plan_convoke(
    cands: &mut [(u16, u8, bool)],
    plan: &Pips,
    admit: u128,
    supply: &mana::Supply,
    avoid: &[u16],
) -> Vec<u32> {
    let (short, needed) = (short_colours(supply, plan, admit), needed_mask(plan));
    cands.sort_by_key(|&(slot, allow, is_mana)| {
        let col = (allow & 0x3f & needed).count_ones();
        (
            avoid.contains(&slot),
            is_mana,
            allow & short == 0,
            col == 0,
            col,
            slot,
        )
    });
    let (mut picks, mut allows) = (Vec::new(), Vec::new());
    for &(slot, allow, is_mana) in cands.iter() {
        if is_mana && !picks.is_empty() {
            break;
        }
        allows.push(allow);
        let Some(delta) = convoke::assign_pips(plan, &allows) else {
            allows.pop();
            continue;
        };
        picks.push(code(class::CHOOSE, OBJECT_BASE + u32::from(slot)));
        let rem = core::array::from_fn(|i| plan[i].saturating_sub(delta[i]));
        if is_mana || mana::pays(supply, &rem, admit) {
            break;
        }
    }
    picks
}

fn delve_need(supply: &mana::Supply, plan: &Pips, admit: u128) -> u8 {
    let generic = plan[GENERIC];
    if generic == 0 {
        return 0;
    }
    for k in 1..=generic {
        let mut rem = *plan;
        rem[GENERIC] = generic - k;
        if mana::pays(supply, &rem, admit) {
            return k;
        }
    }
    let mut non_gen = [0u8; 8];
    for i in 0..GENERIC {
        for _ in 0..plan[i] {
            non_gen[i] += 1;
            if !mana::pays(supply, &non_gen, admit) {
                non_gen[i] -= 1;
                break;
            }
        }
    }
    let mut coverable_gen = 0u8;
    for g in 1..=generic {
        let mut test = non_gen;
        test[GENERIC] = g;
        if mana::pays(supply, &test, admit) {
            coverable_gen = g;
        } else {
            break;
        }
    }
    generic.saturating_sub(coverable_gen)
}

fn short_colours(supply: &mana::Supply, plan: &Pips, admit: u128) -> u8 {
    let mut covered = [0u8; 8];
    let mut short = 0u8;
    for i in 0..GENERIC {
        let mut single = [0u8; 8];
        single[i] = plan[i];
        if plan[i] > 0 && !mana::pays(supply, &single, admit) {
            short |= 1 << i;
        }
        for _ in 0..plan[i] {
            covered[i] += 1;
            if !mana::pays(supply, &covered, admit) {
                covered[i] -= 1;
                short |= 1 << i;
                break;
            }
        }
    }
    short
}

fn needed_mask(plan: &Pips) -> u8 {
    let mut m = 0u8;
    for (k, &p) in plan.iter().enumerate() {
        if p > 0 {
            m |= 1 << k;
        }
    }
    m
}

fn allowed_pips(records: &[Casting], types: u16, colours: u8) -> u8 {
    let mut allow = 0u8;
    for rec in records {
        if types & rec.per_types == 0 {
            continue;
        }
        for (k, &p) in rec.pips.iter().enumerate() {
            if p != 0 && (k >= 5 || colours & (1 << k) != 0) {
                allow |= 1 << k;
            }
        }
    }
    allow
}
