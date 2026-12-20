//! `gx-core::replace::damage_amount`: the filters and qualifier of the static
//! damage replacements (M1P-8a; CR 614.1a, 615.1a, 616.1).
//!
//! - [`filter::CREATURE_YOU`], the source side of "a creature you control
//!   deals double damage": the damage source is a creature on the battlefield
//!   its entry's controller controls (CR 110.4).
//! - [`filter::OTHER_CREATURE_YOU`], the affected side of "other creatures you
//!   control": a creature on the battlefield that controller controls, not the
//!   entry's source itself.
//! - [`qual::NONCOMBAT`]: a `DamageDealt` row whose combat flag is clear
//!   (CR 120.2, 510.2).
//! - [`filter::HOST`], the affected side of "equipped creature" or
//!   "enchanted creature": the object the entry's source is attached to.
//!   Also the source side of "dealt by enchanted creature".
//!
//! Each is one early answer from the shared test it joins (`source_ok`,
//! `affected_ok`, `qual_ok`); any other code answers `None`.

use super::{Affected, affected, controller_of, slot_of, source as source_mod, you_of};
use gx_state::event::{EmitStore, Event, EventKind as K, emit::DEALT_COMBAT};
use gx_state::store::d07_replacement::ReplEntry;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::View;
use gx_view::repl_index::{filter, qual, routine};

/// Whether `obj` is a creature on the battlefield controlled by `you`.
fn creature_of<G: EmitStore + ?Sized>(g: &mut G, ch: &View<'_>, obj: u32, you: Option<u8>) -> bool {
    let Some(you) = you else {
        return false;
    };
    if let Some(e) = source_mod::departed_chars(g, obj) {
        return e.controller() == you
            && chars::types(&e) & crate::control::combat::ty::CREATURE != 0;
    }
    let Some(si) = slot_of(g, obj) else {
        return false;
    };
    let r = g.regions();
    let on_battlefield = r
        .slots
        .get(si)
        .is_some_and(|s| s.zone == zone::battlefield(r.n));
    on_battlefield
        && controller_of(g, ch, obj) == Some(you)
        && chars::get(ch, si)
            .is_some_and(|e| chars::types(&e) & crate::control::combat::ty::CREATURE != 0)
}

/// Card type bits of an instant or sorcery (02-signature order).
const INSTANT_OR_SORCERY: u16 = (1 << 6) | (1 << 13);

/// Whether damage source `src` is a red instant/sorcery spell on the stack
/// (`want_spell = true`) or a red planeswalker permanent on the battlefield
/// (`want_spell = false`) controlled by `you`, falling back to held LKI if the
/// source left its zone (CR 112.1, 113.7a, 306.1, 608.2h, 614.1a).
fn red_source_of<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    src: u32,
    you: Option<u8>,
    want_spell: bool,
) -> bool {
    let Some(you) = you else {
        return false;
    };
    let red = filter::colour_bit(filter::COLOUR_R).unwrap_or(0);
    let want_types = if want_spell {
        INSTANT_OR_SORCERY
    } else {
        crate::control::combat::ty::PLANESWALKER
    };
    let matches_entry = |e: &gx_state::store::d06_layers::ChEntry| {
        chars::colours(e) & red != 0 && chars::types(e) & want_types != 0
    };
    if let Some(e) = source_mod::departed_chars(g, src) {
        return e.controller() == you && matches_entry(&e);
    }
    if let Some(si) = slot_of(g, src) {
        let r = g.regions();
        let want_zone = if want_spell {
            zone::stack(r.n)
        } else {
            zone::battlefield(r.n)
        };
        let in_zone = r.slots.get(si).is_some_and(|s| s.zone == want_zone);
        return in_zone
            && controller_of(g, ch, src) == Some(you)
            && chars::get(ch, si).is_some_and(|e| matches_entry(&e));
    }
    crate::act::held_lki(g, None, src).is_some_and(|e| e.controller() == you && matches_entry(&e))
}

/// Whether damage source `src` passes a `damage_amount` source filter of `e`;
/// `None` for any other filter.
pub(super) fn source<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    e: &ReplEntry,
    src: u32,
) -> Option<bool> {
    if e.source_filter == filter::HOST {
        return Some(is_host(g, e, src));
    }
    if e.source_filter == filter::RED_SPELL_YOU {
        let you = you_of(g, ch, e);
        return Some(red_source_of(g, ch, src, you, true));
    }
    if e.source_filter == filter::RED_PLANESWALKER_YOU {
        let you = you_of(g, ch, e);
        return Some(red_source_of(g, ch, src, you, false));
    }
    (e.source_filter == filter::CREATURE_YOU).then(|| {
        let you = you_of(g, ch, e);
        creature_of(g, ch, src, you)
    })
}

/// Whether `ev`'s affected object passes [`filter::OTHER_CREATURE_YOU`] of
/// `e`; `None` for any other filter.
pub(super) fn affected_obj<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    e: &ReplEntry,
    ev: &Event,
) -> Option<bool> {
    // Scoped wrong engine (scenario mutant `DoublerHitsOwn`): an opponents-only
    // doubler passes every recipient.
    if e.affected_filter == filter::OPPONENT
        && routine::form(e.routine) == routine::MULTIPLY
        && gx_state::mutant::on("damage-doubler-hits-own")
    {
        return Some(true);
    }
    if e.affected_filter == filter::HOST {
        return Some(host(g, e, ev));
    }
    if e.affected_filter == filter::CREATURE_YOU {
        let you = you_of(g, ch, e);
        return Some(matches!(affected(ev), Affected::Obj(v) if creature_of(g, ch, v, you)));
    }
    (e.affected_filter == filter::OTHER_CREATURE_YOU).then(|| {
        let you = you_of(g, ch, e);
        matches!(affected(ev), Affected::Obj(v) if v != e.source && creature_of(g, ch, v, you))
    })
}

/// Whether `ev` passes qualifier [`qual::NONCOMBAT`] of `e`; `None` for any
/// other qualifier.
pub(super) fn noncombat(e: &ReplEntry, ev: &Event) -> Option<bool> {
    (e.qualifier == qual::NONCOMBAT).then(|| {
        // Engine point (CR 120.2, 510.2): the noncombat qualifier is not read,
        // so combat damage is modified too.
        let combat_ok =
            ev.flags() & DEALT_COMBAT == 0 || gx_state::mutant::on("noncombat-qualifier-ignored");
        ev.event_kind() == Some(K::DamageDealt) && combat_ok
    })
}

/// A `MULTIPLY` replacement's new amount: `amount` times `factor` (CR 701.10g
/// for damage a source would deal). Scoped wrong engine (scenario mutant
/// `DamageDoubleAdds`): adds the factor instead; `MultiplierDoubles` uses 2.
pub(super) fn scaled(amount: u32, factor: u32) -> u32 {
    // Engine point (CR 614.1a): every multiplier doubles.
    let factor = if gx_state::mutant::on("multiplier-doubles") {
        2
    } else {
        factor
    };
    if gx_state::mutant::on("damage-double-adds-two") {
        amount.saturating_add(factor)
    } else {
        amount.saturating_mul(factor)
    }
}

/// Whether `ev`'s affected object is the host of entry `e` ([`is_host`]).
fn host<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, ev: &Event) -> bool {
    let Affected::Obj(v) = affected(ev) else {
        return false;
    };
    is_host(g, e, v)
}

/// Whether `v` is the object entry `e`'s source is attached to now (CR 301.5,
/// 303.4): [`filter::HOST`], "equipped creature", as the affected object or
/// the damage source ("damage dealt by enchanted creature"). A source
/// attached to nothing, or that has left, names no host.
fn is_host<G: EmitStore + ?Sized>(g: &mut G, e: &ReplEntry, v: u32) -> bool {
    let Some(si) = slot_of(g, e.source) else {
        return false;
    };
    let none = gx_state::store::ObjRef::NONE.to_u32();
    let at = g.regions().slots.get(si).map_or(none, |s| s.attached);
    // Scoped wrong engine (scenario mutant `HostReadsAnyObject`): every
    // object is the host.
    gx_state::mutant::on("prevention-host-any") || (at != none && at == v)
}
