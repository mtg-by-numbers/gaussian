//! `gx-core::control::activate::plain`: a walk's memo of the plain mana
//! abilities it has decoded, so each further copy of a basic land (or of any
//! permanent with the same face) costs a `{T}` test, not a decode.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential"; module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).
//!
//! # Why it is exact
//!
//! An ability is read as `prog.ability(card, face, i)` with `(card, face)`
//! from [`face_of`] ([`super::ability_of`] is the two together). The program
//! is immutable, so the ability, and every test of it that reads only the
//! ability and program facts, is a function of the key `(card, face, i)`.
//! A *plain* ability ([`is_plain`]) is a mana ability with `{T}` and nothing
//! else in its cost, no target, instant timing, no identity bit, worked from
//! the battlefield and with no Class level or Case gate. For one,
//! [`super::try_ready_in`] on a permanent the walk admitted (on the
//! battlefield and phased in: `walk::live_word`) returns `Ok(can_tap)` and
//! touches nothing else: the paying test fails only for a non-mana or
//! "activate only as an instant" ability (no cost leg here); `class::ready`
//! returns true with no gate; `identity_ok` with bit 0 is true;
//! `ruled_out_cached` needs a mana cost; the target test is skipped for an
//! instant-speed ability with no target; the zone test passes for a
//! battlefield slot and a zone-0 ability; there are no cost legs, flexible
//! symbols or mana cost, so `afford::pays` returns `Ok(true)`. None of those
//! steps writes the store, `derived` or an `env` counter. So a key the memo
//! holds stands for "plain", and the slot's own answer is [`super::pay::can_tap`].
//!
//! A memo lives for one walk (stack only, nothing allocated) and holds at
//! most [`WAYS`] keys; a key it does not hold is decoded as before.

use gx_prog::spell::{Ability, Timing, priced};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::act_sets::{self, Reader};
use gx_view::chars;
use gx_view::derive::{Buffer, Program};

use super::super::{Ctx, GameStore};
use super::hand;

/// Keys one memo holds (fits basics + single-ability + multi-plain mana sources).
const WAYS: usize = 16;

/// Sentinel stored in `words` when an ability is `is_plain` (ready = `{T}`)
/// but has no single constant `plain_word` (e.g. chosen-colour or multi-op).
pub(super) const NO_WORD: u32 = u32::MAX;

/// No key: a face index of 0xFF with ability index 0xFF names no ability
/// (indices are below [`super::MAX_ABILITIES`]).
const NONE: u32 = u32::MAX;

/// The face whose abilities the permanent in `slot` has, read exactly as
/// [`super::ability_of`] reads it: none face down (CR 708.2a), a copy's
/// copiable values (707.2, 613.2a), a transformed permanent's back (712.6d);
/// a card in a hand or a graveyard has its own (113.6b).
pub(crate) fn face_of<G: EmitStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    slot: u16,
) -> Option<(u16, u8)> {
    let r = g.regions();
    let s = r.slots.get(slot as usize).copied()?;
    let v = d.view();
    let hand = hand::zone_of(s.zone, zone::battlefield(r.n)) != 0;
    let copies = chars::copies(v.ce_orders) && !hand;
    chars::ability_face(prog, copies, &s, v.chars, slot.into())
}

/// Reads `(ability_face, chars_flags, status)` for a slot already verified to
/// be on the battlefield in one store-region and view borrow, skipping the
/// zone test and fast-pathing non-copied face-up front-face permanents.
#[inline(always)]
pub(crate) fn bf_slot_info<G: EmitStore, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    slot: u16,
) -> (Option<(u16, u8)>, u8, u16) {
    let Some(s) = g.regions().slots.get(usize::from(slot)).copied() else {
        return (None, 0, zone::status::TAPPED);
    };
    let v = d.view();
    let flags = chars::flags_at(v.chars, usize::from(slot));
    let copies = chars::copies(v.ce_orders);
    let at = if !copies && s.status & zone::status::FACE_DOWN == 0 && s.face == 0 {
        Some((s.card, 0))
    } else {
        chars::ability_face(prog, copies, &s, v.chars, usize::from(slot))
    };
    (at, flags, s.status)
}

/// The broken-engine point that drops the granted abilities of mana sources.
#[inline]
pub(in crate::control) fn mana_grants_ignored() -> bool {
    gx_state::mutant::on("granted-mana-ability-ignored")
}

/// Ability `i` of the permanent in `slot` whose face is `at` ([`face_of`]), with what other objects change in its
/// cost ([`counted`]), and whether it is printed: the face's own, else past them a granted one
/// (`act_sets::ability_at`; CR 113.10a, 605.1a). A face-down permanent has
/// only granted ones. Only a printed one may be memoised: a granted one's
/// index names no face's ability. A slot with no grant reads `prog.ability`
/// alone and, past the face, one `chars` grant test. The caller has pulled `chars`.
#[inline]
pub(crate) fn ability_in<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    at: Option<(u16, u8)>,
    slot: u16,
    i: u8,
) -> Option<(Ability<'p>, bool)> {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    if let Some(ab) = at
        .and_then(|(c, f)| prog.ability(c, f, i))
        .filter(|_| act_sets::printed_lost_at(prog, &v, at, slot.into()) >> i & 1 == 0)
    {
        return Some(counted(cx, slot, (ab, true)));
    }
    if mana_grants_ignored() {
        return None;
    }
    let ab = act_sets::ability_at(prog, &v, at, slot.into(), i)?;
    Some(counted(cx, slot, (ab, false)))
}

/// The ability `ab` of the object in `slot` with what other objects change in its cost for the controller of its
/// source (CR 601.2f, 602.2b), and whether it may be memoised: `own`, but for one whose cost can change. It is
/// not the same on every permanent with that face, nor for the whole payment (CR 601.2h). The caller has pulled `chars`.
#[inline]
pub(in crate::control) fn counted<
    'p,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    slot: u16,
    (ab, own): (Ability<'p>, bool),
) -> (Ability<'p>, bool) {
    if ab.priced() & priced::OPEN == 0 {
        return (ab, own);
    }
    (
        super::for_controller(cx.g, &*cx.d, cx.env.derive.prog, slot, ab),
        false,
    )
}

/// One slot's abilities past its printed ones, read once for the indices a
/// loop asks in turn (`act_sets::ability_at` decodes the granted ones from the
/// first for each ask). A [`Reader`] is made at the first index past the
/// printed ones when the caller will ask another; where none can be made,
/// `ability_at` answers. It lives inside one slot's loop, which writes nothing
/// to the board: never keep it longer. Stack only.
pub(crate) struct Past(Option<Option<Reader>>);

impl Past {
    pub(crate) const fn new() -> Self {
        Self(None)
    }

    /// [`ability_in`], with whether the ability is printed (`true`) or granted.
    pub(crate) fn ability_in_own<
        'p,
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, 'p, J, L, G, C>,
        at: Option<(u16, u8)>,
        (slot, i, more): (u16, u8, bool),
    ) -> Option<(Ability<'p>, bool)> {
        self.read(cx, at, (slot, i, more), mana_grants_ignored())
    }

    /// `act_sets::ability_at` of index `i`; `more` as for [`Self::ability_in_own`].
    pub(crate) fn get<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, 'p, J, L, G, C>,
        at: Option<(u16, u8)>,
        (slot, i, more): (u16, u8, bool),
    ) -> Option<Ability<'p>> {
        self.read(cx, at, (slot, i, more), false).map(|(ab, _)| ab)
    }

    /// Both; `bare`: the granted ones are left out.
    fn read<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, 'p, J, L, G, C>,
        at: Option<(u16, u8)>,
        (slot, i, more): (u16, u8, bool),
        bare: bool,
    ) -> Option<(Ability<'p>, bool)> {
        let prog = cx.env.derive.prog;
        // A printed ability is suppressed when it is lost (CR 613.1f, 305.6).
        if let Some(ab) = at.and_then(|(c, f)| prog.ability(c, f, i)) {
            let lost = act_sets::printed_lost_at(prog, &cx.d.view(), at, slot.into());
            return (lost >> i & 1 == 0).then(|| counted(cx, slot, (ab, true)));
        }
        if bare {
            return None;
        }
        self.beyond(cx, at, (slot, i, more)).map(|ab| (ab, false))
    }

    /// [`Self::get`] for an index the face prints no ability at: the granted
    /// ones, then the basic land types' (CR 113.10a, 305.6).
    pub(crate) fn beyond<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, 'p, J, L, G, C>,
        at: Option<(u16, u8)>,
        (slot, i, more): (u16, u8, bool),
    ) -> Option<Ability<'p>> {
        let (v, prog) = (cx.d.view(), cx.env.derive.prog);
        let ab = if self.0.is_none() && !more {
            act_sets::ability_at(prog, &v, at, slot.into(), i)
        } else {
            let reader = self
                .0
                .get_or_insert_with(|| Reader::of(prog, &v, at, slot.into()));
            match reader {
                Some(r) => r.get(prog, at, i),
                None => act_sets::ability_at(prog, &v, at, slot.into(), i),
            }
        }?;
        Some(counted(cx, slot, (ab, false)).0)
    }
}

/// The memo key of ability `i` of face `face` of `card`.
pub(super) const fn key(card: u16, face: u8, i: u8) -> u32 {
    (card as u32) << 16 | (face as u32) << 8 | i as u32
}

/// Whether `ab` is plain (see the module docs): its readiness on a permanent
/// the walk admitted is the permanent's `{T}` test alone. One whose cost other objects may still change is none
/// ([`counted`]).
pub(super) fn is_plain(prog: &dyn Program, ab: &Ability<'_>) -> bool {
    let r = ab.effect.routine;
    ab.mana
        && ab.tap
        && ab.cost == [0; 8]
        && ab.priced() & priced::OPEN == 0
        && ab.costs.is_empty()
        && ab.identity == 0
        && ab.zone == 0
        && ab.effect.timing == Timing::Instant
        && ab.effect.targets.is_empty()
        && !(prog.has_cases() && prog.ability_requires_solved(r))
        && (!prog.has_class_levels() || {
            let (min, up_to) = prog.ability_level_req(r);
            min <= 1 && up_to < 2
        })
}

/// The memo key of a multi-ability plain source (`want < 128`, bit 7 set so it
/// never collides with a single-ability index `i < 64` or [`NONE`]).
pub(super) const fn multi_key(card: u16, face: u8, want: u8) -> u32 {
    (card as u32) << 16 | (face as u32) << 8 | 0x80 | want as u32
}

/// The plain abilities one walk has decoded, each with a word the caller
/// chose to keep beside it. Multi-ability plain sources share the same table
/// via [`multi_key`] (bit 7 set) and store their 6-bit type mask in bits
/// `24..32` of the word (unused by `unit::word`).
pub(crate) struct Memo {
    keys: [u32; WAYS],
    words: [u32; WAYS],
    len: u8,
    next: u8,
}

impl Memo {
    /// An empty memo.
    pub(in crate::control) const fn new() -> Self {
        Self {
            keys: [NONE; WAYS],
            words: [0; WAYS],
            len: 0,
            next: 0,
        }
    }

    /// The constant `plain_word` kept with `key` when the memo holds one
    /// (excluding [`NO_WORD`] entries recorded by activation listing).
    #[inline]
    pub(super) fn get_word(&self, key: u32) -> Option<u32> {
        self.get(key).filter(|&w| w != NO_WORD)
    }

    /// The word kept with `key` when the memo holds it.
    #[inline]
    pub(super) fn get(&self, key: u32) -> Option<u32> {
        let n = usize::from(self.len);
        if n == 0 {
            return None;
        }
        let keys = self.keys.get(..n)?;
        let words = self.words.get(..n)?;
        for (&k, &w) in keys.iter().zip(words.iter()) {
            if k == key {
                return Some(w);
            }
        }
        None
    }

    /// Holds `key` with `word`, in place of the oldest key when full.
    #[inline]
    pub(super) fn note(&mut self, key: u32, word: u32) {
        let at = usize::from(self.next) % WAYS;
        if let (Some(k), Some(w)) = (self.keys.get_mut(at), self.words.get_mut(at)) {
            *k = key;
            *w = word;
        }
        if usize::from(self.len) < WAYS {
            self.len += 1;
        }
        self.next = self.next.wrapping_add(1);
    }

    /// The `(w0, type_mask)` kept for a multi-ability plain source key.
    #[inline]
    pub(super) fn get_multi(&self, key: u32) -> Option<(u32, u8)> {
        let packed = self.get(key)?;
        Some((packed & 0x00ff_ffff, (packed >> 24) as u8))
    }

    /// Holds a multi-ability plain source `(w0, type_mask)` under `key`.
    #[inline]
    pub(super) fn note_multi(&mut self, key: u32, w0: u32, mask: u8) {
        self.note(key, (w0 & 0x00ff_ffff) | (u32::from(mask) << 24));
    }
}
