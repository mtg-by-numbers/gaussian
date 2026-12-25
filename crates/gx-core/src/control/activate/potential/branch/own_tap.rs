//! `gx-core::control::activate::potential::branch::own_tap`: a size that counts untapped permanents,
//! read for the mana of a source whose own `{T}` it counts (CR 601.2h, 602.2b, 605.3b, 604.3).
//!
//! The amount is read as the ability resolves, once its cost is paid: the source is tapped then, and
//! each such count is one less.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_state::event::emit::Regions;
use gx_state::store::d06_layers::{CeEntry, ChEntry};
use gx_state::zone::status;
use gx_view::ce::{self, part::COUNT_UNTAPPED, part::Op, part::Part};
use gx_view::chars;
use gx_view::derive::{Program, View};

use crate::control::combat::{counted, own_size};

/// The source whose `{T}` is paid, where some size counts what is untapped; else nothing.
#[derive(Clone, Copy)]
pub(super) struct OwnTap<'a>(Option<(ChEntry, &'a dyn Program)>);

impl<'a> OwnTap<'a> {
    /// `me` is the source, if it costs `{T}`.
    pub(super) fn of(
        v: &View<'_>,
        prog: &'a dyn Program,
        r: &Regions<'_, impl ?Sized>,
        me: Option<u16>,
    ) -> Self {
        // Engine point (wrong): the source is counted as it is before its cost.
        if !ce::status_scoped(v) || gx_state::mutant::on("mana-count-own-tap-unread") {
            return Self(None);
        }
        Self(me.and_then(|me| {
            let at = usize::from(me);
            let up = r.slots.get(at)?.status & status::TAPPED == 0;
            let e = chars::get(v, at).filter(|_| up)?;
            // Beside an effect that sets, doubles or switches a size, a lower count need not show.
            let linear = |e: CeEntry| {
                let of = |p: Part| match p.op {
                    Op::ModPt | Op::ModPtCount => true,
                    Op::SetPtCount => own_size(&e, &p),
                    Op::RemoveAll => false,
                    op => !op.is_pt_op(),
                };
                prog.part(e.routine, e.part).is_some_and(of)
            };
            ce::entries(v).all(linear).then_some((e, prog))
        }))
    }

    /// Makes `e`, the object in slot `si`, what it is once the source is tapped.
    // Asked of every object a mana ability counts: one test where no size counts what is untapped.
    #[inline(always)]
    pub(super) fn lower(&self, v: &View<'_>, si: usize, e: &mut ChEntry) {
        if let Some((me, prog)) = &self.0 {
            lower(v, (me, *prog), si, e);
        }
    }
}

/// [`OwnTap::lower`] where the `{T}` of `me` may count.
#[cold]
#[inline(never)]
fn lower(v: &View<'_>, (me, prog): (&ChEntry, &dyn Program), si: usize, e: &mut ChEntry) {
    for x in ce::entries(v).filter(|x| usize::from(x.src as u16) == si) {
        let part = prog.part(x.routine, x.part);
        let counts = |p: &Part| {
            p.op.is_pt_count()
                && p.arg & !(0xffff | 3 << 16) == COUNT_UNTAPPED
                && p.ext == 0
                && own_size(&x, p)
                && counted(p.arg, me, Some(e.controller()))
        };
        if let Some(p) = part.filter(counts) {
            e.power = e.power.saturating_sub(p.p);
            e.toughness = e.toughness.saturating_sub(p.t);
        }
    }
}
