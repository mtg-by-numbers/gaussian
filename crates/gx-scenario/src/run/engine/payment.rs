//! `gx-scenario::run::engine::payment`: payment queries and window-close
//! answers on [`CoreEngine`] (CR 118.12, 601.2g, 601.2h).

use super::verbs::{Answer, Kind};
use super::{Counts, Full, Game, Layout, ScenarioTape, not_impl, refused};
use crate::dsl::{Action, Seat, Verb};
use crate::run::{CoreEngine, Refusal};
use core::mem::offset_of;
use gx_core::control::cast::{ABANDON, convoke, delve};
use gx_core::control::choose::kind as ck;
use gx_core::control::{self as ctl, DecisionKind, FrameKind, Topic, activate};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{arg_of, class, class_of, code};
use gx_prog::spell::GENERIC;
use gx_state::event::{EmitStore, mana as unit};
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::zone;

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
    pub fn mark_battlefield_echo(&mut self) -> Option<Result<(), Refusal>> {
        on_game!(self, g => g.mark_battlefield_echo())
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
        on_game!(self, g => g.pay_window_auto(seat))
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

    fn payment_state(&mut self) -> Result<PaymentPending, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(PaymentPending::None);
        };
        if dec.kind != DecisionKind::Choose {
            return Ok(PaymentPending::None);
        }
        Ok(match dec.topic {
            Topic::YesNo => {
                let r = self.g.regions();
                let ask = ctl::frame_at(r.frames, r.control.used, dec.frame).is_some_and(|f| {
                    let at = usize::from(f.at) + offset_of!(FrameChoose, ckind);
                    f.kind == FrameKind::Choose
                        && r.frames.get(at).is_some_and(|&c| c & 0x0f == ck::PAY)
                });
                if ask {
                    PaymentPending::Ask(dec.answerer)
                } else {
                    PaymentPending::None
                }
            }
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
        if (dec.kind, dec.topic, dec.answerer) != (DecisionKind::Choose, Topic::Mana, seat) {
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

    fn send(&mut self, seat: u8, want: u32, kind: Kind) -> Result<(), Refusal> {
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
        let mut left = *units;
        while left.iter().any(|&n| n > 0) {
            let chunk = core::array::from_fn(|i| {
                let n = left[i].min(255) as u8;
                left[i] -= u32::from(n);
                n
            });
            self.add_mana_units(seat, chunk)?;
        }
        self.control(|g, d, log, env| {
            let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            ctl::priority::after_injected(&mut cx)
        })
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

    fn pay_window_activate(
        &mut self,
        seat: u8,
        src: &str,
        sac: Option<&str>,
        planned: &[u32; unit::TYPES],
    ) -> Result<(), Refusal> {
        let dec = self.pending()?.ok_or_else(|| refused("the game is over"))?;
        if (dec.kind, dec.topic, dec.answerer) != (DecisionKind::Choose, Topic::Mana, seat) {
            return Err(refused("no mana window is open"));
        }
        let slot = self.slot_of(src)? as u16;
        let sac_slot = sac.map(|h| self.slot_of(h)).transpose()?;
        let legal = self.legal_codes(&dec)?;
        let mut want = legal
            .iter()
            .copied()
            .find(|&c| class_of(c) == class::MANA && activate::split(arg_of(c)).0 == slot);
        if want.is_none() && sac_slot.is_none() {
            let at = usize::from(dec.frame) + offset_of!(CastFrame, plan);
            let pl = self.g.regions().frames.get(at..at + 8).unwrap_or(&[]);
            let ok = |c: u32| {
                class_of(c) == class::CHOOSE && !delve::is_code(c) && convoke::decode(c).0 == slot
            };
            let pick = |f: fn(usize, &[u8], &[u32; 6]) -> bool| {
                legal
                    .iter()
                    .copied()
                    .find(|&c| ok(c) && f(usize::from(convoke::decode(c).1), pl, planned))
            };
            want = pick(|p, pl, pd| p < 5 && pl.get(p).is_some_and(|&v| u32::from(v) > pd[p]))
                .or_else(|| pick(|p, _, _| p == GENERIC))
                .or_else(|| legal.into_iter().find(|&c| ok(c)));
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

    fn pay_window_auto(&mut self, seat: u8) -> Result<(), Refusal> {
        self.set_autopay(true);
        for _ in 0..64 {
            let Some(dec) = self.pending()? else {
                return Ok(());
            };
            if (dec.kind, dec.topic, dec.answerer) != (DecisionKind::Choose, Topic::Mana, seat) {
                return Ok(());
            }
            if self.listed(code(class::DONE, 0))? {
                return self.send(seat, code(class::DONE, 0), Kind::Pay);
            }
            let want = self
                .legal_codes(&dec)?
                .into_iter()
                .find(|&c| class_of(c) == class::MANA)
                .ok_or_else(|| refused("cannot auto-pay pending mana window"))?;
            self.send(seat, want, Kind::Pay)?;
        }
        Err(refused("mana window did not settle"))
    }

    fn cancel_decision(&mut self, seat: u8) -> Result<(), Refusal> {
        let dec = self.pending()?.ok_or_else(|| refused("the game is over"))?;
        if dec.kind != DecisionKind::Choose || dec.answerer != seat {
            return Err(refused("no cancellable decision pending"));
        }
        let r = self.g.regions();
        let cast_like = matches!(
            ctl::frame_at(r.frames, r.control.used, dec.frame).map(|f| f.kind),
            Some(FrameKind::Cast | FrameKind::Activate)
        );
        let want = match dec.topic {
            Topic::YesNo => code(class::CHOOSE, 0),
            Topic::Mana if self.listed(code(class::DONE, ABANDON))? => code(class::DONE, ABANDON),
            Topic::Mana => return Err(not_impl("cancel cast")),
            _ if self.listed(code(class::DONE, 0))? => code(class::DONE, 0),
            _ if cast_like => return Err(not_impl("cancel cast")),
            _ => return Err(refused("decision cannot be cancelled")),
        };
        self.send(seat, want, Kind::Verb)
    }
}
