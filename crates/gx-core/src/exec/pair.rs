//! `gx-core::exec` `DESIGNATE obj, DESIGNATE_PAIR, partner` (CR 702.95b, 702.95c): two creatures
//! are paired.
//!
//! One `LinkSet` of `marks::link::PAIRED` on `obj`, holding the tag of `partner`. None when either
//! is gone, phased out, no creature, not controlled by the ability's controller (CR 702.95c) or paired
//! already (CR 702.95d) as this happens. `control::pairs` frees the row as the pair ends.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.

use super::super::{Exec, ExecError, derive_err, live};
use crate::facts::pair_cells;
use crate::marks::link;
use gx_prog::op::Ctx;
use gx_prog::subtype_kinds::ty;
use gx_state::event::emit::link_tag;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::{self, status};
use gx_view::chars::{self, pairs};
use gx_view::derive::{Buffer, Source, ViewId};

impl Exec<'_> {
    /// Pairs the creatures `a` and `b` (module doc).
    pub(super) fn pair<G, D>(
        &mut self,
        g: &mut G,
        d: &mut D,
        (a, b): (u32, u32),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G: EmitStore + Source,
        D: Buffer,
    {
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let seat = self.ctx_of(Ctx::Controller) as u8;
        let (Some(sa), Some(sb)) = (live(g, a), live(g, b)) else {
            return Ok(());
        };
        let v = d.view();
        let r = g.regions();
        let fits = |si: usize, o: u32| {
            let field = (r.slots.get(si)).is_some_and(|s| {
                s.zone == zone::battlefield(r.n) && s.status & status::PHASED_OUT == 0
            });
            let yours = chars::get(&v, si)
                .is_some_and(|e| e.controller() == seat && chars::types(&e) & ty::CREATURE != 0);
            field && yours && pairs::partner(pair_cells(&r), o) == 0
        };
        if sa == sb || !fits(sa, a) || !fits(sb, b) {
            return Ok(());
        }
        let w = u32::from(link::PAIRED) | u32::from(link_tag(b)) << 16;
        self.stage(Event::new(K::LinkSet, 0).with_a(a).with_b(w), pc)
    }
}
