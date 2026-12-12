//! `gx-core::replace::alike`: candidates whose order can change nothing.
//!
//! CR 616.1 has the affected player choose one effect after another. When every
//! candidate is the same ability under the same controller, and none carries a
//! state of its own, each choice leads to the same game, so the first one
//! applies and nobody is asked (07 "Replace frame step").

use super::{Bits, EmitStore, NIL, ReplIndex, View, controller_of, repl_index, slot_of};
use gx_view::repl_index::{flags, routine};

/// Whether a routine's result is a function of the event, the source's card
/// and the source's controller alone. The others spend something of their
/// source: a shield row, a counter, the source itself.
fn stateless(id: u16) -> bool {
    matches!(
        routine::form(id),
        routine::DROP
            | routine::PREVENT
            | routine::MULTIPLY
            | routine::ADD
            | routine::REDIRECT
            | routine::REPEAT
            | routine::GAIN_INSTEAD
            | routine::EXILE_RIDER
            | routine::ZONE_REPL
    )
}

/// Whether the candidates `sub` (two or more) are one ability several times
/// over: equal entries but for their source, whose sources are the same card
/// under the same controller; mandatory, not for one use, and [`stateless`].
#[cold]
#[inline(never)]
pub(super) fn all<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    sub: &Bits,
) -> bool {
    // The wrong engine orders no two effects, whatever they are.
    if gx_state::mutant::on("replacements-never-ordered") {
        return true;
    }
    let mut m = *sub;
    let Some(i) = repl_index::first(&m) else {
        return false;
    };
    repl_index::remove(&mut m, i);
    let e = idx.entry(i);
    if e.shield != NIL || e.flags() & (flags::OPTIONAL | flags::ONCE) != 0 || !stateless(e.routine)
    {
        return false;
    }
    let Some(whose) = origin(g, ch, e.source) else {
        return false;
    };
    while let Some(j) = repl_index::first(&m) {
        repl_index::remove(&mut m, j);
        let mut o = idx.entry(j);
        let source = core::mem::replace(&mut o.source, e.source);
        if o != e || origin(g, ch, source) != Some(whose) {
            return false;
        }
    }
    true
}

/// The card and the controller of the object at `source`.
fn origin<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, source: u32) -> Option<(u16, u8)> {
    let si = slot_of(g, source)?;
    let card = g.regions().slots.get(si)?.card;
    Some((card, controller_of(g, ch, source)?))
}
