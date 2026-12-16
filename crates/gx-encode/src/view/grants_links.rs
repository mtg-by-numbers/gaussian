//! Layer-6 granted abilities ([`GrantedAbility`]), active continuous effects
//! ([`ActiveCe`], [`CeScope`]), and CR 607 linked-ability values & object marks
//! ([`ChosenMarks`], [`LinkedObject`], [`ObjectMark`]) projected through
//! [`SeatView`].
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md),
//! [12-state-blob.md](../../../../docs/hld/12-state-blob.md). Zero allocation;
//! never exposes raw slots, `ObjRef`s, record ids, or 16-bit link tags.

use gx_core::chosen;
use gx_core::marks::{link, used_rows};
use gx_state::event::emit::{SOURCELESS, ce_flag, ce_scope, dur};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::CeEntry;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;
use gx_view::ce::part::copy_val;
use gx_view::{ce, chars, seat_view};

use super::{MAX_SEATS, Named, SeatView};

/// Layer-6 dynamically granted ability read from `chars_spill` (CR 113.10, 613.1f).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GrantedAbility {
    Routine(u16),
    Protection(u8),
    Landwalk(u8),
}
/// Scope of an active continuous effect ([`ActiveCe`]), using listed positions.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CeScope {
    Global,
    Object(Named),
    LockedSet(u8),
}
/// Active continuous effect projected for the viewer (CR 611, 613).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ActiveCe {
    pub source: Named,
    pub is_static: bool,
    pub layer: u8,
    pub routine: u16,
    pub part: u8,
    pub flags: u8,
    pub scope: CeScope,
    pub value: i16,
    pub controller: Option<u8>,
    pub dur_kind: u8,
    pub until_object: Named,
    pub until_num: u32,
    pub regs: [i16; 3],
}
/// As-enters CR 607 / 614.12 choices recorded on a permanent.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ChosenMarks {
    pub creature_type: u16,
    pub colour: Option<u8>,
    pub word: Option<u16>,
    pub size: Option<u8>,
}
/// CR 607 linked-object pair (`link <= 0x00FF`) using listed positions.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LinkedObject {
    pub source: Named,
    pub linked: Named,
    pub link_id: u8,
}
/// Non-tag object mark from the links pool, seat-relativized where applicable.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ObjectMark {
    pub kind: u16,
    pub value: u16,
}

impl SeatView<'_> {
    fn obj_at(&self, at: u16) -> Option<(u16, &Slot, u32)> {
        let (_, slot) = self.listed_at(at)?;
        let s = self.b.slots.get(usize::from(slot))?;
        Some((
            slot,
            s,
            ObjRef {
                slot,
                incarnation: s.incarnation,
            }
            .to_u32(),
        ))
    }

    fn resolve_seen(&self, raw: u32) -> Option<u16> {
        let slot = resolve(self.b.slots, ObjRef::from_u32(raw))?;
        self.b
            .slots
            .get(usize::from(slot))
            .is_some_and(|s| seat_view::sees(s, self.seat, self.b.n))
            .then_some(slot)
    }

    fn live_links(&self) -> impl Iterator<Item = &LinkedAbilityRecord> {
        let (links, free) = (self.b.links(), self.b.links_free());
        used_rows(free, links.len()).filter_map(move |i| links.get(i))
    }

    /// Layer-6 granted abilities on `at`, gated on `known || public_chars`. Zero alloc.
    pub fn granted_abilities(&self, at: u16, mut f: impl FnMut(GrantedAbility)) {
        if let Some((slot, s, _)) = self.obj_at(at)
            && (seat_view::sees(s, self.seat, self.b.n) || seat_view::public_chars(s, self.b.n))
            && let Some(v) = self.b.chars.as_ref()
            && usize::from(slot) < v.s
            && chars::granted_high_water(v.chars_spill) != 0
        {
            let (head, count) = chars::grants_at(v.chars, usize::from(slot));
            if head != 0 && count != 0 {
                let sp = v.chars_spill;
                chars::granted_routines(sp, head, count)
                    .for_each(|r| f(GrantedAbility::Routine(r)));
                chars::granted_protections(sp, head, count)
                    .for_each(|p| f(GrantedAbility::Protection(p)));
                chars::granted_protections_chosen(sp, head, count)
                    .for_each(|(p, _)| f(GrantedAbility::Protection(p)));
                chars::granted_landwalks(sp, head, count)
                    .for_each(|w| f(GrantedAbility::Landwalk(w)));
            }
        }
    }

    /// Active continuous effects visible to this seat in walk order. Static
    /// entries whose source is hidden from this seat are skipped. Zero alloc.
    pub fn continuous_effects(&self, mut f: impl FnMut(ActiveCe)) {
        if let Some(v) = self.b.chars.as_ref() {
            for e in ce::entries(v) {
                if let Some(active) = self.project_ce(&e) {
                    f(active);
                }
            }
        }
    }

    fn project_ce(&self, e: &CeEntry) -> Option<ActiveCe> {
        let is_static = e.record == ce::NO_RECORD;
        let mut out = ActiveCe {
            source: Named::None,
            is_static,
            layer: e.layer,
            routine: e.routine,
            part: e.part,
            flags: e.flags,
            scope: self.decode_scope(e.scope),
            value: 0,
            controller: None,
            dur_kind: dur::INDEFINITE,
            until_object: Named::None,
            until_num: 0,
            regs: [0; 3],
        };
        if is_static {
            (out.source, out.value) = (self.named_slot(self.resolve_seen(e.src)?), e.value);
            return Some(out);
        }
        let k = usize::from(e.record);
        let free = self
            .b
            .ce_free()
            .get(k / 32)
            .is_some_and(|&w| w & (1 << (k % 32)) != 0);
        let r = (!free).then(|| self.b.ce().get(k)).flatten()?;
        out.source = self.named_obj_ref(e.src);
        out.controller = Some(self.rel(r.controller()));
        out.dur_kind = r.dur_kind;
        match r.dur_kind {
            dur::WHILE_ON_BATTLEFIELD | dur::WHILE_CONTROLLED | dur::WHILE_TAPPED => {
                out.until_object = self.named_obj_ref(r.until)
            }
            dur::UNTIL_STEP | dur::WHILE_COUNTER => out.until_num = r.until,
            _ => {}
        }
        out.regs = r.regs;
        if r.flags() & ce_flag::COPY != 0
            && copy_val::face(copy_val::from_regs(out.regs)) & copy_val::PROFILE != 0
        {
            out.regs[0] = 0;
        }
        Some(out)
    }

    /// Listed positions in locked target set `set_id` (`0..16`), skipping unlisted slots.
    pub fn ce_locked_targets(&self, set_id: u8, mut f: impl FnMut(u16)) {
        let (set, sets) = (usize::from(set_id), ce_scope::SETS as usize);
        let stride = self.b.locked().len() / sets;
        if set >= sets {
            return;
        }
        let Some(words) = self.b.locked().get(set * stride..(set + 1) * stride) else {
            return;
        };
        for (wi, &(mut m)) in words.iter().enumerate() {
            while m != 0 {
                let slot = 32 * wi + m.trailing_zeros() as usize;
                m &= m - 1;
                if let Some(pos) = u16::try_from(slot).ok().and_then(|s| self.position(s)) {
                    f(pos);
                }
            }
        }
    }

    /// As-enters CR 607 / 614.12 choices recorded on `at`, fenced on `known`. Zero alloc.
    pub fn chosen_marks(&self, at: u16) -> ChosenMarks {
        let mut out = ChosenMarks::default();
        if let Some((_, s, obj)) = self.obj_at(at)
            && seat_view::sees(s, self.seat, self.b.n)
        {
            for rec in self.live_links().filter(|r| r.owner == obj) {
                apply_chosen(&mut out, rec.link, rec.value);
            }
        }
        out
    }

    /// CR 607 linked-object pairs (`link <= 0x00FF`) involving `at` (`HIDEAWAY` & `LINK`).
    /// Skips rows whose owner slot is hidden (`seat_view::redact_links`). Zero alloc.
    pub fn linked_objects(&self, at: u16, mut f: impl FnMut(LinkedObject)) {
        let Some((_, _, obj)) = self.obj_at(at) else {
            return;
        };
        let obj_tag = link::tag(obj);
        for rec in self.live_links().filter(|r| r.link <= link::CARD.1) {
            let Some(owner) = self.resolve_seen(rec.owner) else {
                continue;
            };
            let linked = if rec.owner == obj {
                self.named_tag(rec.value)
            } else if obj_tag != 0 && rec.value == obj_tag {
                self.named_slot(owner)
            } else {
                continue;
            };
            f(LinkedObject {
                source: Named::Object(at),
                linked,
                link_id: rec.link as u8,
            });
        }
    }

    /// Non-tag engine marks owned by `at`, skipping tag-valued and internal row-index
    /// marks (`HELD`, `ENTRY_COPY`) and relativizing seat bits. Hidden objects expose
    /// only `seat_view::PUBLIC_LINKS` (excluding `HELD`). Zero alloc.
    pub fn object_marks(&self, at: u16, mut f: impl FnMut(ObjectMark)) {
        let Some((_, s, obj)) = self.obj_at(at) else {
            return;
        };
        let known = seat_view::sees(s, self.seat, self.b.n);
        for rec in self.live_links().filter(|r| r.owner == obj) {
            if link::is_tag_valued(rec.link)
                || matches!(rec.link, link::HELD | link::ENTRY_COPY)
                || (!known && !seat_view::link_is_public(rec.link))
            {
                continue;
            }
            let value = self.rel_mark_value(rec.link, rec.value);
            f(ObjectMark {
                kind: rec.link,
                value,
            });
        }
    }

    fn rel_mark_value(&self, kind: u16, val: u16) -> u16 {
        match kind {
            link::EXERT | link::DAMAGE_SEAT | link::DAMAGE_SEAT_ANY | link::ATTACKED_SEATS => {
                let mut out = val & !0x00FF;
                for seat in 0..self.seats().min(MAX_SEATS) as u8 {
                    if val & (1u16 << seat) != 0 {
                        out |= 1u16 << self.rel(seat);
                    }
                }
                out
            }
            link::FORETOLD
            | link::PLOTTED
            | link::WARPED
            | link::EXILE_PERMIT
            | link::EXILE_HELD
            | link::TURN_RULE
            | link::GAME_RULE => (val & !7) | (u16::from(self.rel((val & 7) as u8)) & 7),
            link::CAST_THIS_TURN => u16::from(self.rel(val as u8)),
            _ => val,
        }
    }

    fn named_obj_ref(&self, raw: u32) -> Named {
        if raw == 0 || raw == SOURCELESS {
            Named::None
        } else {
            self.resolve_listed(raw)
                .map_or(Named::Unlisted, Named::Object)
        }
    }

    fn decode_scope(&self, scope: u32) -> CeScope {
        if scope == ce_scope::NONE {
            CeScope::Global
        } else if let Some(set_id) = ce_scope::set(scope) {
            CeScope::LockedSet(set_id as u8)
        } else {
            CeScope::Object(self.named_obj_ref(scope))
        }
    }

    fn named_tag(&self, val: u16) -> Named {
        let (slot, inc) = (val & 0x0FFF, val >> 12);
        match self.b.slots.get(usize::from(slot)) {
            Some(s) if val != 0 && s.zone != zone::NONE && (s.incarnation & 0x000F) == inc => {
                self.named_slot(slot)
            }
            _ => Named::Unlisted,
        }
    }
}

fn apply_chosen(out: &mut ChosenMarks, kind: u16, val: u16) {
    match kind {
        link::CHOSEN_TYPE if out.creature_type == 0 && val < chosen::MARK_NONE => {
            out.creature_type = val
        }
        link::CHOSEN_COLOUR if out.colour.is_none() && val < u16::from(chosen::colour::COUNT) => {
            out.colour = Some(val as u8);
        }
        link::CHOSEN_WORD if out.word.is_none() && val < chosen::MARK_NONE => out.word = Some(val),
        link::CHOSEN_SIZE if out.size.is_none() && val < u16::from(chosen::SIZE_COUNT) => {
            out.size = Some(val as u8);
        }
        _ => {}
    }
}
