//! `gx-core::filter_cx::event_ref`: the object a trigger's event is about, with its creature
//! types and its name, for a filter that compares them ([`atom::HOST_REF`](gx_prog::filter::atom::HOST_REF)
//! values 2 and 5; CR 201.2a, 205.3m, 603.2, 608.2h), and the object a routine's register holds
//! in its place ([`fill_held`]).

use gx_prog::filter::{Filter, host_ref::HostRef};
use gx_state::store::{ObjRef, resolve};
use gx_view::chars;

/// The first member of the resolving trigger's event group and its creature types: as it is
/// now while it is on the battlefield, else as the group's held last-known row has it (CR 603.10a,
/// 608.2h); [`HostRef::EMPTY`] when `f` does not read it or no row is held. Test-only wrong
/// engines: the types are not read; the held row is not (a creature that died shares nothing).
pub(super) fn fill<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::ce::part::Program,
    f: &Filter,
    q: u32,
) -> HostRef {
    if !f.reads_event_ref() || gx_state::mutant::on("event-ref-types-unread") {
        return HostRef::EMPTY;
    }
    let at = if q == 0 {
        crate::act::lki::resolving_group(g)
    } else {
        let r = g.regions();
        resolve(r.slots, ObjRef::from_u32(q))
            .and_then(|si| {
                gx_state::event::emit::ability_group(r.slots, r.choices, usize::from(si))
            })
            .map(|(at, _)| at)
    };
    let Some(at) = at else {
        return HostRef::EMPTY;
    };
    let Some((first, _)) = crate::trigger::held::group_run(g.regions().targets, at) else {
        return HostRef::EMPTY;
    };
    let Some(obj) = crate::exec::Exec::group_member_at(g, first) else {
        return HostRef::EMPTY;
    };
    let live = crate::act::lki::here(g, Some(at), obj.to_u32()).and_then(|si| chars::get(v, si));
    let e = match live {
        Some(e) => e,
        None if gx_state::mutant::on("event-ref-held-unread") => return HostRef::EMPTY,
        None => match crate::act::lki::held_lki(g, Some(at), obj.to_u32()) {
            Some(e) => e,
            None => return HostRef::EMPTY,
        },
    };
    of(prog, obj.to_u32(), &e)
}

/// Object `obj` as entry `e` has it, with its creature types and its name.
pub(super) fn of(
    prog: &dyn gx_view::ce::part::Program,
    obj: u32,
    e: &gx_state::store::d06_layers::ChEntry,
) -> HostRef {
    let all = e.flags & chars::ch_flag::ALL_CREATURE_TYPES != 0;
    HostRef {
        obj,
        creature_types: chars::creature_types_of(prog, chars::subtypes(prog, e), all),
        name: e.name,
        sig: u128::from_le_bytes(e.signature) as u32,
    }
}

/// Fills `fx.event_ref` with the object register `r` of `regs` holds, for a filter that compares
/// with it ([`Filter::held_register`]; CR 608.2c): as it is now, else as the resolving object's
/// group `held` has it (CR 608.2h). A dead register, or an object nothing is known of, shares
/// nothing.
pub(crate) fn fill_held<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    (v, prog): (&gx_view::derive::View<'_>, &dyn gx_view::ce::part::Program),
    f: &Filter,
    fx: &mut gx_prog::filter::FilterCx,
    (regs, dead, held): (&[u32], u8, Option<u16>),
) {
    let Some(r) = f.held_register() else {
        return;
    };
    fx.event_ref = HostRef::EMPTY;
    let gone = dead.checked_shr(r as u32).unwrap_or(0) & 1 != 0;
    let Some(&obj) = regs.get(r).filter(|_| !gone) else {
        return;
    };
    // Engine point (CR 608.2c): wrong, the object the routine holds is not read.
    if gx_state::mutant::on("held-object-unread") {
        return;
    }
    let live = crate::act::lki::here(g, held, obj).and_then(|si| chars::get(v, si));
    if let Some(e) = live.or_else(|| crate::act::lki::held_lki(g, held, obj)) {
        fx.event_ref = of(prog, obj, &e);
        // Engine point (CR 400.7, 608.2c): wrong, the held object is not the same object.
        if gx_state::mutant::on("held-identity-unread") {
            fx.event_ref.obj = 0;
        }
    }
}
