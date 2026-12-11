//! `gx-scenario::run::engine::reserve`: reads a spell's printed mana cost and
//! holds units back from a seat's pool, so an adapter can choose which
//! floating units a payment spends (CR 106.4, 601.2f, 601.2h).

use super::{CoreEngine, Either, Game, Layout, refused};
use crate::run::Refusal;
use gx_prog::spell::Pips;
use gx_state::event::{Event, EventKind, mana};
use gx_state::zone::status;
use gx_view::ce::part::Program;

impl CoreEngine {
    /// The printed mana cost of `handle`'s `face` as pips (`W, U, B, R, G, C,
    /// snow, generic`, plus `x` announced `{X}`), or `None` when it has no
    /// single exact cost (snow, `{X}` unannounced, no cost). Outer `None`
    /// before a setup.
    pub fn printed_pips(&mut self, handle: &str, face: u8, x: Option<u32>) -> Option<Option<Pips>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.printed_pips(handle, face, x)),
            Some(Either::N4(g)) => Some(g.printed_pips(handle, face, x)),
            Some(Either::N8(g)) => Some(g.printed_pips(handle, face, x)),
            None => None,
        }
    }

    /// Removes `units` (`[W, U, B, R, G, C]`) from `seat`'s pool; `Ok(false)`
    /// and nothing removed when the pool holds fewer plain units of a type.
    pub fn hold_back_pool(
        &mut self,
        seat: u8,
        units: &[u32; mana::TYPES],
    ) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.hold_back_pool(seat, units)),
            Some(Either::N4(g)) => Some(g.hold_back_pool(seat, units)),
            Some(Either::N8(g)) => Some(g.hold_back_pool(seat, units)),
            None => None,
        }
    }
}

impl<G: Layout> Game<G> {
    fn printed_pips(&mut self, handle: &str, face: u8, x: Option<u32>) -> Option<Pips> {
        let slot = self.slot_of(handle).ok()?;
        let s = self.g.regions().slots.get(slot as usize).copied()?;
        if s.status & status::FACE_DOWN != 0 || self.prog.face(s.card, face).no_cost {
            return None;
        }
        let spell = self.prog.spell(s.card, face)?;
        super::snapshot::unique_normal_pips(&spell, 0, None, x).map(|(_, pips)| pips)
    }

    fn hold_back_pool(&mut self, seat: u8, units: &[u32; mana::TYPES]) -> Result<bool, Refusal> {
        let plain = |ty: usize| mana::key(0, ty as u8, mana::GENERIC);
        let have = |g: &mut Self, ty: usize| -> u32 {
            let Some(s) = g.g.regions().seats.get(usize::from(seat)) else {
                return 0;
            };
            (0..mana::CELLS)
                .map(|i| mana::cell(&s.mana_pool, i))
                .filter(|&c| mana::count(c) != 0 && mana::key_of(c) == plain(ty))
                .map(|c| u32::from(mana::count(c)))
                .sum()
        };
        if (0..mana::TYPES).any(|ty| have(self, ty) < units[ty]) {
            return Ok(false);
        }
        for (ty, &n) in units.iter().enumerate().filter(|&(_, &n)| n > 0) {
            let n = u8::try_from(n).map_err(|_| refused("held mana past one event"))?;
            let ev = Event::new(EventKind::SpendMana, 0)
                .with_seat(seat)
                .with_c(mana::word(plain(ty), n));
            self.emit(ev)?;
        }
        self.control(|g, d, log, env| {
            let mut cx = gx_core::control::Ctx::<
                gx_state::journal::Full,
                super::Counts,
                G,
                super::ScenarioTape,
            >::new(g, d, log, env);
            gx_core::control::priority::after_injected(&mut cx)
        })?;
        Ok(true)
    }
}
