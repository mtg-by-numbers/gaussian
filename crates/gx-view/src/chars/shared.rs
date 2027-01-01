//! `gx-view::chars::shared`: whether an object has something in common with some object of a set (CR
//! 109.3, 201.2a, 205.3), for a filter that says "with the same name as a card in your graveyard" or
//! "that doesn't share a creature type with a creature you control". The set is a packed count
//! ([`count`](super::count)), walked again for each object asked: it holds no list and has no limit.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row
//! in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::count::{self, Whose};
use super::{ChEntry, Facts, ch_flag, creature_types_of, sig_of, subtypes};
use crate::ce::{linked, part::Program};
use crate::derive::View;
use gx_prog::count::set_link;
use gx_prog::filter::host_ref::{share, share_type};
use gx_prog::filter::operand::kind;
use gx_prog::filter::{Operand, atom, sig};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

/// The land bit of a card-type mask (02-signature bit order).
const LAND: u16 = 1 << 8;

/// Whether `e`, the object in slot `own` or one that is gone, has the property `o.prop` ([`share`]) in
/// common with an object of the set `o` names for `who`, itself left out when `o` says "another"
/// ([`kind::OTHERS`]). The cards exiled with the source are
/// read by their link ([`kind::LINKED`]): `asker` is that source and the origin of its ability
/// ([`linked::Asker`]).
pub fn with_set(
    prog: &dyn Program,
    f: &Facts<'_>,
    v: &View<'_>,
    (own, e): (Option<usize>, &ChEntry),
    (o, who, asker): (&Operand, Whose, (u32, u32)),
) -> bool {
    if o.reg == kind::LINKED {
        return with_linked(prog, f, v, e, (o, asker));
    }
    let left_out = own.filter(|_| o.reg == kind::OTHERS);
    let mut any = false;
    count::each(prog, f, v, (o.arg, o.ext), who, |si, m| {
        any |= Some(si) != left_out && in_common(prog, o.prop, e, m);
    });
    any
}

/// [`with_set`] of the cards exiled with `source` by an ability of `origin` (CR 607.2a, 607.5).
fn with_linked(
    prog: &dyn Program,
    f: &Facts<'_>,
    v: &View<'_>,
    e: &ChEntry,
    (o, (source, origin)): (&Operand, (u32, u32)),
) -> bool {
    let shares = |si: usize| super::get(v, si).is_some_and(|m| in_common(prog, o.prop, e, &m));
    // Engine point (CR 607.2a): wrong, every card in exile is one of them.
    if gx_state::mutant::on("linked-set-is-all-exile") {
        let exiled = |s: &Slot| s.zone == zone::exile(f.n);
        let mut all = f.slots.iter().enumerate();
        return all.any(|(si, s)| exiled(s) && shares(si));
    }
    let by = linked::Asker {
        source,
        link: set_link(o.arg).into(),
        origin,
    };
    linked::cards((f.slots, f.links, f.links_free, f.n), by).any(|c| shares(usize::from(c.slot)))
}

/// Whether `a` and `b` have `property` in common.
pub(super) fn in_common(prog: &dyn Program, property: u8, a: &ChEntry, b: &ChEntry) -> bool {
    let bits = |at: u32, bits: u32| {
        let of = |e: &ChEntry| (sig_of(e) >> at) as u32 & bits;
        of(a) & of(b) != 0
    };
    match property {
        share::COLOUR => bits(sig::COLOURS, atom::SHARED_COLOURS),
        share::CARD_TYPE => bits(sig::TYPES, atom::SHARED_TYPES),
        share::NAME => gx_prog::table::name::shares(a.name, b.name),
        share::CREATURE_TYPE => {
            let of = |e: &ChEntry| {
                let all = e.flags & ch_flag::ALL_CREATURE_TYPES != 0;
                creature_types_of(prog, subtypes(prog, e), all)
            };
            share_type(&of(a), &of(b))
        }
        share::LAND_TYPE => {
            let land = |id: u16| prog.subtype_types(id) & LAND != 0;
            let theirs = subtypes(prog, b);
            let mut mine = subtypes(prog, a).into_iter();
            mine.any(|id| id != 0 && land(id) && theirs.contains(&id))
        }
        _ => false,
    }
}
