//! `gx-core::control::cast::paid_object`: the object a cost took, for as long
//! as the spell or ability whose text refers to it is on the stack (CR 400.7j,
//! 609.7a, 707.10).
//!
//! The number such a text reads is written as the object is paid
//! ([`super::paid_cost`], `activate::costs::power_x`); [`write`] adds which
//! object it was, as one `marks::link::PAID_OBJECT` row of the spell or
//! ability, inside the same undo mark. A choice of a source of damage reads the
//! rows ([`tags`]), and a copy takes them over ([`rows`]).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::event::{Event, EventKind as K, Regions};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::{ObjRef, resolve};

use super::super::{Ctx, GameStore, StepError};
use crate::act::gone_token;
use crate::control::choose::departed::has_older;
use crate::marks::link::{GONE_CARD, GONE_LOOKS, PAID_OBJECT, tag};
use crate::marks::used_rows;

/// The row that says the text of stack object `on` refers to the paid object
/// with tag `paid`, in batch `b`: one row for each object.
pub(crate) fn row(on: u32, paid: u16, b: u16) -> Event {
    Event::new(K::LinkSet, b)
        .with_a(on)
        .with_b(u32::from(PAID_OBJECT) | u32::from(paid) << 16)
        .with_cause(gx_state::event::emit::LINK_BY_VALUE)
}

/// Whether the pool takes `want` more rows without taking one from another
/// record or from a paid object something on the stack still refers to. What is remembered of a
/// token that is gone (`act::gone_token`) is no such record: it gives way.
pub(crate) fn room<B: ?Sized>(r: &Regions<'_, B>, want: usize) -> bool {
    let rows = r.links.len();
    let used = || used_rows(r.links_free, rows).filter_map(|i| r.links.get(i));
    let free = rows.saturating_sub(used().count());
    let dead = |l: &&LinkedAbilityRecord| {
        matches!(l.link, GONE_CARD | GONE_LOOKS)
            || l.link == PAID_OBJECT && resolve(r.slots, ObjRef::from_u32(l.owner)).is_none()
    };
    free >= want || free + used().filter(dead).count() >= want
}

/// Writes that the text of the spell or ability `on` refers to the object in
/// `si`, as it is paid (CR 400.7j). A mana ability is never on the stack, so it
/// has no `on` (CR 605.3b). With no [`room`], or while an older token is remembered that the
/// tag fits as well, the row is left out and counted in `env.stalls`: the object is no choice
/// once it is gone, and the game goes on.
pub(in crate::control) fn write<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    on: ObjRef,
    si: usize,
) -> Result<(), StepError> {
    // Engine point (CR 609.7a): wrong, nobody remembers which object was paid.
    if on == ObjRef::NONE || gx_state::mutant::on("source-pick-forgets-a-paid-object") {
        return Ok(());
    }
    let Some(incarnation) = cx.g.regions().slots.get(si).map(|s| s.incarnation) else {
        return Ok(());
    };
    let paid = ObjRef {
        slot: si as u16,
        incarnation,
    };
    // The tag keeps four bits of the incarnation. What is still known of an older token of this slot
    // goes first if nothing names it; if something does, no row is written, for it would name that one.
    // Engine point (CR 609.7a, 400.7): wrong, the row names both.
    let prog = cx.env.derive.prog;
    if prog.rare() & gx_prog::rare::SOURCE_PICK != 0
        && !gx_state::mutant::on("source-pick-takes-one-token-for-another")
    {
        gone_token::settle::<J, L, G>((&mut *cx.g, &mut *cx.d, &mut *cx.log), prog)?;
        if has_older(&cx.g.regions(), paid.to_u32()) {
            cx.env.stalls = cx.env.stalls.saturating_add(1);
            return Ok(());
        }
    }
    if !room(&cx.g.regions(), 1) {
        cx.env.stalls = cx.env.stalls.saturating_add(1);
        return Ok(());
    }
    let b = cx.batch()?;
    cx.emit_with(&row(on.to_u32(), tag(paid.to_u32()), b), &[])?;
    Ok(())
}

/// The tags of the objects paid for stack object `on` that its text refers to.
pub(crate) fn rows<'a>(
    links: &'a [LinkedAbilityRecord],
    free: &'a [u32],
    on: u32,
) -> impl Iterator<Item = u16> + 'a {
    used_rows(free, links.len())
        .filter_map(|i| links.get(i))
        .filter(move |l| l.link == PAID_OBJECT && l.owner == on)
        .map(|l| l.value)
}

/// The tag of each paid object that the text of an object on the stack refers to
/// (`marks::link::tag`: its slot and the low four bits of the incarnation it had as it was paid).
pub(in crate::control) fn tags<'a>(
    slots: &'a [gx_state::store::d01_store_identity_zones::Slot],
    (links, free): (&'a [LinkedAbilityRecord], &'a [u32]),
    n: usize,
) -> impl Iterator<Item = u16> + 'a {
    let stack = gx_state::zone::stack(n);
    used_rows(free, links.len())
        .filter_map(|i| links.get(i))
        .filter(move |l| {
            l.link == PAID_OBJECT
                && resolve(slots, ObjRef::from_u32(l.owner))
                    .and_then(|i| slots.get(usize::from(i)))
                    .is_some_and(|s| s.zone == stack)
        })
        .map(|l| l.value)
}
