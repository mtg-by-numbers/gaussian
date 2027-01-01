//! `gx-view::chars::granted` "has flying as long as one of them has flying, and the same is true for
//! ..." (CR 113.10, 613.1f): the keywords of a list that the objects of a set have.
//!
//! One question, asked in two ways ([`Found`]). A static ability's part
//! ([`GrantKeywordsOf`](crate::ce::part::Op::GrantKeywordsOf)) asks it of cards in graveyards or in
//! exile, or of those exiled with its source (CR 607.2a), each time its layer applies it (CR 611.3a); such a
//! card has what its face says. The effect of a resolving spell or ability asks it once of permanents or of
//! cards in graveyards, as they are then (`gx_core::exec`'s `KEYWORDS_OF`; CR 611.2c, 608.2h), and its record
//! keeps the answer ([`gx_prog::keyword_set`]).
//!
//! A keyword with a quality is gained with each quality that one of them has. A quality that no part
//! can give, one that a permanent's own choice names, is a counted stall, never a keyword less.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Keywords of a set").

use super::super::{
    ID, LANDWALK_BASIC_MASK, LANDWALK_VARIANT_SHIFT, PROTECTION_CHOSEN, PROTECTION_FILTERED, Walk,
    ability_face, ch_flag, copies, field, get, has, keywords, kw, printed_face, protection, sig,
    sig_of, value_faces,
};
use crate::ce::linked;
use crate::ce::part::{Op, Part, Program};
use crate::derive::{self, DeriveError, View};
use crate::sba_cand::counters_of;
use gx_prog::keyword_set::{
    BATTLEFIELD_OPP, BYTE, COUNTER_SHIFT, EXCLUDE_OWN_NAME, EXILED, LINKED, MORE_HEXPROOF,
    MORE_PROTECTION, PROT_COLOUR_ONLY, QUALITIES, pack,
};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeEntry;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::zone::{self, status};

/// The creature bit of a signature's card types.
const CREATURE: u64 = crate::sba_cand::ty::CREATURE as u64;
/// The bits of a protection byte that name a colour or everything.
const QUALITY: u8 = !(PROTECTION_FILTERED | PROTECTION_CHOSEN);
/// The part of an answer that a stall is for.
const STALL: DeriveError = DeriveError::Capacity(ID);

/// The keywords of the list `list` that some object asked so far has.
pub struct Found {
    list: u64,
    /// The keywords without a quality of their own.
    plain: u64,
    /// The basic land types of landwalk.
    basics: u8,
    /// The other landwalks, a bit for each `landwalk_variant`.
    variants: u8,
    /// The colours of "hexproof from".
    hexproof: u8,
    /// Its card types, a bit for each.
    hexproof_types: u16,
    /// The colours of protection, and everything.
    protection: u8,
    /// The filters of protection, by `Program::granted_protection_filter`'s id.
    filters: [u64; 4],
    /// When set, protection collects only the 5 colour bits (0x1F), not everything or filters.
    colour_prot_only: bool,
}

impl Found {
    /// Nothing yet of the keywords `list` (the 48 keyword bits).
    pub const fn none(list: u64) -> Self {
        Self {
            list: list & ((1 << 48) - 1),
            plain: 0,
            basics: 0,
            variants: 0,
            hexproof: 0,
            hexproof_types: 0,
            protection: 0,
            filters: [0; 4],
            colour_prot_only: list & PROT_COLOUR_ONLY != 0,
        }
    }

    const fn asks(&self, k: u64) -> bool {
        self.list & k != 0
    }

    /// Adds what face `face` of `card` says, of a card that is no permanent.
    fn face(&mut self, prog: &dyn Program, (card, face): (u16, u8)) -> Result<(), DeriveError> {
        let f = prog.face(card, face);
        self.plain |= f.keywords & self.list & !QUALITIES;
        if self.asks(kw::LANDWALK) {
            self.walk(f.landwalk);
        }
        if self.asks(kw::HEXPROOF_FROM) {
            self.hexproof(prog.hexproof_from(card, face));
        }
        if self.asks(kw::PROTECTION) {
            let colour_only = self.takes_colours_only();
            let mask = if colour_only { 0x1F } else { QUALITY };
            self.protection |= f.protection & mask;
            if !colour_only {
                // CR 607.2d: a card that is no permanent has no choice, so no quality that one names.
                for q in prog.protection_filters(card, face) {
                    if !q.reads_chosen() {
                        self.printed_filter(prog, q)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Adds what the object in slot `si` of a game of `n` seats has now: a permanent what it prints or was given (CR 613.1f),
    /// a card elsewhere what its face says, while it has its abilities.
    pub fn object(
        &mut self,
        prog: &dyn Program,
        (v, slots, patches, n): (&View<'_>, &[Slot], &[Patch], usize),
        si: usize,
    ) -> Result<(), DeriveError> {
        let Some(s) = slots.get(si).filter(|s| s.zone != zone::battlefield(n)) else {
            return self.permanent(prog, (v, slots, patches), si);
        };
        // Engine point (CR 113.10): wrong, a card that is no permanent has no keyword.
        let none = gx_state::mutant::on("keywords-of-permanents-alone")
            || get(v, si).is_some_and(|x| x.flags & ch_flag::LOST_ALL != 0)
            || s.card == 0
            || s.status & status::FACE_DOWN != 0;
        if none {
            return Ok(());
        }
        self.face(prog, (s.card, printed_face(prog, s.card, s.face)))
    }

    /// Adds what the permanent in slot `si` has now, printed or given (CR 613.1f).
    fn permanent(
        &mut self,
        prog: &dyn Program,
        (v, slots, patches): (&View<'_>, &[Slot], &[Patch]),
        si: usize,
    ) -> Result<(), DeriveError> {
        let (Some(x), Some(slot)) = (get(v, si), slots.get(si)) else {
            return Ok(());
        };
        // Engine point (CR 613.1f): wrong, what its face says.
        if gx_state::mutant::on("keywords-found-as-printed") {
            let own = ability_face(prog, copies(v.ce_orders), slot, v.chars, si);
            return own.map_or(Ok(()), |at| self.face(prog, at));
        }
        let now = keywords(&x) & self.list;
        self.plain |= now & !QUALITIES;
        let (spill, at, n) = (v.chars_spill, x.spill, x.granted);
        if now & kw::LANDWALK != 0 {
            if x.flags & ch_flag::LOST_ALL == 0 {
                for (card, face) in value_faces(prog, patches, x.copy) {
                    self.walk(prog.face(card, face).landwalk);
                }
            }
            for byte in super::landwalks(spill, at, n) {
                self.walk(byte);
            }
        }
        if now & kw::HEXPROOF_FROM != 0 {
            let (given, printed) = super::hexproofs(spill, at, n);
            self.hexproof(given);
            let own = value_faces(prog, patches, x.copy).filter(|_| printed);
            for (card, face) in own {
                self.hexproof(prog.hexproof_from(card, face));
            }
        }
        let p = protection(&x);
        if now & kw::PROTECTION != 0 {
            self.protection |= p & QUALITY;
        }
        if now & kw::PROTECTION != 0 && p & PROTECTION_FILTERED != 0 {
            if super::protections_chosen(spill, at, n).next().is_some() {
                return Err(STALL);
            }
            for (id, _) in super::protections(spill, at, n) {
                self.filter(id);
            }
            let own = value_faces(prog, patches, x.copy);
            for q in own.flat_map(|(card, face)| prog.protection_filters(card, face)) {
                if q.reads_chosen() {
                    return Err(STALL);
                }
                self.printed_filter(prog, q)?;
            }
        }
        Ok(())
    }

    fn walk(&mut self, byte: u8) {
        self.basics |= byte & LANDWALK_BASIC_MASK;
        let variant = byte >> LANDWALK_VARIANT_SHIFT;
        if variant != 0 {
            self.variants |= 1 << variant;
        }
    }

    fn hexproof(&mut self, (colours, types): (u8, u16)) {
        self.hexproof |= colours;
        self.hexproof_types |= types;
    }

    fn filter(&mut self, id: u8) {
        if let Some(w) = self.filters.get_mut(usize::from(id / 64)) {
            *w |= 1 << (id % 64);
        }
    }

    /// A quality a face prints, by the id under which an effect gives the same one.
    fn printed_filter(
        &mut self,
        prog: &dyn Program,
        q: &gx_prog::filter::Filter,
    ) -> Result<(), DeriveError> {
        let same = |&id: &u8| {
            prog.granted_protection_filter(id) == Some(q)
                && prog.granted_protection_keeps(id) == gx_prog::filter::keeps::NONE
        };
        self.filter((1..=u8::MAX).find(same).ok_or(STALL)?);
        Ok(())
    }

    /// The landwalk byte of all basic types and the first other landwalk.
    const fn first_walk(&self) -> u8 {
        let first = self.variants.trailing_zeros() as u8;
        self.basics
            | if self.variants == 0 {
                0
            } else {
                first << LANDWALK_VARIANT_SHIFT
            }
    }

    /// The bits that the part `(arg, ext)` has in the word of a record that keeps the answer.
    pub fn bits(&self, arg: u64, ext: u16) -> u32 {
        let own = match arg & QUALITIES {
            0 => pack(arg, self.plain),
            kw::LANDWALK => self.first_walk().into(),
            kw::HEXPROOF_FROM => self.hexproof.into(),
            _ => self.protection.into(),
        };
        own.checked_shl(ext.into()).unwrap_or(0)
    }

    /// The words of the qualities that stand beside no other: each landwalk past the first that is of
    /// no basic type, each card type of "hexproof from" and each filter of protection.
    pub fn more(&self) -> impl Iterator<Item = u32> + '_ {
        let walks = self.variants & self.variants.wrapping_sub(1);
        let walks = (1..8u32)
            .filter(move |v| walks >> v & 1 != 0)
            .map(|v| v << LANDWALK_VARIANT_SHIFT);
        let types = (0..16u32)
            .filter(|t| self.hexproof_types >> t & 1 != 0)
            .map(|t| MORE_HEXPROOF | (t + 1) << 8);
        let has = |id: &u32| {
            self.filters
                .get(*id as usize / 64)
                .is_some_and(|w| w >> (id % 64) & 1 != 0)
        };
        let filters = (1..=u32::from(u8::MAX))
            .filter(has)
            .map(|id| MORE_PROTECTION | id << 8 | u32::from(PROTECTION_FILTERED));
        walks.chain(types).chain(filters)
    }

    /// The argument of each `AddKeywords` part that gives what was found.
    pub(in crate::chars) fn args(&self) -> impl Iterator<Item = u64> + '_ {
        let of = |k: u64, byte: u8| {
            if byte == 0 {
                0
            } else {
                k | u64::from(byte) << BYTE
            }
        };
        let first = [
            self.plain,
            of(kw::LANDWALK, self.first_walk()),
            of(kw::HEXPROOF_FROM, self.hexproof),
            of(kw::PROTECTION, self.protection),
        ];
        let more = |w| gx_prog::keyword_set::given(0, gx_prog::keyword_set::MORE, w);
        first
            .into_iter()
            .filter(|&a| a != 0)
            .chain(self.more().map(more))
    }

    /// Whether of protection only that from colours is taken.
    fn takes_colours_only(&self) -> bool {
        self.colour_prot_only && !gx_state::mutant::on("prot-colour-only-takes-everything")
    }

    /// Adds what a battlefield permanent `x` has so far in the layer-6 walk.
    fn walk_permanent(&mut self, x: &super::super::ChEntry) {
        let now = keywords(x) & self.list;
        self.plain |= now & !QUALITIES;
        if now & kw::PROTECTION != 0 {
            let colour_only = self.takes_colours_only();
            let mask = if colour_only { 0x1F } else { QUALITY };
            self.protection |= protection(x) & mask;
        }
    }
}

/// Whether row argument `arg` leaves out the creatures that have the source's own name.
fn excludes_own_name(arg: u64) -> bool {
    arg & EXCLUDE_OWN_NAME != 0 && !gx_state::mutant::on("keywords-of-opp-includes-own-name")
}

impl Walk<'_, '_> {
    /// What the `GrantKeywordsOf` part `p` of the object `src` finds now: creature cards in every
    /// graveyard, or in exile, each with a counter when it names one; or the cards exiled with `src`;
    /// or opponents' creatures on the battlefield (`BATTLEFIELD_OPP`).
    /// A face-down card has no keywords (CR 406.3).
    #[cold]
    #[inline(never)]
    pub(in crate::chars) fn keywords_of(
        &self,
        p: &Part,
        ctl: u8,
        src: u32,
    ) -> Result<Found, DeriveError> {
        let mut out = Found::none(p.arg);
        if p.arg & BATTLEFIELD_OPP != 0 {
            self.opp_creature_keywords(&mut out, p.arg, ctl, src);
            return Ok(out);
        }
        let linked = p.arg & LINKED != 0;
        // Engine point (CR 607.2a): wrong, every creature card in exile counts as exiled with it.
        if linked && !gx_state::mutant::on("keywords-of-any-exiled-card") {
            self.linked_keywords(&mut out, (src, (p.arg >> COUNTER_SHIFT) as u8))?;
            return Ok(out);
        }
        let counter = if linked {
            0
        } else {
            (p.arg >> COUNTER_SHIFT) as u8
        };
        let exile = zone::exile(self.f.n);
        for (si, s) in self.f.slots.iter().enumerate() {
            let there = if p.arg & (EXILED | LINKED) != 0 {
                s.zone == exile
            } else {
                // Engine point (CR 404.2): wrong, the first player's alone.
                let one = gx_state::mutant::on("keywords-of-one-graveyard");
                let yards = if one { 1 } else { self.f.n };
                (0..yards).any(|seat| s.zone == zone::graveyard(seat))
            };
            // CR 613.1d, 613.1f: a creature card now, and one that still has its abilities.
            let is = |w: super::super::ChEntry| {
                w.flags & ch_flag::LOST_ALL == 0
                    && field(sig_of(&w), sig::TYPES, 16) & CREATURE != 0
            };
            if there
                && s.card != 0
                && s.status & status::FACE_DOWN == 0
                && self.entry(si).is_some_and(is)
                && (counter == 0 || counters_of(self.f, s, counter) != 0)
            {
                out.face(self.prog, (s.card, printed_face(self.prog, s.card, s.face)))?;
                // Engine point (CR 113.10): wrong, one card alone is read.
                if gx_state::mutant::on("keywords-of-one-card") && out.args().next().is_some() {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Adds to `out` what the cards exiled with `src` under `link` say, each while it has its abilities (CR 607.2a).
    fn linked_keywords(&self, out: &mut Found, (src, link): (u32, u8)) -> Result<(), DeriveError> {
        for (si, _) in linked::members(self.f, src, link) {
            let is = |w: super::super::ChEntry| w.flags & ch_flag::LOST_ALL == 0;
            if let Some(s) = self.f.slots.get(si)
                && s.status & status::FACE_DOWN == 0
                && self.entry(si).is_some_and(is)
            {
                out.face(self.prog, (s.card, printed_face(self.prog, s.card, s.face)))?;
            }
        }
        Ok(())
    }

    /// Whether `GrantKeywordsOf` part `p` of `(ctl, src)` reads slot `si` (CR 613.8a).
    pub(in crate::chars) fn keywords_of_reads(
        &self,
        p: &Part,
        ctl: u8,
        src: u32,
        si: usize,
    ) -> bool {
        let Some(s) = self.f.slots.get(si) else {
            return false;
        };
        if p.arg & BATTLEFIELD_OPP != 0 {
            if s.zone != zone::battlefield(self.f.n) || s.status & status::PHASED_OUT != 0 {
                return false;
            }
            let Some(x) = self.entry(si) else {
                return false;
            };
            if field(sig_of(&x), sig::TYPES, 16) & CREATURE == 0 {
                return false;
            }
            let c = x.controller();
            if c == ctl || self.f.left & derive::seat_bit(usize::from(c)) != 0 {
                return false;
            }
            let excl = excludes_own_name(p.arg);
            if excl {
                let src_si = usize::from(gx_state::store::ObjRef::from_u32(src).slot);
                let own_name = self.f.slots.get(src_si).map_or(0, |ss| {
                    let face = printed_face(self.prog, ss.card, ss.face);
                    self.prog.face(ss.card, face).name
                });
                if own_name != 0 && x.name == own_name {
                    return false;
                }
            }
            return true;
        }
        if p.arg & LINKED != 0 {
            let link = (p.arg >> COUNTER_SHIFT) as u8;
            return s.status & status::FACE_DOWN == 0
                && linked::members(self.f, src, link).any(|(m, _)| m == si);
        }
        let counter = (p.arg >> COUNTER_SHIFT) as u8;
        let there = if p.arg & EXILED != 0 {
            s.zone == zone::exile(self.f.n)
        } else {
            (0..self.f.n).any(|seat| s.zone == zone::graveyard(seat))
        };
        there
            && s.card != 0
            && s.status & status::FACE_DOWN == 0
            && self
                .entry(si)
                .is_some_and(|w| field(sig_of(&w), sig::TYPES, 16) & CREATURE != 0)
            && (counter == 0 || counters_of(self.f, s, counter) != 0)
    }

    /// Adds to `out` the keywords of creatures controlled by opponents on the battlefield (CR 613.1f).
    fn opp_creature_keywords(&self, out: &mut Found, arg: u64, ctl: u8, src: u32) {
        let excl = excludes_own_name(arg);
        let own_name = if excl {
            let si = usize::from(gx_state::store::ObjRef::from_u32(src).slot);
            self.f.slots.get(si).map_or(0, |s| {
                let face = printed_face(self.prog, s.card, s.face);
                self.prog.face(s.card, face).name
            })
        } else {
            0
        };
        let bf = zone::battlefield(self.f.n);
        for (si, s) in self.f.slots.iter().enumerate() {
            if s.zone != bf || s.status & status::PHASED_OUT != 0 {
                continue;
            }
            let Some(x) = self.entry(si) else {
                continue;
            };
            let sw = sig_of(&x);
            if field(sw, sig::TYPES, 16) & CREATURE == 0 {
                continue;
            }
            let c = x.controller();
            if c == ctl || self.f.left & derive::seat_bit(usize::from(c)) != 0 {
                continue;
            }
            if own_name != 0 && x.name == own_name {
                continue;
            }
            out.walk_permanent(&x);
        }
    }

    /// Applies the `GrantKeywordsOf` part `p` of entry `e`, controlled by `ctl`, to the members `mem`:
    /// a keyword part for each thing found.
    #[cold]
    #[inline(never)]
    pub(in crate::chars) fn grant_keywords_of(
        &mut self,
        p: &Part,
        mem: &[u32],
        ctl: u8,
        e: &CeEntry,
    ) -> Result<(), DeriveError> {
        let found = self.keywords_of(p, ctl, e.src)?;
        for arg in found.args() {
            let one = Part {
                op: Op::AddKeywords,
                arg,
                ..*p
            };
            if let Some(super::super::trace::Visit::Layer6(target, visit)) = self.visit.as_mut() {
                let at = (e.src, e.ts);
                visit(super::super::trace::L6Step::new(
                    &one,
                    derive::has(mem, *target),
                    at,
                ));
            }
            let id = super::super::granted_filter_id(arg);
            let kept = super::Kept::of(self.prog, id, e.src);
            let prot = (arg & kw::PROTECTION != 0).then_some((one.op, arg, None, kept));
            for o in derive::members(mem) {
                let Some(x) = self.walk.get_mut(o) else {
                    continue;
                };
                let named = super::quality(one.op, arg).map(|q| (q, has(x, kw::HEXPROOF_FROM)));
                super::super::apply(&one, x, (ctl, self.f.left), None);
                super::record(self.grants, o, None, prot, named)?;
            }
        }
        Ok(())
    }
}
