//! `gx-view::chars::granted` "has all activated abilities of" a set of cards (CR 113.10, 613.1f):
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
use crate::act_sets::MAX_SLOT_ABILITIES;
use crate::ce;
use crate::ce::part::{COUNT_YARD, Op, Part};
use crate::chars::{ch_flag, field, has_subtype, printed_face, sig, trace, value_faces};
use crate::derive::{self, DeriveError};
use gx_prog::count::{
    SET_BATTLEFIELD, SET_LOYALTY, SET_OTHER, SET_SOURCE, SET_TOP_LIBRARY, set_link,
};
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeEntry;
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
        let types = arg as u16;
        let (rel, sub) = ((arg >> 16) as u8 & 3, (arg >> 32) as u16);
        let excl_src = arg & SET_OTHER != 0;
        let src_slot = usize::from(ObjRef::from_u32(src).slot);
        let bf = zone::battlefield(self.f.n);
        for (si, s) in self.f.slots.iter().enumerate() {
            if s.zone != bf || s.status & status::PHASED_OUT != 0 || (excl_src && si == src_slot) {
                continue;
            }
            let Some(w) = self.entry(si) else {
                continue;
            };
            let sw = sig_of(&w);
            if types != 0 && field(sw, sig::TYPES, 16) as u16 & types == 0 {
                continue;
            }
            let c = w.controller();
            let rel_ok = match rel {
                1 => c == ctl,
                2 => c != ctl && self.f.left & derive::seat_bit(usize::from(c)) == 0,
                _ => true,
            };
            if !rel_ok || (sub != 0 && !has_subtype(self.prog, &w, sub)) {
                continue;
            }
            self.add_permanent(si, loyalty, out)?;
        }
        Ok(())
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
                self.add_face_abilities((c_id, face), (s.timestamp, card.to_u32()), loyalty, out)?;
            }
        }
        for routine in super::routines_of(self.grants, si) {
            let Some(ab) = self.prog.ability_by_routine(routine) else {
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
        self.add_face_abilities((s.card, face), (s.timestamp, card.to_u32()), loyalty, out)
    }

    /// Adds matching battlefield abilities of `(card, face)` to `out`.
    fn add_face_abilities(
        &self,
        (card, face): (u16, u8),
        (ts, obj): (u32, u32),
        loyalty: bool,
        out: &mut Given,
    ) -> Result<(), DeriveError> {
        for i in 0..crate::act_sets::MAX_ABILITIES {
            let Some(ab) = self.prog.ability(card, face, i) else {
                break;
            };
            if ab.zone != 0 || (loyalty && !is_loyalty(&ab)) {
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
