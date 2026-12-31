//! `gx-view::chars::granted` "has all activated abilities of" a set of cards or permanents (CR 113.10, 613.1f):
//! which abilities a [`GrantActivatedOf`](crate::ce::part::Op::GrantActivatedOf) part gives now.
//!
//! The set is read as the layer applies the part, so a card that enters or leaves it changes what
//! is given at once (CR 611.3a). An ability that works from another zone, such as cycling, is left
//! out: its receiver is on the battlefield (CR 113.6). A face-down card has none (CR 406.3).
//!
//! Each ability carries the timestamp of its card, not of the effect: the mark of an ability
//! "activated only once each turn" (`gx_core::control::activate::costs::grant`) then stays with the
//! card while others come and go (CR 602.5b, 613.7e).
//!
//! An ability linked to another ability of its card stays apart from the same one of another card,
//! and from the receiver's own (CR 607.5): the walk tells the card it is of
//! ([`trace::L6Step::of`]), and `gx-core` keeps that beside what is linked. A linked mana ability, one
//! that keeps a once ([`gx_prog::spell::counts_uses`]) and a set of more than [`MOST`] abilities are a
//! counted stall, never a wrong pool.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Granted abilities").

use crate::chars::scope::board::Board;
use core::cell::Cell;

use super::super::{ID, Walk, sig_of};
use crate::act_sets::{
    MAX_SLOT_ABILITIES, basic_abilities, basic_mana_mask, given_ability, printed_lost,
};
use crate::ce;
use crate::ce::part::{COUNT_YARD, Op, Part};
use crate::chars::{ch_flag, field, has_subtype, printed_face, sig, trace, value_faces};
use crate::derive::{self, DeriveError};
use crate::sba_cand::counter::{self, counters_of};
use gx_prog::count::{
    EXT_SUPERTYPES, SET_BATTLEFIELD, SET_LOYALTY, SET_OTHER, SET_OTHER_NAME, SET_P1P1, SET_SOURCE,
    SET_SUPERS_SHIFT, SET_TOP_LIBRARY, set_link,
};
use gx_prog::table::name::shares;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeEntry;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};

/// The most abilities one part gives: as many as an object can have.
const MOST: usize = MAX_SLOT_ABILITIES as usize;

/// One ability: the timestamp of its card, its place there, its routine and the card.
type One = (u32, u8, u16, u32);

/// The abilities a part gives.
struct Given {
    list: [One; MOST],
    n: usize,
}

impl Given {
    /// Adds one. An ability with no cost part but mana and `{T}` has no limit of its own, so a
    /// second one like it changes nothing and only the oldest is kept.
    fn add(&mut self, new: One, like: bool) -> Result<(), DeriveError> {
        let held = self.list.get_mut(..self.n).unwrap_or(&mut []);
        if like && let Some(old) = held.iter_mut().find(|x| x.2 == new.2) {
            *old = (*old).min(new);
            return Ok(());
        }
        *(self.list.get_mut(self.n)).ok_or(DeriveError::Capacity(ID))? = new;
        self.n += 1;
        Ok(())
    }
}

impl Walk<'_, '_> {
    /// Applies the `GrantActivatedOf` part `p` of entry `e`, controlled by `ctl`, to the members `mem`.
    #[cold]
    #[inline(never)]
    pub(in crate::chars) fn grant_of_set(
        &mut self,
        p: &Part,
        mem: &[u32],
        ctl: u8,
        e: &CeEntry,
    ) -> Result<(), DeriveError> {
        let set = self.abilities_of(p, ctl, e.src)?;
        // Engine point (CR 602.5b): wrong, every ability has the timestamp of the effect.
        let one_time = gx_state::mutant::on("set-ability-marked-by-the-effect");
        for &(ts, _, routine, of) in set.list.iter().take(set.n) {
            if let Some(trace::Visit::Layer6(target, visit)) = self.visit.as_mut() {
                let one = Part {
                    op: Op::GrantActivated,
                    arg: u64::from(routine),
                    ..*p
                };
                let ts = if one_time { e.ts } else { ts };
                let step = trace::L6Step::new(&one, derive::has(mem, *target), (e.src, ts));
                visit(trace::L6Step { of, ..step });
            }
            for o in derive::members(mem) {
                super::grant(self.grants, o, routine)?;
            }
        }
        Ok(())
    }

    /// Whether part `p` of the object `src` would give an ability if it applied now: it asks the function that
    /// gives, so the dependency order and the gift cannot differ (CR 613.8a).
    pub(in crate::chars) fn gives_an_ability(
        &self,
        p: &Part,
        ctl: u8,
        src: u32,
    ) -> Result<bool, DeriveError> {
        Ok(self.abilities_of(p, ctl, src)?.n > 0)
    }

    /// The abilities that part `p` of the object `src` gives now, the oldest card's first.
    fn abilities_of(&self, p: &Part, ctl: u8, src: u32) -> Result<Given, DeriveError> {
        let mut out = Given {
            list: [(0, 0, 0, 0); MOST],
            n: 0,
        };
        let types = p.arg as u16;
        let loyalty = p.arg & SET_LOYALTY != 0;
        if p.arg & SET_SOURCE != 0 {
            if !gx_state::mutant::on("grant-source-loyalty-unread") {
                let si = usize::from(ObjRef::from_u32(src).slot);
                self.add_permanent(si, loyalty, &mut out)?;
            }
        } else if p.arg & SET_BATTLEFIELD != 0 {
            self.add_battlefield(p.arg, ctl, src, loyalty, &mut out)?;
        } else if p.arg & SET_TOP_LIBRARY != 0 {
            let lib = (zone::library(usize::from(ctl)), self.f.n);
            let mut cards =
                zone::cards(self.f.order, self.f.zones, self.f.index, self.f.slots, lib);
            // Engine point (CR 401.5): wrong, reads the bottom card of the library instead of the top.
            let top = if gx_state::mutant::on("grant-top-library-reads-bottom") {
                cards.next_back()
            } else {
                cards.next()
            };
            if let Some(slot) = top {
                self.add_card(usize::from(slot), loyalty, &mut out)?;
            }
        } else if p.arg & COUNT_YARD != 0 {
            let (rel, sub) = ((p.arg >> 16) as u8 & 3, (p.arg >> 32) as u16);
            let bad = Cell::new(Ok(()));
            self.count_yards_if(types, rel, ctl, |w, si| {
                if bad.get().is_ok() && (sub == 0 || has_subtype(self.prog, w, sub)) {
                    bad.set(self.add_card(si, loyalty, &mut out));
                }
                false
            });
            bad.get()?;
        } else {
            for (si, _) in ce::linked::members(self.f, src, set_link(p.arg)) {
                let is = |w| types == 0 || field(sig_of(&w), sig::TYPES, 16) as u16 & types != 0;
                if self.entry(si).is_some_and(is) {
                    self.add_card(si, loyalty, &mut out)?;
                }
            }
        }
        if let Some(l) = out.list.get_mut(..out.n) {
            l.sort_unstable();
        }
        Ok(out)
    }

    /// Adds matching battlefield permanents' abilities to `out` (CR 606.2, 613.1f).
    fn add_battlefield(
        &self,
        arg: u64,
        ctl: u8,
        src: u32,
        loyalty: bool,
        out: &mut Given,
    ) -> Result<(), DeriveError> {
        for si in 0..self.f.slots.len() {
            if self.of_battlefield_set(arg, ctl, src, si) {
                self.add_permanent(si, loyalty, out)?;
            }
        }
        Ok(())
    }

    /// Whether the permanent in slot `si` is of the battlefield set that the word `arg` names, for the source `src`
    /// that `ctl` controls, as the walk stands.
    pub(in crate::chars) fn of_battlefield_set(
        &self,
        arg: u64,
        ctl: u8,
        src: u32,
        si: usize,
    ) -> bool {
        let types = arg as u16;
        let (rel, sub) = ((arg >> 16) as u8 & 3, (arg >> 32) as u16);
        let src_slot = usize::from(ObjRef::from_u32(src).slot);
        let Some(s) = self.f.slots.get(si) else {
            return false;
        };
        if s.zone != zone::battlefield(self.f.n)
            || s.status & status::PHASED_OUT != 0
            || (arg & SET_OTHER != 0 && si == src_slot)
        {
            return false;
        }
        let Some(w) = self.entry(si) else {
            return false;
        };
        let sw = sig_of(&w);
        if types != 0 && field(sw, sig::TYPES, 16) as u16 & types == 0 {
            return false;
        }
        let c = w.controller();
        let rel_ok = match rel {
            1 => c == ctl,
            2 => c != ctl && self.f.left & derive::seat_bit(usize::from(c)) == 0,
            _ => true,
        };
        // CR 201.2a: the source's name as the layers stand; with none it shares none.
        let own = (arg & SET_OTHER_NAME != 0).then(|| self.entry(src_slot).map_or(0, |w| w.name));
        rel_ok && (sub == 0 || has_subtype(self.prog, &w, sub)) && self.asked(arg, own, s, &w)
    }

    /// Whether the permanent `s` of entry `w` is what the set asks for beyond its types, controller and subtype:
    /// its supertypes, a name other than `own`, the source's, and a +1/+1 counter.
    fn asked(&self, arg: u64, own: Option<u32>, s: &Slot, w: &ChEntry) -> bool {
        let supers = (arg >> SET_SUPERS_SHIFT) as u8 & EXT_SUPERTYPES as u8;
        if field(sig_of(w), sig::SUPER, 8) as u8 & supers != supers
            && !gx_state::mutant::on("set-supertype-unread")
        {
            return false;
        }
        // Engine point (CR 201.2a, wrong): one of the source's name gives too.
        if own.is_some_and(|own| shares(own, w.name)) && !gx_state::mutant::on("set-namesake-gives")
        {
            return false;
        }
        // Engine point (CR 122.1, wrong): the counter is not asked for.
        if arg & SET_P1P1 != 0
            && counters_of(self.f, s, counter::PLUS_ONE) == 0
            && !gx_state::mutant::on("set-counter-unread")
        {
            return false;
        }
        true
    }

    /// Adds to `out` the battlefield abilities of permanent `si` (printed/copied and already granted).
    fn add_permanent(&self, si: usize, loyalty: bool, out: &mut Given) -> Result<(), DeriveError> {
        let Some(s) = self.f.slots.get(si) else {
            return Ok(());
        };
        if s.status & (status::FACE_DOWN | status::PHASED_OUT) != 0 {
            return Ok(());
        }
        let Some(w) = self.entry(si) else {
            return Ok(());
        };
        let card = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        };
        if w.flags & ch_flag::LOST_ALL == 0 {
            for (c_id, face) in value_faces(self.prog, self.f.patches, w.copy) {
                // CR 305.7: not the mana ability of a land type it no longer has.
                let lost = printed_lost(self.prog, &w, Some((c_id, face)));
                let of = (s.timestamp, card.to_u32());
                self.add_face_abilities((c_id, face), of, (loyalty, lost), out)?;
            }
        }
        if !loyalty {
            self.add_type_mana(&w, (s.timestamp, card.to_u32()), out)?;
        }
        for routine in super::routines_of(self.grants, si) {
            let Some(ab) = given_ability(self.prog, routine) else {
                continue;
            };
            if ab.zone != 0 || (loyalty && !is_loyalty(&ab)) {
                continue;
            }
            let one = (s.timestamp, u8::MAX, routine, card.to_u32());
            out.add(one, true)?;
        }
        Ok(())
    }

    /// Adds to `out` the mana abilities that the permanent of entry `w` has by its basic land types alone
    /// (CR 305.6): a land that became such a type, or a creature that is one.
    fn add_type_mana(
        &self,
        w: &ChEntry,
        (ts, obj): (u32, u32),
        out: &mut Given,
    ) -> Result<(), DeriveError> {
        let face = value_faces(self.prog, self.f.patches, w.copy).next();
        // Engine point (CR 305.6, wrong): only what a card prints is given.
        if gx_state::mutant::on("set-type-mana-not-given") {
            return Ok(());
        }
        for ab in basic_abilities(basic_mana_mask(self.prog, w, face)) {
            out.add((ts, u8::MAX, ab.effect.routine, obj), true)?;
        }
        Ok(())
    }

    /// Adds to `out` the activated abilities of the card in slot `si` that work on the battlefield.
    fn add_card(&self, si: usize, loyalty: bool, out: &mut Given) -> Result<(), DeriveError> {
        let Some(s) = self.f.slots.get(si) else {
            return Ok(());
        };
        if s.status & status::FACE_DOWN != 0 {
            return Ok(());
        }
        let face = printed_face(self.prog, s.card, s.face);
        let card = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        };
        let of = (s.timestamp, card.to_u32());
        self.add_face_abilities((s.card, face), of, (loyalty, 0), out)
    }

    /// Adds matching battlefield abilities of `(card, face)` to `out`, but those of the bits of `lost`.
    fn add_face_abilities(
        &self,
        (card, face): (u16, u8),
        (ts, obj): (u32, u32),
        (loyalty, lost): (bool, u16),
        out: &mut Given,
    ) -> Result<(), DeriveError> {
        for i in 0..crate::act_sets::MAX_ABILITIES {
            let Some(ab) = self.prog.ability(card, face, i) else {
                break;
            };
            if ab.zone != 0 || (loyalty && !is_loyalty(&ab)) || lost >> i & 1 != 0 {
                continue;
            }
            let linked = ab.is_linked();
            if linked && (ab.mana || gx_prog::spell::counts_uses(ab.effect.ops)) {
                return Err(DeriveError::Capacity(ID));
            }
            let one = (ts, i, ab.effect.routine, obj);
            out.add(one, ab.costs.is_empty() && !linked)?;
        }
        Ok(())
    }
}

/// Whether `ab` is a loyalty ability (CR 606.2).
fn is_loyalty(ab: &gx_prog::spell::Ability<'_>) -> bool {
    ab.costs
        .iter()
        .any(|l| l.part().does == gx_prog::part::Does::Loyalty)
}
