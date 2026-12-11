//! The facts word's per-object this-turn history flags (CR 120.2a, 120.3,
//! 403.4, 508.6), written with no row of their own by the folds of a move
//! onto the battlefield, `DamageDealt` and `DeclareAttacker` (`combat`);
//! `TurnBegin` clears them.
//!
//! Design: [01-store-identity-zones.md](../../../../../docs/hld/01-store-identity-zones.md)
//! ("Facts word and seat facts"). The registry is [`crate::facts`].

use super::*;
use crate::facts::{self as reg, Field};

/// `Touched::library` of a fold that set or cleared a flag (no seat's).
pub(super) const MARK: u8 = u8::MAX;

impl<B: MarkOps> Regions<'_, B> {
    /// The slot of `obj` if it is a phased-in permanent with `field` 0.
    fn history_slot(&self, obj: u32, field: Field) -> Option<usize> {
        let r = ObjRef::from_u32(obj);
        let si = usize::from(crate::store::resolve(self.slots, r).filter(|_| r.incarnation != 0)?);
        let s = self.slots.get(si)?;
        let unset = self.facts.get(si).is_some_and(|&w| reg::get(w, field) == 0);
        let live = s.zone == zone::battlefield(self.n) && s.status & zone::status::PHASED_OUT == 0;
        (live && unset).then_some(si)
    }

    /// `DamageDealt` (CR 120.9), and the flags of a positive amount (CR
    /// 120.3d, 701.15a): every save before the first write.
    pub(super) fn fold_damage_dealt(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let fs = [reg::WAS_DEALT_DAMAGE_THIS_TURN, reg::DEALT_DAMAGE_THIS_TURN];
        let pos = ev.c() != 0;
        let h = [(ev.b, fs[0]), (ev.a, fs[1])]
            .map(|(o, f)| pos.then(|| self.history_slot(o, f)).flatten());
        for si in h.into_iter().flatten() {
            self.save_facts(si, ev.batch)?;
        }
        let (o, mut t) = self.damage_dealt_body(ev)?;
        for (si, f) in h.into_iter().zip(fs) {
            if let Some(w) = si.and_then(|si| self.facts.get_mut(si)) {
                (*w, t.library) = (reg::put(*w, f, 1), Some(MARK));
            }
        }
        Ok((o, t))
    }
}

/// `Touched::library` `s`: every card of seat `s`'s library dirty in `w`, or
/// with [`MARK`] the slots of a history flag ([`mark`]).
pub(super) fn library<G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    s: u8,
    w: FacetSet,
    (kind, ev): (K, &Event),
) {
    if s == MARK {
        mark(g, d, kind, ev);
        return;
    }
    let (r, mut dr) = (g.regions(), d.regions());
    for &slot in zone::segment(r.order, r.zones, r.index, zone::library(s as usize)) {
        dr.set_dirty_slot(slot as usize, w);
    }
}

/// Marks the slots `ev`'s fold changed a flag on (`TurnBegin`: every
/// permanent) `DESIGNATION` dirty when the last `ce` build held a static whose
/// filter may read the flags (`HISTORY_SCOPE`, CR 611.3a): no other view does.
#[cold]
#[inline(never)]
fn mark<G: EmitStore + ?Sized>(g: &mut G, d: &mut G::Derived, kind: K, ev: &Event) {
    let mut dr = d.regions();
    if dr.fresh_mask() & DerivedRegions::HISTORY_SCOPE == 0 {
        return;
    }
    let r = g.regions();
    let f = facet::DESIGNATION;
    dr.bump_stale(f, derived::stale_of(f));
    if kind == K::TurnBegin {
        for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
            dr.set_dirty_slot(usize::from(si), f);
        }
        return;
    }
    for o in [ev.a, ev.b] {
        if let Some(si) = crate::store::resolve(r.slots, ObjRef::from_u32(o)) {
            dr.set_dirty_slot(usize::from(si), f);
        }
    }
}
