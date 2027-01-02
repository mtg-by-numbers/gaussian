//! Layer-6 granted abilities ([`GrantedAbility`]), active continuous effects
//! ([`ActiveCe`], [`CeScope`]), and CR 607 linked-ability values & object marks
//! ([`ChosenMarks`], [`LinkedObject`], [`ObjectMark`]) projected through
//! [`SeatView`].
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md),
//! [12-state-blob.md](../../../../docs/hld/12-state-blob.md). Zero allocation;
//! never exposes raw slots, `ObjRef`s, record ids, or 16-bit link tags.

use gx_core::marks::{link, used_rows};
use gx_prog::chosen::{self, given, kind};
use gx_state::event::emit::{SOURCELESS, ce_flag, ce_scope, dur, secret};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d06_layers::{CeEntry, CeRecord};
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;
use gx_view::ce::part::{copy_val, layer};
use gx_view::{act_sets, ce, chars, seat_view};

use super::extra::copy_of;
use super::{MAX_SEATS, Named, Object, ObjectExtra, Operand, Pending, Place, SeatView};
use crate::facts::{AbilityFacts, CardFacts};

/// Layer-6 dynamically granted ability read from `chars_spill` (CR 113.10, 613.1f).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GrantedAbility {
    Routine(u16),
    Protection(u8),
    Landwalk(u8),
    /// The colour byte and the card types of every granted "hexproof from [quality]" (CR 702.11d).
    HexproofFrom(u8, u16),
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
/// The choices a permanent keeps from when it entered, or a spell or ability from when it resolved (CR 607.2d, 614.12a).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ChosenMarks {
    /// The value of each kind of `gx_prog::chosen::ROWS`, in its order, so that no kind is left out; a player is
    /// relative to the viewer, an object its listed position. A subtype may be of a creature or a land: the program knows which.
    pub by_kind: [Option<u16>; chosen::ROWS.len()],
}
impl ChosenMarks {
    /// The value chosen of `kind` ([`gx_prog::chosen::kind`]).
    pub fn of(&self, kind: u8) -> Option<u16> {
        let row = usize::from(kind).checked_sub(1)?;
        self.by_kind.get(row).copied().flatten()
    }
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
                    .for_each(|(p, _)| f(GrantedAbility::Protection(p)));
                chars::granted_protections_chosen(sp, head, count)
                    .for_each(|(p, ..)| f(GrantedAbility::Protection(p)));
                chars::granted_landwalks(sp, head, count)
                    .for_each(|w| f(GrantedAbility::Landwalk(w)));
                let (from, _) = chars::granted_hexproofs(sp, head, count);
                if from != (0, 0) {
                    f(GrantedAbility::HexproofFrom(from.0, from.1));
                }
            }
        }
    }

    /// The activated abilities the object at `at` has now, as `f(number, facts)`: those its up face
    /// prints, or the face it is a copy of (CR 712.6d, 707.2), unless it lost them (CR 613.1f), then
    /// those an effect gives it (CR 113.10a). The number is the ability index of an `ACTIVATE` or
    /// `MANA` action ([`super::Act::ability`]): one index space, the given ones after all that the
    /// face prints (`gx_view::act_sets::ability_at`). The mana ability of a basic land type an effect
    /// gave (CR 305.6) is told only with the program attached. None of a card the seat does not know,
    /// and none past the facts' [`crate::facts::ABILITIES`] printed ones. Zero alloc.
    pub fn abilities_now(&self, at: u16, facts: &CardFacts, mut f: impl FnMut(u8, &AbilityFacts)) {
        let Some((l, slot)) = self.listed_at(at) else {
            return;
        };
        let (si, Some(s)) = (usize::from(slot), self.b.slots.get(usize::from(slot))) else {
            return;
        };
        let v = self.b.chars.as_ref().filter(|v| si < v.s);
        let copies = l.place == Place::Battlefield && v.is_some_and(|v| chars::copies(v.ce_orders));
        let (card, face) = if copies {
            copy_of(self.b.chars(si))
        } else if s.status & zone::status::FACE_DOWN != 0 || s.face & copy_val::PROFILE != 0 {
            (0, 0)
        } else {
            (s.card, s.face)
        };
        let card = if seat_view::sees(s, self.seat, self.b.n) {
            card
        } else {
            0
        };
        let shown = facts.get(card, face);
        let face = shown.map_or(face, |r| r.ability_face);
        let printed = facts.get(card, face);
        let lost = match (v, self.prog) {
            (Some(v), Some(p)) => act_sets::printed_lost_at(p, v, Some((card, face)), si),
            (Some(v), None) if chars::flags_at(v.chars, si) & chars::ch_flag::LOST_ALL != 0 => {
                u16::MAX
            }
            _ => 0,
        };
        for (i, a) in (0u8..).zip(printed.into_iter().flat_map(|r| r.abilities())) {
            if lost >> i & 1 == 0 {
                f(i, a);
            }
        }
        let mut next = printed.map_or(0, |r| r.activated);
        let mut give = |r: u16| {
            if let Some(a) = facts.given(r) {
                f(next, a);
                next = next.saturating_add(1);
            }
        };
        self.granted_abilities(at, |g| {
            if let GrantedAbility::Routine(r) = g {
                give(r);
            }
        });
        if let (Some(p), Some(e)) = (self.prog, self.b.chars(si))
            && l.place == Place::Battlefield
        {
            let basic = act_sets::basic_mana_mask(p, &e, printed.map(|_| (card, face)));
            (0u16..5)
                .filter(|c| basic >> c & 1 != 0)
                .for_each(|c| give(act_sets::BASIC_MANA_ROUTINE_BASE + c));
        }
    }

    /// Whether any visible layer-1a copy continuous effect is active
    /// (CR 613.2a). Fast-paths via [`chars::copies`] (one header bit read)
    /// when no copy effect exists, and verifies visibility of leading layer-1a
    /// entries when one does. Returns `false` when `chars` is not attached.
    #[inline]
    pub fn has_copy_ce(&self) -> bool {
        let Some(v) = self.b.chars.as_ref() else {
            return false;
        };
        if !chars::copies(v.ce_orders) {
            return false;
        }
        for e in ce::entries(v) {
            if e.layer != layer::L1A {
                break;
            }
            if self.project_ce(&e).is_some() {
                return true;
            }
        }
        false
    }

    /// Active continuous effects visible to this seat in walk order, then those made that do nothing yet
    /// ([`dur::asleep`], CR 611.2a), oldest first. Static entries whose source is hidden from this seat are
    /// skipped. Zero alloc.
    pub fn continuous_effects(&self, mut f: impl FnMut(ActiveCe)) {
        if let Some(v) = self.b.chars.as_ref() {
            for e in ce::entries(v) {
                if let Some(active) = self.project_ce(&e) {
                    f(active);
                }
            }
        }
        // One entry an effect, which names its first part: that is the whole of what it will do.
        let mut after = None;
        while let Some((at, r)) = self.next_asleep(after) {
            let e = CeEntry {
                src: r.src,
                scope: r.scope,
                routine: r.routine,
                part: r.part,
                layer: r.layer,
                record: at.1,
                ..CeEntry::ZERO
            };
            if let Some(waits) = self.project_ce(&e) {
                f(waits);
            }
            after = Some(at);
        }
    }

    /// The effect that does nothing yet next after `after` by time and row, with its own.
    fn next_asleep(&self, after: Option<(u32, u16)>) -> Option<((u32, u16), &CeRecord)> {
        let rows = self.b.ce();
        used_rows(self.b.ce_free(), rows.len())
            .filter_map(|k| rows.get(k).map(|r| ((r.ts, k as u16), r)))
            .filter(|&(at, r)| dur::asleep(r.dur_kind) && after.is_none_or(|a| at > a))
            .min_by_key(|&(at, _)| at)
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
            dur::WHILE_ON_BATTLEFIELD
            | dur::WHILE_CONTROLLED
            | dur::WHILE_TAPPED
            | dur::WHILE_CONTROLLED_AND_TAPPED
            | dur::WHILE_PHASED_IN
            | dur::UNTIL_CAST
            | dur::WHILE_IN_EXILE => out.until_object = self.named_obj_ref(r.until),
            dur::UNTIL_STEP
            | dur::WHILE_COUNTER
            | dur::DURING_ADDED_COMBAT
            | dur::WHILE_AFFECTED_TAPPED
            | dur::DURING_EXTRA_TURN => {
                out.until_num = r.until;
            }
            // Whether it was made this turn, so that this is not its last one.
            dur::END_OF_YOUR_NEXT_TURN => {
                out.until_num = u32::from(r.until == self.b.turn.turn_no);
            }
            // Whose turn it waits for: a player's, or that of whoever controls its object by then.
            dur::DURING_NEXT_TURN_OF if r.until == dur::OF_ITS_CONTROLLER => {
                out.until_num = r.until;
            }
            dur::DURING_NEXT_TURN_OF => out.until_num = u32::from(self.rel(r.until as u8)),
            // Whether it was made in the combat phase that goes on, which is not its last.
            dur::END_OF_COMBAT_OF => {
                let turn = &self.b.turn;
                let now = dur::combat_phase(turn.active, self.b.phase, turn.turn_no);
                out.until_num = u32::from(r.until == now);
            }
            _ => {}
        }
        out.regs = r.regs;
        if r.flags() & ce_flag::COPY != 0
            && copy_val::face(copy_val::from_regs(out.regs)) & copy_val::PROFILE != 0
        {
            out.regs[0] = 0;
        }
        if r.layer == layer::L1A {
            // The number of a copy effect only tells it from others (CR 607.5).
            out.regs[gx_view::chars::chosen::EFFECT_NUMBER] = 0;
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
                let Some(k) = chosen::of_link(rec.link) else {
                    continue;
                };
                let kept = out.by_kind.get_mut(usize::from(k).wrapping_sub(1));
                let Some((r, v)) = chosen::row(k).zip(kept) else {
                    continue;
                };
                let value = |v| match (r.ask, self.named_tag(v)) {
                    (chosen::Question::Object, Named::Object(at)) => Some(at),
                    (chosen::Question::Object, _) => None,
                    _ => Some(self.rel_mark_value(rec.link, v)),
                };
                *v = v.or_else(|| r.ask.read(rec.value).and_then(value));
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
        let answers = secret::known(self.b.seat_facts, self.seat);
        for rec in self.live_links().filter(|r| r.owner == obj) {
            if link::is_tag_valued(rec.link)
                || matches!(rec.link, link::HELD | link::ENTRY_COPY)
                || (!known && !seat_view::link_is_public(rec.link))
            {
                continue;
            }
            // CR 101.4: that a seat has chosen is no secret; what it chose is, until all are revealed.
            let hides = rec.link == link::SECRET_CHOICE && secret::hidden(rec.value, answers);
            let value = if hides {
                secret::covered(rec.value)
            } else {
                rec.value
            };
            let value = self.rel_mark_value(rec.link, value);
            f(ObjectMark {
                kind: rec.link,
                value,
            });
        }
    }

    fn rel_mark_value(&self, kind: u16, val: u16) -> u16 {
        match kind {
            link::EXERT
            | link::DAMAGE_SEAT
            | link::DAMAGE_SEAT_ANY
            | link::ATTACKED_SEATS
            | link::ATTACKED_PLAYERS
            | link::LAST_ATTACKS => {
                let mut out = val & !0x00FF;
                for seat in 0..self.seats().min(MAX_SEATS) as u8 {
                    if val & (1u16 << seat) != 0 {
                        out |= 1u16 << self.rel(seat);
                    }
                }
                out
            }
            // Two masks of seats (`gx_prog::spell::tally::COUNTERS_PUT`).
            link::COUNTERS_PUT => {
                let turned = |m: u16| {
                    (0..self.seats().min(MAX_SEATS) as u8)
                        .filter(|&s| m >> s & 1 != 0)
                        .fold(0u16, |m, s| m | 1 << self.rel(s))
                };
                turned(val & 0xFF) | turned(val >> 8) << 8
            }
            link::FORETOLD
            | link::PLOTTED
            | link::WARPED
            | link::PLAY_PERMIT
            | link::TURN_RULE
            | link::TURN_RULE_PAGE
            | link::GAME_RULE
            | link::UNTAP_SKIP => (val & !7) | (u16::from(self.rel((val & 7) as u8)) & 7),
            link::SECRET_CHOICE => secret::turned(val, |s| self.rel(s)),
            link::CHOSEN_PLAYER => u16::from(self.rel(val as u8)),
            // The number of the copy effect only tells it from others (CR 607.5).
            link::GIVEN_CHOICE => match given::read(val) {
                (k @ kind::PLAYER, s, _) => u16::from(k) << 8 | u16::from(self.rel(s as u8)),
                (k, v, _) => u16::from(k) << 8 | v,
            },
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

    /// Whether the store currently holds any live link/mark record.
    #[inline]
    fn has_live_links(&self) -> bool {
        let total = self.b.links().len();
        self.b.links_free().iter().enumerate().any(|(wi, &w)| {
            let rem = total.saturating_sub(wi * 32);
            if rem == 0 {
                return false;
            }
            let mask = if rem >= 32 {
                u32::MAX
            } else {
                (1u32 << rem) - 1
            };
            (!w & mask) != 0
        })
    }

    /// Lightweight deterministic 128-bit redacted fingerprint over all
    /// redacted [`SeatView`] inputs and `p` (seats, turn/step/active/priority,
    /// posing context, visible objects + extras + counters + grants + marks,
    /// revealed opponent hand cards, known library cards, combat/stack
    /// relations, continuous effects, and decoded legal actions) with zero
    /// heap allocation.
    ///
    /// Strictly obeys information-set redaction: two states identical through
    /// `SeatView` (e.g. differing only in hidden hand/library cards or order,
    /// or face-down hidden identities) produce the exact same `(u64, u64)`.
    pub fn state_hash(&self, p: &Pending<'_>) -> (u64, u64) {
        let mut h = Hasher128::new();
        self.hash_header(&mut h, p);
        self.hash_seats(&mut h);
        self.hash_objects(&mut h);
        self.hash_known_hidden(&mut h);
        self.hash_relations(&mut h);
        self.hash_ces(&mut h);
        self.hash_options(&mut h, p);
        h.finish()
    }

    fn hash_header(&self, h: &mut Hasher128, p: &Pending<'_>) {
        h.tag(1);
        let seats = self.seats();
        h.mix(
            (seats as u64)
                | (u64::from(self.step()) << 8)
                | (u64::from(self.active()) << 16)
                | (u64::from(self.priority()) << 24)
                | (u64::from(self.turn()) << 32),
        );
        h.mix(
            (self.stack_len() as u64)
                | (u64::from(p.kind as u8) << 16)
                | (u64::from(p.topic as u8) << 24)
                | (u64::from(self.rel(p.answerer)) << 32)
                | (u64::from(p.name_count) << 40),
        );
        let pc = self.posing_context(p);
        h.mix(
            u64::from(pc.source_object.unwrap_or(u16::MAX))
                | (u64::from(pc.choose_kind) << 16)
                | (u64::from(pc.cursor) << 24)
                | (u64::from(pc.min) << 32)
                | (u64::from(pc.max) << 40)
                | (u64::from(pc.role as u8) << 48),
        );
    }

    fn hash_seats(&self, h: &mut Hasher128) {
        h.tag(2);
        let seats = self.seats().min(MAX_SEATS);
        for r in 0..seats as u8 {
            let f = self.seat_facts(r);
            h.mix(
                u64::from(f.rel)
                    | (u64::from(f.left) << 8)
                    | (u64::from(f.designations) << 16)
                    | (u64::from(f.lands_played) << 24)
                    | (u64::from(f.life as u32) << 32),
            );
            h.mix(
                u64::from(f.poison)
                    | (u64::from(f.rad) << 16)
                    | (u64::from(f.energy) << 32)
                    | (u64::from(f.hand) << 48),
            );
            h.mix(
                u64::from(f.library)
                    | (u64::from(f.graveyard) << 16)
                    | (u64::from(f.commander_damage) << 32)
                    | (u64::from(f.commander_casts) << 40)
                    | (u64::from(f.mana_other) << 48),
            );
            h.mix(
                u64::from(f.mana[0])
                    | (u64::from(f.mana[1]) << 16)
                    | (u64::from(f.mana[2]) << 32)
                    | (u64::from(f.mana[3]) << 48),
            );
            let th = self.turn_history(r);
            h.mix(
                u64::from(f.mana[4])
                    | (u64::from(f.mana[5]) << 16)
                    | (u64::from(th.life_gained) << 32)
                    | (u64::from(th.life_lost) << 48),
            );
            h.mix(
                u64::from(th.draws)
                    | (u64::from(th.casts) << 16)
                    | (u64::from(th.creatures_died) << 32)
                    | (u64::from(th.damage_taken) << 48),
            );
            h.mix(u64::from(th.nonland_entered));
        }
    }

    fn hash_objects(&self, h: &mut Hasher128) {
        h.tag(3);
        let has_grants = self
            .b
            .chars
            .as_ref()
            .is_some_and(|v| chars::granted_high_water(v.chars_spill) != 0);
        let has_links = self.has_live_links();
        let mut count = 0u64;
        self.for_each_object_full(|o, ex| {
            hash_object_core(h, &o);
            hash_object_extra(h, &ex);
            if o.more_counters {
                self.hash_spill_counters(h, o.at);
            }
            if has_grants {
                self.hash_grants(h, o.at);
            }
            if has_links {
                self.hash_obj_links_marks(h, o.at);
            }
            count += 1;
        });
        h.mix(count);
    }

    fn hash_spill_counters(&self, h: &mut Hasher128, at: u16) {
        h.tag(31);
        let mut n = 0u64;
        self.spill_counters(at, |kind, count| {
            h.mix((u64::from(kind) << 32) | u64::from(count));
            n += 1;
        });
        h.mix(n);
    }

    fn hash_grants(&self, h: &mut Hasher128, at: u16) {
        let mut n = 0u64;
        self.granted_abilities(at, |g| {
            let w = match g {
                GrantedAbility::Routine(r) => (1u64 << 32) | u64::from(r),
                GrantedAbility::Protection(p) => (2u64 << 32) | u64::from(p),
                GrantedAbility::Landwalk(l) => (3u64 << 32) | u64::from(l),
                GrantedAbility::HexproofFrom(c, t) => {
                    (4u64 << 32) | u64::from(t) << 8 | u64::from(c)
                }
            };
            h.mix(w);
            n += 1;
        });
        h.mix(n);
    }

    fn hash_obj_links_marks(&self, h: &mut Hasher128, at: u16) {
        let cm = self.chosen_marks(at);
        for v in cm.by_kind {
            h.mix(v.map_or(u64::MAX, u64::from));
        }
        let (mut m0, mut m1, mut mn) = (0u64, 0u64, 0u64);
        self.object_marks(at, |m| {
            let mut sub = Hasher128::new();
            sub.mix((u64::from(m.kind) << 16) | u64::from(m.value));
            let (a, b) = sub.finish();
            m0 = m0.wrapping_add(a);
            m1 = m1.wrapping_add(b);
            mn += 1;
        });
        h.mix(mn);
        h.mix(m0);
        h.mix(m1);

        let (mut l0, mut l1, mut ln) = (0u64, 0u64, 0u64);
        self.linked_objects(at, |lo| {
            let mut sub = Hasher128::new();
            sub.mix(u64::from(lo.link_id));
            hash_named(&mut sub, lo.source);
            hash_named(&mut sub, lo.linked);
            let (a, b) = sub.finish();
            l0 = l0.wrapping_add(a);
            l1 = l1.wrapping_add(b);
            ln += 1;
        });
        h.mix(ln);
        h.mix(l0);
        h.mix(l1);
    }

    fn hash_known_hidden(&self, h: &mut Hasher128) {
        h.tag(4);
        let seats = self.seats().min(MAX_SEATS) as u8;
        // Opponent revealed hand cards are combined order-independently so
        // shuffling an opponent's hand never alters the fingerprint.
        for r in 1..seats {
            let (mut s0, mut s1, mut n) = (0u64, 0u64, 0u64);
            self.revealed_hand_objects(r, |o| {
                let mut sub = Hasher128::new();
                hash_object_core(&mut sub, &o);
                let (a, b) = sub.finish();
                s0 = s0.wrapping_add(a);
                s1 = s1.wrapping_add(b);
                n += 1;
            });
            h.mix((u64::from(r) << 32) | n);
            h.mix(s0);
            h.mix(s1);
        }
        h.tag(5);
        for r in 0..seats {
            let mut n = 0u64;
            self.known_library_objects(r, |pos, o| {
                h.mix((u64::from(r) << 16) | u64::from(pos));
                hash_object_core(h, &o);
                n += 1;
            });
            h.mix(n);
        }
    }

    fn hash_relations(&self, h: &mut Hasher128) {
        h.tag(6);
        let mut na = 0u64;
        for a in self.attacks() {
            h.mix(u64::from(a.attacker));
            hash_named(h, a.target);
            na += 1;
        }
        h.mix(na);
        let mut nb = 0u64;
        for b in self.blocks() {
            h.mix((u64::from(b.blocker) << 16) | u64::from(b.attacker));
            nb += 1;
        }
        h.mix(nb);
        let mut nt = 0u64;
        for t in self.stack_targets() {
            h.mix((u64::from(t.source) << 8) | u64::from(t.index));
            hash_named(h, t.target);
            nt += 1;
        }
        h.mix(nt);
    }

    fn hash_ces(&self, h: &mut Hasher128) {
        h.tag(7);
        let mut n = 0u64;
        self.continuous_effects(|c| {
            hash_named(h, c.source);
            h.mix(
                u64::from(c.is_static)
                    | (u64::from(c.layer) << 8)
                    | (u64::from(c.part) << 16)
                    | (u64::from(c.flags) << 24)
                    | (u64::from(c.routine) << 32)
                    | (u64::from(c.value as u16) << 48),
            );
            h.mix(
                u64::from(c.controller.unwrap_or(u8::MAX))
                    | (u64::from(c.dur_kind) << 8)
                    | (u64::from(c.until_num) << 16),
            );
            hash_named(h, c.until_object);
            h.mix(
                u64::from(c.regs[0] as u16)
                    | (u64::from(c.regs[1] as u16) << 16)
                    | (u64::from(c.regs[2] as u16) << 32),
            );
            match c.scope {
                CeScope::Global => h.mix(0),
                CeScope::Object(obj) => {
                    h.mix(1);
                    hash_named(h, obj);
                }
                CeScope::LockedSet(id) => {
                    h.mix(2 | (u64::from(id) << 8));
                    let mut ln = 0u64;
                    self.ce_locked_targets(id, |pos| {
                        h.mix(u64::from(pos));
                        ln += 1;
                    });
                    h.mix(ln);
                }
            }
            n += 1;
        });
        h.mix(n);
    }

    fn hash_options(&self, h: &mut Hasher128, p: &Pending<'_>) {
        h.tag(8);
        let Ok(opts) = self.options(p) else {
            h.tag(0xDEAD);
            return;
        };
        let op_word = match opts.operand() {
            Operand::Target => 1,
            Operand::Object { base } => 2 | (u64::from(base) << 8),
            Operand::Library => 3,
            Operand::Seat => 4,
            Operand::Number => 5,
            Operand::Unknown => 6,
            Operand::Name => 7,
            Operand::TapPay => 8,
        };
        h.mix((opts.len() as u64) | (op_word << 24));
        for act in opts.iter() {
            h.mix(
                u64::from(act.class)
                    | (u64::from(act.ability) << 8)
                    | (u64::from(act.face) << 16)
                    | (u64::from(act.mode) << 24)
                    | (u64::from(act.value as u32) << 32),
            );
            hash_named(h, act.subject);
            hash_named(h, act.target);
            hash_named(h, act.attacker);
        }
    }
}

struct Hasher128 {
    h0: u64,
    h1: u64,
}

impl Hasher128 {
    const fn new() -> Self {
        Self {
            h0: 0x243f_6a88_85a3_08d3,
            h1: 0x1319_8a2e_0370_7344,
        }
    }

    #[inline(always)]
    fn mix(&mut self, x: u64) {
        let a = (self.h0 ^ x).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let b = (self.h1 ^ x.rotate_left(32)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        self.h0 = (a ^ (a >> 29)).wrapping_add(b.rotate_left(17));
        self.h1 = (b ^ (b >> 31)).wrapping_add(a.rotate_left(23));
    }

    #[inline(always)]
    fn tag(&mut self, domain: u64) {
        self.mix(domain ^ 0x94d0_49bb_1331_11eb);
    }

    #[inline(always)]
    fn finish(mut self) -> (u64, u64) {
        self.mix(0x6a09_e667_f3bc_c908);
        self.mix(self.h0 ^ self.h1.rotate_left(31));
        let mut a = self.h0;
        a = (a ^ (a >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        a = (a ^ (a >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        a ^= a >> 31;
        let mut b = self.h1;
        b = (b ^ (b >> 30)).wrapping_mul(0x94d0_49bb_1331_11eb);
        b = (b ^ (b >> 27)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        b ^= b >> 31;
        (a, b)
    }
}

#[inline(always)]
fn hash_named(h: &mut Hasher128, n: Named) {
    let w = match n {
        Named::None => 0,
        Named::Seat(r) => (1u64 << 56) | u64::from(r),
        Named::Object(at) => (2u64 << 56) | u64::from(at),
        Named::Unlisted => 3u64 << 56,
        Named::Card { card, nth } => (4u64 << 56) | (u64::from(card) << 8) | u64::from(nth),
        Named::NameRange { first, count } => {
            h.mix((5u64 << 56) | u64::from(first));
            u64::from(count)
        }
    };
    h.mix(w);
}

#[inline(always)]
fn hash_object_core(h: &mut Hasher128, o: &Object) {
    let flags = u64::from(o.known)
        | (u64::from(o.commander) << 1)
        | (u64::from(o.more_counters) << 2)
        | (u64::from(o.by_toughness) << 3);
    h.mix(
        u64::from(o.at)
            | (u64::from(o.place as u8) << 16)
            | (u64::from(o.zone_seat.unwrap_or(u8::MAX)) << 24)
            | (u64::from(o.card) << 32)
            | (flags << 48),
    );
    h.mix(
        u64::from(o.owner)
            | (u64::from(o.controller) << 8)
            | (u64::from(o.status) << 16)
            | (u64::from(o.damage) << 32)
            | (u64::from(o.attached.unwrap_or(u16::MAX)) << 48),
    );
    h.mix(
        u64::from(o.types)
            | (u64::from(o.colours) << 16)
            | (u64::from(o.mana_value) << 24)
            | (u64::from(o.power as u16) << 32)
            | (u64::from(o.toughness as u16) << 48),
    );
    h.mix(o.keywords);
    if (o.counters[0].1 | o.counters[1].1 | o.counters[2].1) != 0 {
        for &(k, n) in &o.counters {
            h.mix((u64::from(k) << 32) | u64::from(n));
        }
    }
}

#[inline(always)]
fn hash_object_extra(h: &mut Hasher128, ex: &ObjectExtra) {
    let flags = u64::from(ex.all_creature_types)
        | (u64::from(ex.cant_untap) << 1)
        | (u64::from(ex.case_solved) << 2);
    h.mix(
        u64::from(ex.face)
            | (u64::from(ex.cast_as) << 8)
            | (u64::from(ex.status_full) << 16)
            | (u64::from(ex.supertypes) << 32)
            | (u64::from(ex.n_sub) << 40)
            | (flags << 48)
            | (u64::from(ex.down_profile) << 56),
    );
    h.mix(
        u64::from(ex.ch_flags)
            | (u64::from(ex.stack_kind as u8) << 16)
            | (u64::from(ex.copy_face) << 24)
            | (u64::from(ex.stack_source.unwrap_or(u16::MAX)) << 32)
            | (u64::from(ex.stack_ability) << 48),
    );
    h.mix(
        u64::from(ex.cast_x)
            | (u64::from(ex.copy_card) << 16)
            | (u64::from(ex.protection) << 32)
            | (u64::from(ex.class_level) << 40)
            | (u64::from(ex.protector.unwrap_or(u8::MAX)) << 48),
    );
    if ex.facts_word != 0 {
        h.mix(ex.facts_word);
    }
    let ns = usize::from(ex.n_sub).min(8);
    if ns > 0 {
        h.mix(
            u64::from(ex.subtypes[0])
                | (u64::from(ex.subtypes[1]) << 16)
                | (u64::from(ex.subtypes[2]) << 32)
                | (u64::from(ex.subtypes[3]) << 48),
        );
        if ns > 4 {
            h.mix(
                u64::from(ex.subtypes[4])
                    | (u64::from(ex.subtypes[5]) << 16)
                    | (u64::from(ex.subtypes[6]) << 32)
                    | (u64::from(ex.subtypes[7]) << 48),
            );
        }
    }
}
