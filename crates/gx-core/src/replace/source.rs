//! `gx-core::replace::source`: reads of a damage source for a replacement's
//! source clause (CR 109.2c, 205.3, 615.2).

use gx_prog::op;
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::View;
use gx_view::repl_index::filter;

use super::slot_of;

/// Whether object `v` is on the battlefield now (only the wrong engine of CR 109.2c asks).
#[cold]
#[inline(never)]
pub(super) fn on_battlefield<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> bool {
    let Some(si) = slot_of(g, v) else {
        return false;
    };
    let r = g.regions();
    r.slots
        .get(si)
        .is_some_and(|s| s.zone == zone::battlefield(r.n))
}

/// Held last-known information for departed damage source `obj`
/// (CR 113.7a, 608.2h, 615.1).
fn source_lki<G: EmitStore + ?Sized>(
    g: &mut G,
    obj: u32,
) -> Option<gx_state::store::d06_layers::ChEntry> {
    // Scoped wrong engine (CR 113.7a, 608.2h, 615.1): a departed
    // damage source never falls back to its held LKI row.
    if gx_state::mutant::on("source-lki-ignored") {
        return None;
    }
    crate::act::held_lki(g, None, obj)
}

/// Characteristics of damage source `obj`: live `chars` when it resolves,
/// else the last-known information held by the resolving stack ability when
/// the source has left its zone (CR 113.7a, 608.2h, 615.1).
pub(super) fn source_chars<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    obj: u32,
) -> Option<gx_state::store::d06_layers::ChEntry> {
    crate::act::lki::here(g, None, obj)
        .and_then(|si| chars::get(ch, si))
        .or_else(|| source_lki(g, obj))
}

/// Held last-known entry of damage source `obj` that has left the battlefield
/// or the stack (or whose slot is gone or in another zone) (CR 113.7a, 608.2h,
/// 609.7): it is read as it last existed, not as the card it is now. `None`
/// for a source on either zone, a seat, or one with no held entry.
#[cold]
#[inline(never)]
pub(super) fn departed_chars<G: EmitStore + ?Sized>(
    g: &mut G,
    obj: u32,
) -> Option<gx_state::store::d06_layers::ChEntry> {
    if let Some(si) = crate::act::lki::here(g, None, obj) {
        let r = g.regions();
        let z = r.slots.get(si)?.zone;
        if z == zone::battlefield(r.n) || z == zone::stack(r.n) {
            return None;
        }
    }
    source_lki(g, obj)
}

/// Last-known controller of departed damage source `obj` (CR 113.7a, 608.2h, 615.1).
#[cold]
#[inline(never)]
pub(super) fn lki_controller<G: EmitStore + ?Sized>(g: &mut G, obj: u32) -> Option<u8> {
    source_lki(g, obj).map(|e| e.controller())
}

/// Whether `obj` is a creature with none of subtype `subtype` (CR 205.3,
/// 615.2, 113.7a, 608.2h): the source clause of a created prevention, "a
/// non-Spider creature", reading last-known characteristics if the source
/// left its zone.
#[cold]
#[inline(never)]
pub(super) fn non_subtype_creature<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ch: &View<'_>,
    obj: u32,
    subtype: u16,
) -> bool {
    let Some(e) = source_chars(g, ch, obj) else {
        return false;
    };
    chars::types(&e) & crate::control::combat::ty::CREATURE != 0
        && (!chars::has_subtype(prog, &e, subtype)
            || gx_state::mutant::on("shield-subtype-not-rechecked"))
}

/// Wrong engine `created-shield-any-source` (CR 615.1, 611.2c): a created
/// shield that names the object it recorded passes every damage source.
#[cold]
#[inline(never)]
pub(super) fn recorded_ignored(e: &gx_state::store::d07_replacement::ReplEntry) -> bool {
    e.source_filter == filter::SELF
        && gx_view::repl_index::routine::form(e.routine) == gx_view::repl_index::routine::SHIELD
        && gx_state::mutant::on("created-shield-any-source")
}

/// Whether damage source `obj` is a creature, in whatever zone it is or as it
/// last existed (CR 113.7a, 608.2h, 609.7c, 615.1): "damage dealt by
/// creatures" reads a creature card off the battlefield as well as a creature
/// permanent or a departed source's held LKI.
#[cold]
#[inline(never)]
pub(super) fn creature<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, obj: u32) -> bool {
    source_chars(g, ch, obj)
        .is_some_and(|e| chars::types(&e) & crate::control::combat::ty::CREATURE != 0)
}

/// Whether damage source `obj` passes a quality source filter `f`, in
/// whatever zone it is or as it last existed (CR 113.7a, 608.2h, 609.7c,
/// 615.1): a colour (CR 105.2, [`filter::COLOUR_W`] to [`filter::COLOUR_G`])
/// or an artifact ([`filter::ARTIFACT`]); `None` for any other filter.
#[cold]
#[inline(never)]
pub(super) fn quality<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    f: u16,
    obj: u32,
) -> Option<bool> {
    let test = |e: &gx_state::store::d06_layers::ChEntry| match filter::colour_bit(f) {
        Some(bit) => chars::colours(e) & bit != 0,
        None => chars::types(e) & crate::control::combat::ty::ARTIFACT != 0,
    };
    if filter::colour_bit(f).is_none() && f != filter::ARTIFACT {
        return None;
    }
    // Scoped wrong engine (scenario mutant `SourceQualityIgnored`): the
    // colour or artifact clause passes every source.
    if gx_state::mutant::on("source-quality-ignored") {
        return Some(true);
    }
    Some(source_chars(g, ch, obj).is_some_and(|e| test(&e)))
}

/// The land bit of `chars::types` (CR 305).
const LAND: u16 = 1 << 8;

/// Whether the choice of `chosen` stood for the departed object `src`, which now deals the damage
/// (CR 609.7a, 609.7b, 603.10a). An object that had left could be chosen only because something on the
/// stack or waiting still referred to it, and the choice then names the card where it lies (`control::choose::mixed`).
/// So `src` is an earlier object of the same card (CR 400.7), and the card was no permanent and no spell
/// when it was chosen: that would have been a choice of the permanent or the spell itself.
#[cold]
#[inline(never)]
fn stood_for<G: EmitStore + ?Sized>(g: &mut G, chosen: u32, src: u32) -> bool {
    use gx_state::zone::status::{COPY, TOKEN};
    let (c, o) = (ObjRef::from_u32(chosen), ObjRef::from_u32(src));
    // Later incarnations count up: a card that came back after the choice is a new object, not the
    // one that was chosen.
    let age = c.incarnation.wrapping_sub(o.incarnation);
    // Engine point (CR 609.7a): wrong, only the card as it was chosen is the source.
    if src < crate::exec::SEAT_LIMIT
        || c.slot != o.slot
        || age == 0
        || age > u16::MAX / 2
        || gx_state::mutant::on("shield-forgets-whom-the-choice-stood-for")
    {
        return false;
    }
    let r = g.regions();
    let itself = |z: u8| z == zone::battlefield(r.n) || z == zone::stack(r.n);
    // A token, a copy or an ability may have taken the slot of something else.
    let Some(s) = r
        .slots
        .get(usize::from(c.slot))
        .filter(|s| s.stack_source == 0 && s.status & (TOKEN | COPY) == 0)
    else {
        return false;
    };
    if s.incarnation == c.incarnation {
        return !itself(s.zone);
    }
    // The card has moved on since it was chosen. What it was then is known by the last-known-information
    // row of `src`, when it was the first thing `src` became.
    let first = zone::next_incarnation(o.incarnation) == c.incarnation;
    first
        && r.lki
            .iter()
            .enumerate()
            .any(|(k, l)| l.old == src && !zone::bit(r.lki_free, k) && !itself(l.to))
}

/// Whether damage source `src` is the one the chosen-source shield or body row
/// `shield` names (CR 615.6, 400.7), or the departed one it stands for ([`stood_for`]), and still has a property the row asks for
/// (CR 615.9, 609.7b): else nothing is prevented and the shield is not used.
pub(super) fn chosen<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    shield: u16,
    src: u32,
) -> bool {
    if shield == gx_view::repl_index::NIL {
        return false;
    }
    let Some(sh) = g.regions().shields.get(usize::from(shield)).copied() else {
        return false;
    };
    // A body row has its maker as its source: it keeps the chosen one, and nothing it is asked again.
    let (it, props) = if sh.flags & gx_state::event::emit::shield_flag::BODY != 0 {
        (sh.recipient, 0)
    } else {
        let props = (sh.source_filter >> op::SHIELD_PROPS_SHIFT) as u8;
        (sh.source, props)
    };
    if it == 0 || (it != src && !stood_for(g, it, src)) {
        return false;
    }
    // Wrong engine (debug builds only): the source's properties are not
    // rechecked as the damage would be dealt.
    if props == 0 || gx_state::mutant::on("chosen-source-shield-keeps-no-properties") {
        return true;
    }
    source_chars(g, ch, src).is_some_and(|e| {
        let types = chars::types(&e);
        chars::colours(&e) & props & op::SHIELD_PROP_COLOURS != 0
            || (props & op::SHIELD_PROP_ARTIFACT != 0
                && types & crate::control::combat::ty::ARTIFACT != 0)
            || (props & op::SHIELD_PROP_LAND != 0 && types & LAND != 0)
    })
}
