//! Extended read-only seat-view projections: extra per-object state
//! ([`ObjectExtra`]), spilled counters ([`SeatView::spill_counters`]),
//! posing-frame context ([`PosingContext`]: the source, the pick bounds left
//! and what a pick does, [`PickRole`]), per-seat turn history
//! ([`TurnHistory`]), and selectively known hidden-zone cards
//! ([`SeatView::revealed_hand_objects`], [`SeatView::known_library_objects`]).
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("The seat
//! view an encoder reads"), [12-state-blob.md](../../../../docs/hld/12-state-blob.md)
//! ("Redact"). Every method enforces the [`gx_view::seat_view::sees`] fence,
//! hands out listed positions rather than raw store slots, and allocates
//! nothing.

use core::mem::offset_of;

use gx_core::control::choose::PickRole;
use gx_core::control::choose::departed::{self, Departed};
use gx_core::control::{FrameKind, FrameRef, Topic, choose, frame_at, replace};
use gx_core::legal::{class, class_of};
use gx_state::event::emit::{SOURCELESS, class_level, frame, is_solved, protector_of};
use gx_state::event::{push_ability, tally};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::{FrameChoose, FrameResolve};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d10_combat::FrameDamage;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, status};
use gx_view::ce::part::copy_val;
use gx_view::{chars, repl_index, seat_view};

use super::object::decode_counters;
use super::{Listed, Object, Pending, Place, SeatView};

/// The signature bit of a transformed permanent.
const TURNED: u32 = chars::sig::STATUS + gx_prog::filter::status::TRANSFORMED;

const _: () = assert!(chars::sig::KEYWORDS == 80);

/// Maximum parent-frame hops followed from a `Choose` frame when locating the
/// posing object (cycle guard).
const MAX_FRAME_HOPS: usize = 8;

/// Target-stage `pc` base on a `TriggerOrder` frame (`control/trigger/targets.rs`).
const TRIGGER_TARGET_PC_BASE: u16 = 0x100;

/// What kind of stack object a listed object is (CR 405.1, 601, 602, 603).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum StackKind {
    /// Not on the stack.
    None = 0,
    /// A spell on the stack (`stack_source == 0`).
    Spell = 1,
    /// An activated ability on the stack (`push_ability::ACTIVATED` set).
    Activated = 2,
    /// A triggered ability on the stack (`stack_source != 0`, `ACTIVATED` clear).
    Triggered = 3,
}

/// Extended per-object fields of a listed object, read through the viewer's
/// redaction fence (`seat_view::sees` and `seat_view::public_chars`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectExtra {
    /// Active face index when known, else `0`.
    pub face: u8,
    /// Cast-as mode (`gx_state::event::emit::cast_as`) when readable, else `0`.
    pub cast_as: u8,
    /// Full `Slot.status` when known, else `Slot.status & PUBLIC_STATUS`.
    pub status_full: u16,
    /// Layer-4 supertypes byte from `ChEntry.signature` bits `16..23` when
    /// readable, else `0`.
    pub supertypes: u8,
    /// Layer-4 subtype ids compacted into the leading `n_sub` entries when
    /// readable, else `[0; 8]`.
    pub subtypes: [u16; 8],
    /// Number of valid entries in `subtypes`, clamped `<= 8`.
    pub n_sub: u8,
    /// Whether `ch_flag::ALL_CREATURE_TYPES` is set when readable.
    pub all_creature_types: bool,
    /// `ChEntry.flags` when readable, else `0`.
    pub ch_flags: u16,
    /// Kind of object on the stack (`StackKind::None` off the stack).
    pub stack_kind: StackKind,
    /// Listed position of resolved `Slot.stack_source` when on the stack and
    /// non-zero.
    pub stack_source: Option<u16>,
    /// `Slot.stack_ability` when on the stack and visible to the viewer.
    pub stack_ability: u16,
    /// X, or the number a cost recorded, when on the stack and visible to the viewer; one below 0 is 0
    /// (`gx_core::control::cast::paid_cost::shown_x`).
    pub cast_x: u16,
    /// Per-slot facts word (`Store.facts[slot]`) when known, else `0`.
    pub facts_word: u64,
    /// Face-down profile (`Slot.down`) when readable and face down, else `0`.
    pub down_profile: u8,
    /// Copiable card id from `ChEntry.copy` when readable and non-profile, else `0`.
    pub copy_card: u16,
    /// Copiable face index from `ChEntry.copy` when readable and non-profile, else `0`.
    pub copy_face: u8,
    /// Layer-6 protection byte (`ChEntry.protection`) when readable, else `0`.
    pub protection: u8,
    /// Whether a rule prevents untapping (`chars::cant_untap`), when readable.
    pub cant_untap: bool,
    /// Current Class level (CR 717.2) on the battlefield when readable, else `0`.
    pub class_level: u8,
    /// Whether a Case permanent is solved (CR 720.3) on the battlefield when readable.
    pub case_solved: bool,
    /// Relative battle protector seat (CR 310.9) on the battlefield when readable.
    pub protector: Option<u8>,
}

/// Context of the control frame posing an open decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct PosingContext {
    /// Listed position of the spell, permanent, or ability posing the decision.
    pub source_object: Option<u16>,
    /// `FrameChoose.ckind` when the posing frame is `Choose`, else `u8::MAX`.
    pub choose_kind: u8,
    /// Target, mode, pick, or combat-damage row cursor if applicable, else `0`.
    pub cursor: u8,
    /// Fewest picks still to make on a `Choose` pick list, clamped to the
    /// open candidates (`gx_core::control::choose::bounds`, CR 609.3); `1` for
    /// the legend rule's keep (CR 704.5j); else `0`.
    pub min: u8,
    /// Most picks still allowed, likewise; `0` for a decision with no pick list.
    pub max: u8,
    /// What a pick does to what it names ([`PickRole`]); a library choice in
    /// a resolution needs the program ([`SeatView::with_program`]), and reads
    /// [`PickRole::None`] without it.
    pub role: PickRole,
}

/// Current-turn history tallies for one seat (`gx_state::event::tally`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct TurnHistory {
    /// Life gained this turn (`tally::LIFE_GAINED`).
    pub life_gained: u16,
    /// Life lost this turn (`tally::LIFE_LOST`).
    pub life_lost: u16,
    /// Cards drawn this turn (`tally::DRAWS`).
    pub draws: u16,
    /// Spells cast this turn (`tally::CASTS`).
    pub casts: u16,
    /// Creatures owned by this seat that died this turn (`tally::CREATURES_DIED`).
    pub creatures_died: u16,
    /// Damage dealt to this seat this turn (`tally::DAMAGE_TAKEN`).
    pub damage_taken: u16,
    /// Nonland permanents that entered under this seat's control this turn
    /// (`tally::NONLAND_ENTERED`).
    pub nonland_entered: u16,
}

impl SeatView<'_> {
    /// Resolves listed position `at` to its listed zone descriptor and store slot.
    pub(super) fn listed_at(&self, at: u16) -> Option<(Listed, u16)> {
        let offs = self.offs();
        let (i, l) = self
            .zones()
            .enumerate()
            .find(|&(i, _)| offs[i] <= at && at < offs[i + 1])?;
        let l = *l;
        let slot = *self.b.zone(l.zone).get(usize::from(at - offs[i]))?;
        Some((l, slot))
    }

    /// The source of damage that choosing the listed object at `at` names when it is not that
    /// object (CR 609.7a): at such a choice an ability on the stack stands for its source
    /// that has ceased to exist, by its last known information. Its seats are absolute.
    pub fn departed_source(&self, at: u16) -> Option<Departed> {
        let (_, slot) = self.listed_at(at)?;
        let read = departed::Read {
            frames: (self.b.frames, self.b.used, self.b.top),
            n: self.b.n,
            slots: self.b.slots,
            targets: self.b.targets,
            lki: self.b.lki,
            lki_free: self.b.lki_free,
            links: self.b.links(),
            links_free: self.b.links_free(),
        };
        departed::shown(&read, slot)
    }

    /// Resolves a non-zero `ObjRef` word to its listed position, if live and listed.
    pub(super) fn resolve_listed(&self, raw: u32) -> Option<u16> {
        if raw == 0 || raw == SOURCELESS {
            return None;
        }
        resolve(self.b.slots, ObjRef::from_u32(raw)).and_then(|slot| self.position(slot))
    }

    fn frame_u8(&self, f: FrameRef, off: usize) -> Option<u8> {
        if off + 1 > usize::from(f.size) {
            return None;
        }
        self.b.frames.get(usize::from(f.at) + off).copied()
    }

    fn frame_u16(&self, f: FrameRef, off: usize) -> Option<u16> {
        if off + 2 > usize::from(f.size) {
            return None;
        }
        let a = usize::from(f.at) + off;
        let b = self.b.frames.get(a..a + 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    fn frame_u32(&self, f: FrameRef, off: usize) -> Option<u32> {
        if off + 4 > usize::from(f.size) {
            return None;
        }
        let a = usize::from(f.at) + off;
        let b = self.b.frames.get(a..a + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// Single-pass fused visitor over all listed objects in list order,
    /// yielding `(Object, ObjectExtra)` bit-for-bit identical to
    /// [`Self::objects`] paired with [`Self::object_extra`]. Decodes each
    /// readable `ChEntry` once (reading `by_toughness` and `cant_untap` from
    /// the already-decoded signature word) with one visibility check per slot.
    #[inline]
    pub fn for_each_object_full(&self, mut f: impl FnMut(Object, ObjectExtra)) {
        let mut at = 0u16;
        for &l in self.zones() {
            for &slot in self.b.zone(l.zone) {
                let (obj, extra) = self.object_with_extra(at, l.place, l.zone_seat, slot);
                f(obj, extra);
                at = at.saturating_add(1);
            }
        }
    }

    #[inline]
    fn object_with_extra(
        &self,
        at: u16,
        place: Place,
        zone_seat: Option<u8>,
        slot: u16,
    ) -> (Object, ObjectExtra) {
        let n = self.b.n;
        let si = usize::from(slot);
        let s = self.b.slots.get(si).unwrap_or(&Slot::ZERO);
        let known = seat_view::sees(s, self.seat, n);
        let readable = known || seat_view::public_chars(s, n);
        let ch = if readable { self.b.chars(si) } else { None };
        let sig = ch.map_or(0u128, |e| u128::from_le_bytes(e.signature));
        let spare = (sig >> chars::sig::SPARE) as u8;
        let on_bf = place == Place::Battlefield;
        let attached = if s.attached != 0 {
            resolve(self.b.slots, ObjRef::from_u32(s.attached)).and_then(|h| self.position(h))
        } else {
            None
        };
        let obj = Object {
            at,
            place,
            zone_seat,
            card: if known {
                s.card
            } else {
                seat_view::UNKNOWN_CARD
            },
            known,
            owner: self.rel(s.owner()),
            controller: self.rel(s.controller()),
            status: s.status & seat_view::PUBLIC_STATUS
                | if self.picked_in_round(si) {
                    seat_view::PICKED_ROUND
                } else {
                    0
                },
            damage: s.damage,
            counters: decode_counters(s),
            more_counters: s.spill != zone::END,
            attached,
            commander: known && s.cmdr & 3 != 0,
            types: ((sig >> chars::sig::TYPES) & 0xFFFF) as u16,
            keywords: (sig >> chars::sig::KEYWORDS) as u64,
            colours: (sig >> chars::sig::COLOURS) as u8,
            power: if on_bf { ch.map_or(0, |e| e.power) } else { 0 },
            toughness: if on_bf {
                ch.map_or(0, |e| e.toughness)
            } else {
                0
            },
            mana_value: ch.map_or(0, |e| e.mana_value),
            by_toughness: on_bf && (spare & chars::ch_flag::spare::TOUGHNESS_DAMAGE != 0),
        };
        let extra = self.build_extra(place, si, s, (known, readable), (ch, sig));
        (obj, extra)
    }

    #[inline]
    fn build_extra(
        &self,
        place: Place,
        si: usize,
        s: &Slot,
        (known, readable): (bool, bool),
        (ch, sig): (Option<ChEntry>, u128),
    ) -> ObjectExtra {
        let supertypes = (sig >> chars::sig::SUPER) as u8;
        let spare = (sig >> chars::sig::SPARE) as u8;
        let (subtypes, n_sub) = match ch {
            Some(e) => compact_subtypes(e.subtypes),
            None => ([0; 8], 0),
        };
        let all_creature_types =
            ch.is_some_and(|e| e.flags & chars::ch_flag::ALL_CREATURE_TYPES != 0);
        let ch_flags = ch.map_or(0, |e| u16::from(e.flags));
        let on_bf = place == Place::Battlefield;
        let on_stack = place == Place::Stack;
        let stack_kind = classify_stack(on_stack, s);
        let stack_source = if on_stack {
            self.resolve_listed(s.stack_source)
        } else {
            None
        };
        let stack_visible = on_stack && (known || stack_kind != StackKind::Spell);
        let (copy_card, copy_face) = copy_of(ch);
        let (class_level, case_solved, protector) = self.bf_extra(s, on_bf && readable);
        ObjectExtra {
            face: if known { s.face } else { 0 },
            cast_as: if readable { s.cast_as } else { 0 },
            // The view works out "transformed" (CR 701.27h).
            status_full: if known {
                s.status | (u16::from(sig >> TURNED & 1 != 0) * status::TRANSFORMED)
            } else {
                s.status & seat_view::PUBLIC_STATUS
            },
            supertypes,
            subtypes,
            n_sub,
            all_creature_types,
            ch_flags,
            stack_kind,
            stack_source,
            stack_ability: if stack_visible { s.stack_ability } else { 0 },
            cast_x: if stack_visible {
                gx_core::control::cast::paid_cost::shown_x(self.prog, s)
            } else {
                0
            },
            facts_word: if known {
                self.b.facts.get(si).copied().unwrap_or(0)
            } else {
                0
            },
            down_profile: if readable && s.status & status::FACE_DOWN != 0 {
                s.down
            } else {
                0
            },
            copy_card,
            copy_face,
            protection: ch.map_or(0, |e| e.protection),
            cant_untap: spare & chars::ch_flag::spare::CANT_UNTAP != 0,
            class_level,
            case_solved,
            protector,
        }
    }

    /// Extended fields of the listed object at position `at`, or `None` when
    /// `at` is out of range.
    pub fn object_extra(&self, at: u16) -> Option<ObjectExtra> {
        let (l, slot) = self.listed_at(at)?;
        let n = self.b.n;
        let si = usize::from(slot);
        let s = self.b.slots.get(si).unwrap_or(&Slot::ZERO);
        let known = seat_view::sees(s, self.seat, n);
        let readable = known || seat_view::public_chars(s, n);
        let ch = if readable { self.b.chars(si) } else { None };
        let sig = ch.map_or(0u128, |e| u128::from_le_bytes(e.signature));
        Some(self.build_extra(l.place, si, s, (known, readable), (ch, sig)))
    }

    fn bf_extra(&self, s: &Slot, show: bool) -> (u8, bool, Option<u8>) {
        if show {
            (
                class_level(s.ctl_base),
                is_solved(s.ctl_base),
                protector_of(s.cmdr).map(|p| self.rel(p)),
            )
        } else {
            (0, false, None)
        }
    }

    /// Walks the `counter_spill` chain of the listed object at position `at`,
    /// emitting `(kind, count)` for each non-empty spilled cell with a cycle
    /// guard.
    pub fn spill_counters(&self, at: u16, mut f: impl FnMut(u8, u32)) {
        let Some((_, slot)) = self.listed_at(at) else {
            return;
        };
        let Some(s) = self.b.slots.get(usize::from(slot)) else {
            return;
        };
        // CR 122.1: a stack ability holds no counters.
        if s.stack_source != 0 {
            return;
        }
        let pool = self.b.counter_spill;
        let mut cell = s.spill;
        let mut seen = [0u64; 4];
        for _ in 0..pool.len() {
            if cell == zone::END {
                break;
            }
            let idx = usize::from(cell);
            let Some(c) = pool.get(idx) else {
                break;
            };
            if let Some(word) = seen.get_mut(idx / 64) {
                let bit = 1u64 << (idx % 64);
                if *word & bit != 0 {
                    break;
                }
                *word |= bit;
            }
            let kind = (c.cell & 0xff) as u8;
            let count = c.cell >> 8;
            if kind != 0 && count != 0 {
                f(kind, count);
            }
            cell = c.next;
        }
    }

    /// Context of the control frame posing `p` (`p.frame`): its source object
    /// as a listed position, `FrameChoose.ckind` (or `u8::MAX`), and active
    /// cursor.
    pub fn posing_context(&self, p: &Pending<'_>) -> PosingContext {
        let (min, max, role) = self.pick_bounds(p);
        PosingContext {
            min,
            max,
            role,
            ..self.posing_frame(p)
        }
    }

    /// The remaining pick bounds and the [`PickRole`] of `p` (see
    /// [`PosingContext::min`]). Cost: a few frame reads; one pass over
    /// `p.codes` for a `Choose` frame.
    fn pick_bounds(&self, p: &Pending<'_>) -> (u8, u8, PickRole) {
        let (frames, used) = (self.b.frames, self.b.used);
        let role = choose::role(self.prog, frames, used, self.b.slots, p.frame);
        let (min, max) = match frame_at(frames, used, p.frame).map(|f| f.kind) {
            Some(FrameKind::Choose) => {
                let open = p.codes.iter().filter(|&&c| class_of(c) == class::CHOOSE);
                choose::bounds(frames, used, p.frame, open.count()).unwrap_or((0, 0))
            }
            _ if role == PickRole::Keep => (1, 1),
            _ => (0, 0),
        };
        (min, max, role)
    }

    /// [`Self::posing_context`] without the pick bounds and role.
    fn posing_frame(&self, p: &Pending<'_>) -> PosingContext {
        let empty = PosingContext {
            source_object: None,
            choose_kind: u8::MAX,
            ..PosingContext::default()
        };
        let Some(f) = frame_at(self.b.frames, self.b.used, p.frame) else {
            return empty;
        };
        match f.kind {
            FrameKind::Cast | FrameKind::Activate => PosingContext {
                source_object: self
                    .frame_u32(f, offset_of!(CastFrame, obj))
                    .and_then(|r| self.resolve_listed(r)),
                cursor: self.frame_u8(f, offset_of!(CastFrame, cursor)).unwrap_or(0),
                ..empty
            },
            FrameKind::Resolve => PosingContext {
                source_object: self
                    .frame_u32(f, offset_of!(FrameResolve, obj))
                    .and_then(|r| self.resolve_listed(r)),
                ..empty
            },
            FrameKind::CombatDamage => {
                let (source_object, cursor) = self.damage_frame_source(f);
                PosingContext {
                    source_object,
                    cursor,
                    ..empty
                }
            }
            FrameKind::TriggerOrder => self.trigger_order_context(f, p.topic),
            FrameKind::Choose => self.choose_context(f),
            FrameKind::Replace => PosingContext {
                source_object: self.replace_source(f, p.codes),
                ..empty
            },
            // Nobody's choice: a rule of the game or of a turn poses it.
            FrameKind::Game
            | FrameKind::Turn
            | FrameKind::Step
            | FrameKind::Priority
            | FrameKind::Sba
            | FrameKind::DeclareAttackers
            | FrameKind::DeclareBlockers
            | FrameKind::Subgame
            | FrameKind::Melee => empty,
        }
    }

    /// The listed source of the choice the `Replace` frame `f` poses: the object that enters, for a
    /// choice of its own (CR 614.1c, 614.12), else the source of the replacements in `codes` when
    /// they have one source between them (CR 616.1); of several sources none is named.
    fn replace_source(&self, f: FrameRef, codes: &[u32]) -> Option<u16> {
        let own = replace::entering(self.b.frames, self.b.slots.len(), f).map(|o| o.to_u32());
        let mut open = codes
            .iter()
            .filter(|&&c| class_of(c) == class::CHOOSE)
            .map(|&c| {
                let idx = repl_index::of_view(self.b.chars.as_ref()?).ok()?;
                replace::offered(&idx, c).map_or(own, |e| Some(e.source))
            });
        let source = match open.next() {
            Some(first) => first.filter(|_| open.all(|s| s == first)),
            None => own,
        };
        self.resolve_listed(source?)
    }

    fn damage_frame_source(&self, f: FrameRef) -> (Option<u16>, u8) {
        let row = self
            .frame_u16(f, offset_of!(FrameDamage, cursor))
            .unwrap_or(0);
        let source = self
            .b
            .attacker_slot(u32::from(row))
            .and_then(|s| self.position(s));
        (source, row.min(u16::from(u8::MAX)) as u8)
    }

    fn trigger_order_context(&self, f: FrameRef, topic: Topic) -> PosingContext {
        if !matches!(topic, Topic::Target | Topic::Announce) {
            return PosingContext {
                choose_kind: u8::MAX,
                ..PosingContext::default()
            };
        }
        let source_object = self
            .b
            .zone(zone::stack(self.b.n))
            .first()
            .copied()
            .and_then(|s| self.position(s));
        let cursor = if topic == Topic::Target {
            f.pc.saturating_sub(TRIGGER_TARGET_PC_BASE)
                .min(u16::from(u8::MAX)) as u8
        } else {
            0
        };
        PosingContext {
            source_object,
            choose_kind: u8::MAX,
            cursor,
            ..PosingContext::default()
        }
    }

    fn choose_context(&self, f: FrameRef) -> PosingContext {
        let choose_kind = self
            .frame_u8(f, offset_of!(FrameChoose, ckind))
            .unwrap_or(u8::MAX);
        let mut cursor = self
            .frame_u8(f, offset_of!(FrameChoose, picked))
            .unwrap_or(0);
        let mut source_object = None;
        let mut cur = f;
        for _ in 0..MAX_FRAME_HOPS {
            let next_at = if cur.kind == FrameKind::Choose {
                match self.frame_u16(cur, offset_of!(FrameChoose, dest)) {
                    Some(d) if d != frame::NONE_BELOW && d != cur.at => d,
                    _ => cur.below,
                }
            } else {
                cur.below
            };
            if next_at == frame::NONE_BELOW || next_at == cur.at {
                break;
            }
            let Some(parent) = frame_at(self.b.frames, self.b.used, next_at) else {
                break;
            };
            match parent.kind {
                FrameKind::Resolve => {
                    source_object = self
                        .frame_u32(parent, offset_of!(FrameResolve, obj))
                        .and_then(|r| self.resolve_listed(r));
                    break;
                }
                FrameKind::Cast | FrameKind::Activate => {
                    source_object = self
                        .frame_u32(parent, offset_of!(CastFrame, obj))
                        .and_then(|r| self.resolve_listed(r));
                    break;
                }
                FrameKind::CombatDamage => {
                    let (src, dmg_cur) = self.damage_frame_source(parent);
                    source_object = src;
                    if choose_kind & 0x0f == choose::kind::DAMAGE {
                        cursor = dmg_cur;
                    }
                    break;
                }
                FrameKind::Choose => {
                    cur = parent;
                }
                FrameKind::Replace => {
                    // The order of cards that go into a library (CR 401.4) is no object's choice.
                    if choose_kind & 0x0f != choose::kind::LIBRARY {
                        source_object = self.replace_source(parent, &[]);
                    }
                    break;
                }
                FrameKind::Game
                | FrameKind::Turn
                | FrameKind::Step
                | FrameKind::Priority
                | FrameKind::TriggerOrder
                | FrameKind::Sba
                | FrameKind::DeclareAttackers
                | FrameKind::DeclareBlockers
                | FrameKind::Subgame
                | FrameKind::Melee => break,
            }
        }
        PosingContext {
            source_object,
            choose_kind,
            cursor,
            ..PosingContext::default()
        }
    }

    /// Current-turn history tallies for the seat at relative position `rel_seat`.
    pub fn turn_history(&self, rel_seat: u8) -> TurnHistory {
        if usize::from(rel_seat) >= self.seats() {
            return TurnHistory::default();
        }
        let s = usize::from(self.abs(rel_seat));
        let Some(row) = self.b.history.get(s) else {
            return TurnHistory::default();
        };
        TurnHistory {
            life_gained: row[tally::LIFE_GAINED],
            life_lost: row[tally::LIFE_LOST],
            draws: row[tally::DRAWS],
            casts: row[tally::CASTS],
            creatures_died: row[tally::CREATURES_DIED],
            damage_taken: row[tally::DAMAGE_TAKEN],
            nonland_entered: row[tally::NONLAND_ENTERED],
        }
    }

    /// Walks an opponent's hand (`rel_seat != 0`) and invokes `f` only for cards
    /// the viewer knows (`seat_view::sees`). Emitted objects carry `at = u16::MAX`
    /// since opponent hands are outside the listed zone range.
    pub fn revealed_hand_objects(&self, rel_seat: u8, mut f: impl FnMut(Object)) {
        if rel_seat == 0 || usize::from(rel_seat) >= self.seats() {
            return;
        }
        let abs_seat = usize::from(self.abs(rel_seat));
        let z = zone::hand(abs_seat);
        let n = self.b.n;
        for &slot in self.b.zone(z) {
            let Some(s) = self.b.slots.get(usize::from(slot)) else {
                continue;
            };
            if !seat_view::sees(s, self.seat, n) {
                continue;
            }
            f(self.object(u16::MAX, Place::Hand, Some(rel_seat), slot, false));
        }
    }

    /// Walks `rel_seat`'s library top-first and invokes `f(pos, obj)` only for
    /// cards the viewer knows (`seat_view::sees`). `pos` is the 0-based index
    /// from the top of the library, and `obj.at` is `u16::MAX`.
    pub fn known_library_objects(&self, rel_seat: u8, mut f: impl FnMut(u16, Object)) {
        if usize::from(rel_seat) >= self.seats() {
            return;
        }
        let abs_seat = usize::from(self.abs(rel_seat));
        let z = zone::library(abs_seat);
        let n = self.b.n;
        for (pos, &slot) in self.b.zone(z).iter().enumerate() {
            let Some(s) = self.b.slots.get(usize::from(slot)) else {
                continue;
            };
            if !seat_view::sees(s, self.seat, n) {
                continue;
            }
            let obj = self.object(u16::MAX, Place::Library, Some(rel_seat), slot, false);
            f(pos.min(usize::from(u16::MAX)) as u16, obj);
        }
    }
}

/// Decodes `(copy_card, copy_face)` from `ChEntry.copy` when not a face-down profile.
pub(super) fn copy_of(ch: Option<gx_state::store::d06_layers::ChEntry>) -> (u16, u8) {
    match ch {
        Some(e) if copy_val::face(e.copy) & copy_val::PROFILE == 0 => {
            (copy_val::card(e.copy), copy_val::face(e.copy))
        }
        _ => (0, 0),
    }
}

/// Compacts non-zero subtype ids from `raw` into the leading `n_sub` slots.
fn compact_subtypes(raw: [u16; 8]) -> ([u16; 8], u8) {
    let mut out = [0u16; 8];
    let mut n = 0usize;
    for id in raw {
        if id != 0 && n < out.len() {
            out[n] = id;
            n += 1;
        }
    }
    (out, n as u8)
}

/// Classifies a listed slot's [`StackKind`].
fn classify_stack(on_stack: bool, s: &Slot) -> StackKind {
    if !on_stack {
        StackKind::None
    } else if s.stack_source == 0 {
        StackKind::Spell
    } else if s.cast_flags & push_ability::ACTIVATED != 0 {
        StackKind::Activated
    } else {
        StackKind::Triggered
    }
}
