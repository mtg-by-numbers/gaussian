//! `gx-scenario::run::engine::payment`: payment queries and window-close
//! answers on [`CoreEngine`] (CR 118.12, 601.2g, 601.2h).

use super::verbs::{Answer, Kind};
use super::{Game, Layout, refused};
use crate::dsl::{Action, Seat, Verb};
use crate::run::{CoreEngine, Refusal};
use core::mem::offset_of;
use gx_core::control::cast::ABANDON;
use gx_core::control::choose::kind as ck;
use gx_core::control::{self as ctl, DecisionKind, FrameKind, Topic};
use gx_core::legal::{class, code};
use gx_state::event::mana as unit;
use gx_state::store::d04_control_stack::FrameChoose;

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
}
