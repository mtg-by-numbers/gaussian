//! `gx-core::exec` `RESOLVED dst, idx` (CR 603.7h, 400.7): the record of how
//! many times a face's ability has resolved this turn, for "if this is the
//! second time this ability has resolved this turn".
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md) (op catalogue).
//!
//! The routine runs it once, first, as the ability resolves: it counts the
//! rows of `RESOLVED + idx` holding the tag of the source
//! ([`resolutions`]), writes this resolution's row (one `LinkSet`, owned
//! by the ability on the stack, live while its op runs: a `LinkSet` needs a live
//! owner and the source may be gone, CR 113.7a; keyed by owner, id and value
//! with `LINK_BY_VALUE`) and sets `dst` to the count plus this one. The turn
//! sweep frees the rows. Cost: nothing for a program without the op; one pass
//! over the used link rows for one with it.
//!
//! Declared by `route.rs` with `#[path]`.

use gx_prog::op::Ctx;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::Source;

use super::super::{Exec, ExecError, live};
use super::At;
use crate::marks::link::{ONCE_TAKEN_N, RESOLVED, RESOLVED_ORIGIN};

impl Exec<'_> {
    /// `RESOLVED dst, #idx`.
    pub(super) fn resolved_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let [dst, i, _] = ins.args;
        let idx = Self::imm(i);
        if idx >= u16::from(ONCE_TAKEN_N) {
            return Err(ExecError::Operand { pc, op: ins.op });
        }
        let source = self
            .ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        // CR 607.5: an ability the source has from another card counts apart from its own.
        let origin = crate::marks::origin(
            &g.regions(),
            self.stack_obj,
            crate::marks::link::LINK_ORIGIN,
        );
        let before = u32::from(resolutions(g, (source, origin), idx as u8));
        // Wrong on purpose under a mutant: the resolution is never written
        // down, so the ability is always on its first.
        let skip = gx_state::mutant::on("resolutions-not-written");
        // CR 113.7a: the resolving ability owns the row, not its source.
        let owner = if self.stack_obj != 0 {
            self.stack_obj
        } else {
            source
        };
        // CR 400.7: an owner that is not live cannot have a row.
        if !skip && live(g, owner).is_some() {
            let value = crate::trigger::link::tag(source);
            let ev = Event::new(K::LinkSet, 1)
                .with_a(owner)
                .with_b(u32::from(RESOLVED + idx) | (u32::from(value) << 16))
                .with_cause(gx_state::event::emit::LINK_BY_VALUE);
            self.stage(ev, pc)?;
            self.stage_origin(owner, (RESOLVED_ORIGIN, origin), pc)?;
        }
        self.set(dst, before + 1);
        Ok(())
    }
}

/// How many times the ability at index `idx` of `source`'s face has resolved
/// this turn (CR 603.7h): the live rows of `RESOLVED + idx` holding the tag of
/// `source`, one for each resolution, whose owner came from the card `origin`
/// says (CR 607.5). The owners are the abilities that resolved, long gone, so a
/// source that left and came back is another object with none (CR 400.7). One
/// bitmap test when the pool holds no row at all, else one pass over the used rows.
fn resolutions<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    (source, origin): (u32, u32),
    idx: u8,
) -> u16 {
    if idx >= ONCE_TAKEN_N {
        return 0;
    }
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    let (id, want) = (RESOLVED + u16::from(idx), crate::trigger::link::tag(source));
    // Wrong on purpose under a mutant: every source shares one count.
    let any = gx_state::mutant::on("resolutions-shared-by-sources");
    let n = crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|rec| rec.link == id && (any || rec.value == want))
        // Engine point (CR 607.5): wrong, a gained ability counts the resolutions of the source's own.
        .filter(|rec| {
            crate::marks::origin(&r, rec.owner, RESOLVED_ORIGIN) == origin
                || gx_state::mutant::on("gained-resolutions-shared-with-own")
        })
        .count();
    u16::try_from(n).unwrap_or(u16::MAX)
}
