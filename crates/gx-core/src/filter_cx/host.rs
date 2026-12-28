//! `gx-core::filter_cx::host`: the source's host for a filter that reads it
//! ([`atom::HOST_REF`](gx_prog::filter::atom::HOST_REF); CR 301.5, 303.4, 608.2h).

use gx_prog::filter::{Filter, host_ref::HostRef};
use gx_state::store::{ObjRef, resolve};

/// The object `source` is attached to now or, once it left the battlefield, the
/// one it was last attached to (CR 608.2h), with its creature types (CR 205.3m,
/// 702.73a): as they are now, or as the host last had them when it left the battlefield
/// while the ability waited ([`departed_host`](crate::act::lki::departed_host); CR 608.2h).
/// [`HostRef::EMPTY`] when `f` does not read it, or the host is phased out. Test-only wrong
/// engines: the source itself, not its host; a host that left shares nothing.
pub(super) fn fill<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::ce::part::Program,
    f: &Filter,
    source: u32,
) -> HostRef {
    if !f.reads_host_ref() || source == 0 {
        return HostRef::EMPTY;
    }
    let host = if gx_state::mutant::on("host-ref-names-source") {
        source
    } else {
        match crate::act::lki::held_live_lki_host(g, None, source) {
            Some(h) => h.unwrap_or(0),
            None => match crate::trigger::attached_of(g.regions().slots, source) {
                0 => crate::act::lki::held_lki_host(g, None, source).unwrap_or(0),
                h => h,
            },
        }
    };
    let live = resolve(g.regions().slots, ObjRef::from_u32(host))
        .and_then(|si| gx_view::chars::get(v, usize::from(si)));
    let held = match live {
        Some(e) => Some((host, e)),
        None if gx_state::mutant::on("departed-host-types-unread") => None,
        None => crate::act::lki::departed_host(g),
    };
    let Some((host, e)) = held else {
        return HostRef::EMPTY;
    };
    let all = e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0;
    // Test-only wrong engine: the host's creature types are not read.
    let types = if gx_state::mutant::on("host-types-unread") {
        HostRef::EMPTY.creature_types
    } else {
        gx_view::chars::creature_types_of(prog, gx_view::chars::subtypes(prog, &e), all)
    };
    HostRef {
        obj: host,
        creature_types: types,
        name: 0,
        sig: 0,
    }
}
