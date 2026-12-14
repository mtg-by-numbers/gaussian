//! `gx-core::exec::mid_sba`: the wrong engine `state-actions-between-instructions`
//! (CR 704.4): a `DRAW` first runs the toughness 0 check, as if the resolving
//! routine paused for a state-based check. The one call site is behind `mutant::on`.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::chars;
use gx_view::derive::{Buffer, Source, ViewId};

use super::{Exec, ExecError, derive_err};
use crate::control::combat::ty;

impl Exec<'_> {
    /// Puts every creature of toughness 0 or less into its owner's graveyard,
    /// in a batch of its own, right now.
    pub(super) fn sweep_dead_creatures<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.flush::<J, L, G>(g, d, log, pc)?;
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let n = g.regions().n;
        let mut dead = [0u32; 16];
        let mut found = 0;
        {
            let r = g.regions();
            let v = d.view();
            for (si, s) in r.slots.iter().enumerate() {
                if s.zone != zone::battlefield(n) {
                    continue;
                }
                let Some(e) = chars::get(&v, si) else {
                    continue;
                };
                let o = ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                };
                if chars::types(&e) & ty::CREATURE != 0
                    && e.toughness <= 0
                    && let Some(w) = dead.get_mut(found)
                {
                    *w = o.to_u32();
                    found += 1;
                }
            }
        }
        for &o in dead.iter().take(found) {
            let owner = g
                .regions()
                .slots
                .get(usize::from(ObjRef::from_u32(o).slot))
                .map_or(0, |s| s.owner() as usize);
            self.stage(
                Event::zone_move(
                    0,
                    o,
                    pack_dest(zone::graveyard(owner), Pos::Top),
                    Cause::Sba,
                ),
                pc,
            )?;
        }
        self.flush::<J, L, G>(g, d, log, pc)
    }
}
