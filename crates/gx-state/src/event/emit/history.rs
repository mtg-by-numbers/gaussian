//! The facts word's per-object this-turn history flags (CR 120.2a, 120.3,
//! 403.4, 508.6), written with no row of their own by the folds of a move
//! onto the battlefield, `DamageDealt` and `DeclareAttacker` (`combat`);
//! `TurnBegin` clears them.
//!
//! Design: [01-store-identity-zones.md](../../../../../docs/hld/01-store-identity-zones.md)
//! ("Facts word and seat facts"). The registry is [`crate::facts`].

use super::*;
use crate::facts::{self as reg, Field};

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
                *w = reg::put(*w, f, 1);
            }
            // The controller's this-turn facts moved (`TALLY`): a static
            // whose filter reads the flags re-walks (gx-view `ce` build).
            if let Some(s) = si.and_then(|si| self.slots.get(si)) {
                t.seats |= 1 << (s.controller() & 15);
            }
        }
        Ok((o, t))
    }

    /// The most spells any one seat cast in the turn now ending (CR 603.4,
    /// 601.2i), read before `TurnBegin` clears the tallies; `cast` is the
    /// active seat's own. Engine points (wrong): only the active seat counts;
    /// the seats' casts are added, not compared.
    pub(super) fn most_cast(&self, cast: u8) -> u8 {
        let casts = self.history.iter().take(self.n);
        let of = |r: &[u16; 64]| u32::from(r.get(tally::CASTS).copied().unwrap_or(0));
        let most = if crate::mutant::on("last-turn-max-active-seat-only") {
            u32::from(cast)
        } else if crate::mutant::on("last-turn-max-sums-seats") {
            casts.map(of).sum()
        } else {
            casts.map(of).max().unwrap_or(0)
        };
        u8::try_from(most).unwrap_or(u8::MAX)
    }
}
