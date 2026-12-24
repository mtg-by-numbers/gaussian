//! `gx-core::control::combat::afford::offers`: the attacks of one listing, kept until what each of
//! them costs is asked about for all of them together, on the board the seat pays on
//! ([`on_payment`]). Putting the board so and back is the dear part of a question, and it is the
//! same for all.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) "Flow".

use gx_prog::spell::Pips;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::Unit;
use super::super::attack::Scan;
use super::{Ask, Payer, on_payment, pays, tapped_attackers};
use crate::control::{Ctx, GameStore, StepError};
use crate::legal::Sink;

/// The attacks kept at most. When they are full they are asked about, and the listing goes on.
const ROOM: usize = 96;

/// The attacks of one listing in their order, each with what is asked about its cost, if anything.
pub(in crate::control::combat) struct Offers {
    payer: Payer,
    seat: u8,
    kept: [(u32, Option<Ask>); ROOM],
    n: usize,
    /// Some attack kept has a cost.
    asks: bool,
}

impl Offers {
    /// None where no attack has a cost: its codes need not be kept.
    pub(in crate::control::combat) fn of(scan: &Scan) -> Option<Self> {
        scan.active.has_attack_costs().then(|| Self {
            payer: Payer::new(),
            seat: scan.seat,
            kept: [(0, None); ROOM],
            n: 0,
            asks: false,
        })
    }

    /// Adds the attack `code` of `u`, whose cost is `extra` on top of `base`. `false` once `sink`
    /// stopped.
    fn add<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (code, u): (u32, &Unit),
        (base, extra): (&Pips, &Pips),
        sink: &mut Sink,
    ) -> Result<bool, StepError> {
        let ask = Ask::of(u, base, extra);
        if ask.is_none() && self.n == 0 {
            return Ok(sink.push(code));
        }
        if self.n == ROOM && !self.push(cx, sink)? {
            return Ok(false);
        }
        self.asks |= ask.is_some();
        if let Some(k) = self.kept.get_mut(self.n) {
            *k = (code, ask);
            self.n += 1;
        }
        Ok(true)
    }

    /// Hands `sink` the attacks kept whose cost can be paid. `false` once `sink` stopped.
    fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        sink: &mut Sink,
    ) -> Result<bool, StepError> {
        let kept = self.kept.get(..self.n).unwrap_or(&[]);
        self.n = 0;
        if !core::mem::take(&mut self.asks) {
            return Ok(kept.iter().all(|&(code, _)| sink.push(code)));
        }
        let taps = tapped_attackers(cx);
        let (payer, seat) = (&mut self.payer, self.seat);
        on_payment(cx, |cx| {
            for (code, ask) in kept {
                let can = match ask {
                    Some(a) => pays(cx, payer, (seat, &taps), a)?,
                    None => true,
                };
                if can && !sink.push(*code) {
                    return Ok(false);
                }
            }
            Ok(true)
        })
    }
}

/// Lists the attack `code` of `u`, whose cost is `extra` on top of `base`, now or, when what it
/// costs is still to be asked about, with [`finish`]. `false` once `sink` stopped.
#[inline]
pub(in crate::control::combat) fn offer<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    offers: &mut Option<Offers>,
    (code, u): (u32, &Unit),
    cost: (&Pips, &Pips),
    sink: &mut Sink,
) -> Result<bool, StepError> {
    match offers {
        Some(o) => o.add(cx, (code, u), cost, sink),
        None => Ok(sink.push(code)),
    }
}

/// Lists the attacks that [`offer`] kept. `false` once `sink` stopped.
#[inline]
pub(in crate::control::combat) fn finish<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    offers: &mut Option<Offers>,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    offers.as_mut().map_or(Ok(true), |o| o.push(cx, sink))
}
