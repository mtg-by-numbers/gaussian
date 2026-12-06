//! `gx-core::replace::source`: reads of a damage source for a replacement's
//! source clause (CR 109.2c, 205.3, 615.2).

use gx_state::event::EmitStore;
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

/// Whether `obj` is a creature with none of subtype `subtype` (CR 205.3,
/// 615.2): the source clause of a created prevention, "a non-Spider
/// creature". A source that is not a creature, or that has left, is no
/// source this clause passes.
#[cold]
#[inline(never)]
pub(super) fn non_subtype_creature<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    ch: &View<'_>,
    obj: u32,
    subtype: u16,
) -> bool {
    let Some(si) = slot_of(g, obj) else {
        return false;
    };
    let Some(e) = chars::get(ch, si) else {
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

/// Whether damage source `obj` is a creature, in whatever zone it is
/// (CR 609.7c): "damage dealt by creatures" reads a creature card off the
/// battlefield as well as a creature permanent. A source that has left is no
/// creature.
#[cold]
#[inline(never)]
pub(super) fn creature<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, obj: u32) -> bool {
    slot_of(g, obj)
        .and_then(|si| chars::get(ch, si))
        .is_some_and(|e| chars::types(&e) & crate::control::combat::ty::CREATURE != 0)
}

/// Whether damage source `obj` passes a quality source filter `f`, in
/// whatever zone it is (CR 609.7c): a colour (CR 105.2,
/// [`filter::COLOUR_W`] to [`filter::COLOUR_G`]) or an artifact
/// ([`filter::ARTIFACT`]); `None` for any other filter. A source that has
/// left passes neither.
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
    Some(
        slot_of(g, obj)
            .and_then(|si| chars::get(ch, si))
            .is_some_and(|e| test(&e)),
    )
}
