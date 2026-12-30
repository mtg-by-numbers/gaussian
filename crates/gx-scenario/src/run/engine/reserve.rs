//! `gx-scenario::run::engine::reserve`: reads a spell's printed mana cost and
//! holds units back from a seat's pool, so an adapter can choose which
//! floating units a payment spends (CR 106.4, 601.2f, 601.2h).

use super::{CoreEngine, Either, Game, Layout, refused};
use crate::run::Refusal;
use gx_prog::spell::{FlexPip, Pips};
use gx_state::event::{Event, EventKind, mana};
use gx_state::zone::status;
use gx_view::ce::part::Program;

/// Pending flex symbol choice: `(pip, committed_pips, legal_options)`.
pub type PendingFlex = (FlexPip, Pips, Vec<u8>);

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

    /// The mana cost of ability `index` on `handle` as pips, each hybrid or
    /// Phyrexian symbol of its cost counted as one generic pip; `None` when it
    /// has no single exact cost (snow, `{X}`, no such ability). Outer `None`
    /// before a setup.
    pub fn printed_ability_pips(&mut self, handle: &str, index: u8) -> Option<Option<Pips>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.printed_ability_pips(handle, index)),
            Some(Either::N4(g)) => Some(g.printed_ability_pips(handle, index)),
            Some(Either::N8(g)) => Some(g.printed_ability_pips(handle, index)),
            None => None,
        }
    }

    /// Whether ability `index` of `handle` has an X that is no part of a mana cost of it: how many objects it takes.
    pub fn cost_counts_x(&mut self, handle: &str, index: u8) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.cost_counts_x(handle, index),
            Some(Either::N4(g)) => g.cost_counts_x(handle, index),
            Some(Either::N8(g)) => g.cost_counts_x(handle, index),
            None => false,
        }
    }

    pub fn pending_flex(&mut self) -> Option<Result<Option<PendingFlex>, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.pending_flex()),
            Some(Either::N4(g)) => Some(g.pending_flex()),
            Some(Either::N8(g)) => Some(g.pending_flex()),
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
    /// What `seat`'s floating mana cannot pay of `units` (`W, U, B, R, G, C`): mana
    /// floating pays first (CR 601.2h), and units of another type pay generic, so
    /// they count against the colourless part. `None` when nothing is missing.
    pub(super) fn missing_units(
        &mut self,
        seat: u8,
        units: [u8; mana::TYPES],
    ) -> Option<[u8; mana::TYPES]> {
        let mut have = [0u32; mana::TYPES];
        for c in gx_core::mana::pool(&mut *self.g, seat) {
            have[usize::from(mana::ty(mana::key_of(c)))] += u32::from(mana::count(c));
        }
        let (mut missing, mut spare) = (units, 0u32);
        for t in 0..5 {
            let used = have[t].min(u32::from(units[t]));
            missing[t] = units[t] - used as u8;
            spare += have[t] - used;
        }
        let used = (have[5] + spare).min(u32::from(units[5]));
        missing[5] = units[5] - used as u8;
        missing.iter().any(|&n| n != 0).then_some(missing)
    }

    fn printed_pips(&mut self, handle: &str, face: u8, x: Option<u32>) -> Option<Pips> {
        let slot = self.slot_of(handle).ok()?;
        let s = self.g.regions().slots.get(slot as usize).copied()?;
        if s.status & status::FACE_DOWN != 0
            || self.prog.face(s.card, face).no_cost
            || !self.prog.flex_pips(s.card, face).is_empty()
        {
            return None;
        }
        let spell = self.prog.spell(s.card, face)?;
        super::snapshot::unique_normal_pips(&spell, 0, None, x).map(|(_, pips)| pips)
    }

    fn cost_counts_x(&mut self, handle: &str, index: u8) -> bool {
        let Some((slot, at)) =
            (self.live_slot(handle)).and_then(|slot| Some((slot, self.ability_face(slot)?)))
        else {
            return false;
        };
        let v = gx_view::derive::Buffer::view(&*self.d);
        gx_view::act_sets::ability_at(&self.prog, &v, Some(at), slot, index).is_some_and(|ab| {
            ab.effect.x != 0 || ab.costs.iter().any(|l| gx_prog::spell_legs::pays_x(l.kind))
        })
    }

    fn printed_ability_pips(&mut self, handle: &str, index: u8) -> Option<Pips> {
        use gx_prog::spell::{GENERIC, SNOW, leg};
        let slot = self.live_slot(handle)?;
        let at = self.ability_face(slot)?;
        let v = gx_view::derive::Buffer::view(&*self.d);
        let ab = gx_view::act_sets::ability_at(&self.prog, &v, Some(at), slot, index)?;
        if ab.cost[SNOW] != 0 || ab.effect.x != 0 {
            return None;
        }
        let mut pips = ab.cost;
        let flex = ab.costs.iter().filter(|l| l.kind == leg::FLEX_PIP).count();
        pips[GENERIC] = pips[GENERIC].checked_add(u8::try_from(flex).ok()?)?;
        Some(pips)
    }

    fn pending_flex(&mut self) -> Result<Option<PendingFlex>, Refusal> {
        use core::mem::offset_of as off;
        use gx_core::control::{DecisionKind, FrameKind, cast, frame_at};
        use gx_core::legal::{arg_of, class, class_of};
        use gx_state::store::{ObjRef, d05_cast_resolve::CastFrame as CF};

        let Some(dec) = self.pending()?.filter(|d| d.kind == DecisionKind::Choose) else {
            return Ok(None);
        };
        let Some((card, face, idx, choices, instead)) = ({
            let r = self.g.regions();
            frame_at(r.frames, r.control.used, dec.frame)
                .filter(|f| f.kind == FrameKind::Cast && f.pc == cast::stage::ANNOUNCE)
                .and_then(|f| {
                    let at = usize::from(f.at);
                    let ob = r.frames.get(at + off!(CF, obj)..at + off!(CF, obj) + 4)?;
                    let o = ObjRef::from_u32(u32::from_le_bytes(ob.try_into().ok()?));
                    let s = r.slots.get(usize::from(o.slot))?;
                    let ch = r
                        .frames
                        .get(at + off!(CF, plan) + 22..at + off!(CF, plan) + 25)?;
                    Some((
                        s.card,
                        s.face,
                        usize::from(ch[2]),
                        u16::from_le_bytes([ch[0], ch[1]]),
                        s.cast_as != gx_state::event::emit::cast_as::NORMAL
                            || r.frames.get(at + off!(CF, flags))? & cast::flag::ALT != 0,
                    ))
                })
        }) else {
            return Ok(None);
        };
        let flex = self.flex_symbols((card, face), instead);
        let Some(&pip) = flex.get(idx) else {
            return Ok(None);
        };
        let mut committed = self.prog.spell(card, face).map_or([0; 8], |sp| {
            core::array::from_fn(|i| sp.cost[i].saturating_add(sp.additional[i]))
        });
        let mut life = 0u16;
        for (i, &prev) in flex.iter().take(idx).enumerate() {
            prev.apply(((choices >> (2 * i)) & 3) as u8, &mut committed, &mut life);
        }
        let legal = self
            .legal_codes(&dec)?
            .into_iter()
            .filter(|&c| class_of(c) == class::CHOOSE)
            .filter_map(|c| u8::try_from(arg_of(c)).ok().filter(|&o| o < pip.options()))
            .collect();
        Ok(Some((pip, committed, legal)))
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
