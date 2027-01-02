//! `gx-core::filter_cx::source_ref`: the ability's source with its creature types, for a filter
//! that compares them ([`atom::HOST_REF`](gx_prog::filter::atom::HOST_REF) value 4; CR 205.3m,
//! 608.2h).

use gx_prog::filter::{Filter, host_ref::HostRef};
use gx_state::store::{ObjRef, resolve};
use gx_view::chars;

/// The source `source` and its creature types: as it is now while its object exists, else as
/// the resolving ability's held last-known row has it (CR 608.2h); [`HostRef::EMPTY`] when `f`
/// does not read it or none is held. Test-only wrong engines: the types are not read; the
/// held row is not (a source that left shares nothing).
pub(crate) fn fill<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::ce::part::Program,
    f: &Filter,
    source: u32,
    q: u32,
) -> HostRef {
    if !f.reads_source_ref() || source == 0 || gx_state::mutant::on("source-ref-types-unread") {
        return HostRef::EMPTY;
    }
    let live = crate::act::lki::source_here(g, (None, q), source).and_then(|si| chars::get(v, si));
    let e = match live {
        Some(e) => e,
        None if gx_state::mutant::on("source-ref-held-unread") => return HostRef::EMPTY,
        None => {
            let from_q = (q != 0)
                .then(|| resolve(g.regions().slots, ObjRef::from_u32(q)))
                .flatten()
                .and_then(|qsi| crate::act::ability_source_lki(g, usize::from(qsi), source));
            match from_q.or_else(|| crate::act::lki::held_source_lki(g, source)) {
                Some(e) => e,
                None => return HostRef::EMPTY,
            }
        }
    };
    let all = e.flags & chars::ch_flag::ALL_CREATURE_TYPES != 0;
    HostRef {
        obj: source,
        creature_types: chars::creature_types_of(prog, chars::subtypes(prog, &e), all),
        name: e.name,
        sig: u128::from_le_bytes(e.signature) as u32,
    }
}
