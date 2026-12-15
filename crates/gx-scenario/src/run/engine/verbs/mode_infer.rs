//! `gx-scenario::run::engine::verbs::mode_infer`: which mode of a modal spell
//! a named target is legal for (CR 601.2b, 601.2c, 700.2a), so an adapter can
//! pick the one mode a fixture's target leaves.

use crate::dsl::Arg;
use crate::run::Refusal;
use crate::run::engine::{CoreEngine, Counts, Either, Game, Layout, ScenarioTape};
use gx_core::control::Ctx;
use gx_state::journal::Full;
use gx_state::store::ObjRef;
use gx_view::ce::part::Program as _;
use gx_view::derive::ViewId;

impl CoreEngine {
    /// The modes (from 0) of the spell `handle` is casting whose first target
    /// accepts `target` (a seat or an object handle), `seat` casting. `None`
    /// before a setup.
    pub fn modes_accepting(
        &mut self,
        seat: u8,
        handle: &str,
        target: &Arg,
    ) -> Option<Result<Vec<u32>, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.modes_accepting(seat, handle, target)),
            Some(Either::N4(g)) => Some(g.modes_accepting(seat, handle, target)),
            Some(Either::N8(g)) => Some(g.modes_accepting(seat, handle, target)),
            None => None,
        }
    }
}

impl<G: Layout> Game<G> {
    fn modes_accepting(
        &mut self,
        seat: u8,
        handle: &str,
        target: &Arg,
    ) -> Result<Vec<u32>, Refusal> {
        let slot = self.slot_of_card(handle)?;
        let Some(s) = self.g.regions().slots.get(slot as usize).copied() else {
            return Ok(Vec::new());
        };
        let value = match target {
            Arg::Seat(x) => Some(u32::from(x.0)),
            Arg::Handle(h) => self.live_slot(h).and_then(|i| {
                let inc = self.g.regions().slots.get(i)?.incarnation;
                Some(
                    ObjRef {
                        slot: i as u16,
                        incarnation: inc,
                    }
                    .to_u32(),
                )
            }),
            _ => None,
        };
        let Some(v) = value else {
            return Ok(Vec::new());
        };
        let me = ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        let specs = {
            let Some(spell) = self.prog.spell(s.card, s.face) else {
                return Ok(Vec::new());
            };
            let offsets = self.prog.mode_targets(spell.routine);
            let first = |m: usize| {
                offsets
                    .get(m)
                    .and_then(|&a| spell.targets.get(usize::from(a)))
            };
            let specs: Vec<_> = (0..usize::from(spell.modes).min(8))
                .map(|m| first(m).cloned())
                .collect();
            specs
        };
        let mask = self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            cx.pull(ViewId::Chars)?;
            cx.pull(ViewId::SbaCand)?;
            let colours = gx_core::target::source_colours(&mut cx, me)?;
            let mut out = 0u32;
            for (m, spec) in specs.iter().enumerate() {
                if let Some(spec) = spec
                    && gx_core::target::legal(&mut cx, spec, v, (seat, me), colours)?
                {
                    out |= 1 << m;
                }
            }
            Ok(out)
        })?;
        Ok((0..8).filter(|m| mask & (1 << m) != 0).collect())
    }
}
