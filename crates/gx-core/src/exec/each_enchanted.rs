//! `gx-core::exec::each_enchanted`: the `GET`s of a Curse's player, the one an
//! Aura that enchants a player is attached to (CR 303.4, 701.3a, 702.5d).
//!
//! `ENCHANTED_PLAYER` reads the seat a source is attached to; `ATTACKS_ENCHANTED`
//! reads whether a seat controls a creature attacking that player, for "each
//! opponent attacking that player" (CR 508.1b): one pass over the combat rows.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::control::combat::{is, n_rows, row};
use gx_prog::filter::prop;
use gx_state::event::EmitStore;
use gx_state::event::emit::{combat_role, host_seat};
use gx_state::store::ObjRef;
use gx_view::chars;
use gx_view::derive::{Buffer, DeriveError, PullCx, Source, ViewId};

/// The seat the Aura `source` (an `ObjRef` word) is attached to now or was as
/// it left the battlefield (CR 113.7a, 303.4, 608.2h).
fn host_of<G: EmitStore + ?Sized>(g: &mut G, source: u32) -> Option<u8> {
    let slots = g.regions().slots;
    if let Some(si) = gx_state::store::resolve(slots, ObjRef::from_u32(source)) {
        return host_seat(slots.get(usize::from(si))?.attached);
    }
    if crate::act::lki::departed_host_attached_lost() {
        return None;
    }
    host_seat(crate::act::lki::top_source_lki_row(g, source)?.attached)
}

/// `GET` of `ENCHANTED_PLAYER` and `ATTACKS_ENCHANTED` for the operand `v`
/// when `p` is one: `Some(value)`, else `None` for any other property. `stack_obj`
/// is the resolving ability, whose source is the Aura.
pub(super) fn get<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    derive: &mut PullCx<'_>,
    (v, p, stack_obj): (u32, u8, u32),
) -> Result<Option<Option<u32>>, DeriveError>
where
    G::Derived: Buffer,
{
    if p == prop::ENCHANTED_PLAYER {
        // Engine point (CR 303.4, 701.3a): wrong, "enchanted player" is the Aura's controller.
        if gx_state::mutant::on("enchanted-read-is-controller") {
            let slots = g.regions().slots;
            let si = gx_state::store::resolve(slots, ObjRef::from_u32(v));
            return Ok(Some(
                si.and_then(|i| slots.get(usize::from(i)))
                    .map(|s| u32::from(s.controller())),
            ));
        }
        return Ok(Some(host_of(g, v).map(u32::from)));
    }
    if p != prop::ATTACKS_ENCHANTED {
        return Ok(None);
    }
    let src = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(stack_obj))
        .and_then(|si| g.regions().slots.get(usize::from(si)))
        .map_or(0, |s| s.stack_source);
    let Some(host) = host_of(g, src) else {
        return Ok(Some(Some(0)));
    };
    // Engine point (CR 508.1b): wrong, every opponent attacks that player.
    if gx_state::mutant::on("opponents-attacking-ignored") {
        return Ok(Some(Some(1)));
    }
    derive.pull(&*g, d, ViewId::Chars)?;
    let view = d.view();
    let attacking = (0..n_rows(g)).any(|i| {
        let Some(c) = row(g, i) else { return false };
        let slot = usize::from(ObjRef::from_u32(c.obj).slot);
        is(g, &c, combat_role::ATTACKER)
            && (c.target == u32::from(host))
            && chars::controller_at(&view, slot) == u8::try_from(v).ok()
    });
    Ok(Some(Some(u32::from(attacking))))
}
