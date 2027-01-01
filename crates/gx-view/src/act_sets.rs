//! `gx-view::act_sets`: the permanents each seat may activate abilities of.
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md) ("Flow");
//! [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); byte ledger row
//! `mana_potential` in [01](../../../docs/hld/01-store-identity-zones.md).
//!
//! Three slot sets per seat: `3 x N` u64 word masks (bit `k` set when the
//! set's word `k` of 32 slots is not zero), then the `3 x N` sets of S bits,
//! then three bytes per slot, in the first [`bytes`] bytes of the `mana_potential`
//! region (reserved for 05's Hall planes, which start after them): set
//! `seat` holds the **activators**, set `N + seat` the **mana sources**, set
//! `2N + seat` the activators with a **non-mana** ability. The word masks let
//! a read visit the few words that hold members, not all S/32. A slot's
//! three bytes are its ability [`masks`]: bit `i` of the first when ability
//! `i` is not a mana ability, of the second when it is, of the third when
//! its cost has `{T}` (CR 107.5); all zero for a slot in no set. The priority
//! listing reads them to decode only the abilities of its class, and none
//! that need `{T}` of a tapped permanent (B52). A slot is an activator of `seat`
//! when it is on the battlefield, `chars` says `seat` controls it in layer 2
//! (CR 613.1b), it has not lost all abilities (CR 613.1f) and the face
//! `chars::ability_face` names (none face down, a copy's copiable values)
//! has an activated ability (CR 602.1); a mana source when one of those abilities
//! is a mana ability (CR 605.1a). A phased-out permanent stays in its set:
//! the readers test `PHASED_OUT` (CR 702.26b), a store bit no `chars` field
//! carries.
//!
//! The sets are kept by `sba_cand`'s refresh, which already re-tests exactly
//! the slots whose zone, incarnation, controller or `chars` entry moved
//! (09 "Incremental behaviour"): a full refresh rebuilds every slot, any
//! other re-tests the changed ones. A reader pulls `sba_cand` first and then
//! reads [`set`]. Nothing here allocates.

mod basic;
mod source_cost;
pub(crate) use basic::basic_abilities;
pub use basic::{
    BASIC_MANA_ROUTINE_BASE, basic_ability, basic_ability_by_routine, basic_mana_mask,
    given_ability, printed_lost, printed_lost_at,
};
pub use source_cost::{has_source_cost, with_source_cost};

use crate::chars::{self, ch_flag};
use crate::derive::{Facts, Program, View};
use gx_prog::spell::Ability;
use gx_state::zone;

pub use gx_prog::spell::MAX_ABILITIES;

/// Abilities a slot's inline masks hold, one bit each: a slot with more is marked [`OVERFLOW`].
pub const INLINE_ABILITIES: u8 = 8;

/// Max total activated abilities (printed + layer-6 granted, CR 113.10a) per
/// permanent: fits one `u64` mask (>5x headroom over #3883's 12 abilities).
pub const MAX_SLOT_ABILITIES: u8 = 64;

/// Overflow sentinel stored in `[0]` and `[1]` (with `[2] == 0`) when total
/// abilities > 8 (impossible for <= 8 where `nonmana & mana == 0`). Keeping
/// `[2] == 0` guarantees `to_decode` returns `OVERFLOW` (`0xFF`) whether
/// tapped or untapped, so hot loops need no extra mask loads or branches.
pub const OVERFLOW: u8 = 0xFF;

/// Whether a slot's 3-byte inline masks spilled to [`decode_maybe_overflow`].
#[inline]
pub const fn is_overflow(m: [u8; 3]) -> bool {
    m[0] & m[1] != 0
}

/// Whether slot `si` has any mana ability (handles the overflow sentinel).
#[inline]
pub fn has_mana(v: &View<'_>, si: usize) -> bool {
    let m1 = masks(v, si)[1];
    if m1 != OVERFLOW {
        m1 != 0
    } else {
        has_mana_slow(v, si)
    }
}

#[cold]
#[inline(never)]
fn has_mana_slow(v: &View<'_>, si: usize) -> bool {
    if !is_overflow(masks(v, si)) {
        return true;
    }
    chars::get(v, si).is_some_and(|e| {
        let w = set(v, usize::from(e.controller()), true).word(si / 32);
        w & (1u32 << (si % 32)) != 0
    })
}

/// Bytes of the activation sets plus the battlefield face-down set at `n`
/// seats and `s` slots: `3 x N` word masks of 8 bytes, `3 x N` sets of S/8
/// bytes, 3 bytes per slot, then 8 bytes of word mask and S/8 bytes for
/// face-down permanents.
pub const fn bytes(n: usize, s: usize) -> usize {
    3 * n * (s / 8 + 8) + 3 * s + (s / 8 + 8)
}

// The sets fit the `mana_potential` region at both layouts (01 byte
// ledger), with the Hall planes' bytes past them still reserved.
const _: () = {
    use core::mem::offset_of;
    use gx_state::store::{n2, n4, n8};
    assert!(
        bytes(n2::N, n2::S)
            <= offset_of!(n2::Derived, cast_cand) - offset_of!(n2::Derived, mana_potential)
    );
    assert!(
        bytes(n4::N, n4::S)
            <= offset_of!(n4::Derived, cast_cand) - offset_of!(n4::Derived, mana_potential)
    );
    assert!(
        bytes(n8::N, n8::S)
            <= offset_of!(n8::Derived, cast_cand) - offset_of!(n8::Derived, mana_potential)
    );
};

/// What a slot is to the seat that controls it ([`classify`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Class {
    /// The controller (layer 2, CR 613.1b).
    pub seat: usize,
    /// It has a non-mana activated ability (CR 602.1).
    pub nonmana_any: bool,
    /// It has a mana ability (CR 605.1a).
    pub mana_any: bool,
    /// Its ability masks `[non-mana, mana, {T}]` (see [`masks`]).
    pub masks: [u8; 3],
}

/// What slot `si` is to the seat that controls it: its [`Class`] when it is
/// an activator, else `None`; [`try_classify`] with a capacity stall read as
/// `None`.
pub fn classify(f: &Facts<'_>, v: &View<'_>, prog: &dyn Program, si: usize) -> Option<Class> {
    try_classify(f, v, prog, si).ok().flatten()
}

#[inline]
fn granted_ignored() -> bool {
    gx_state::mutant::on("granted-ability-ignored")
}

/// [`classify`], with its capacity stall: an object whose printed and
/// granted activated abilities pass [`MAX_SLOT_ABILITIES`] is a declared stall
/// (06 "Cost and allocation"), never a dropped ability.
///
/// One index space per object (CR 113.10a, 602.1): the face's printed
/// abilities are `0..own` ([`own_count`]), the granted ones `own + j` in
/// the `chars` chain's order ([`granted_ability`]). Under `LOST_ALL` the
/// printed bits are cleared and the granted ones kept: the walk already
/// dropped every grant applied before the removal (CR 613.1f, 113.10c).
pub fn try_classify(
    f: &Facts<'_>,
    v: &View<'_>,
    prog: &dyn Program,
    si: usize,
) -> Result<Option<Class>, crate::derive::DeriveError> {
    let Some(s) = f.slots.get(si) else {
        return Ok(None);
    };
    if s.zone != zone::battlefield(f.n) {
        return Ok(None);
    }
    // The face's abilities first: a vanilla permanent decodes no entry. A
    // face-down one has none (CR 708.2a); a copy has its copiable values'
    // (707.2, 613.2a); a transformed one its back face's (712.6d).
    let face = chars::ability_face(prog, chars::copies(v.ce_orders), s, v.chars, si);
    let (mut m, own) = printed_masks(prog, face);
    let granted = chars::grants_at(v.chars, si).1 != 0;
    let has_sub = chars::flags_at(v.chars, si) & ch_flag::SUBTYPES != 0;
    if m == [0; 3] && !granted && !has_sub {
        return Ok(None);
    }
    let Some(e) = chars::get(v, si) else {
        return Ok(None);
    };
    let lost = printed_lost(prog, &e, face);
    let any = if is_overflow(m) {
        printed_any(prog, face, lost)
    } else {
        m = m.map(|x| x & !(lost as u8));
        [m[0] != 0, m[1] != 0]
    };
    let basic = if has_sub {
        basic_mana_mask(prog, &e, face)
    } else {
        0
    };
    if (granted && !granted_ignored()) || basic != 0 {
        return classify_granted(prog, v, f.n, (si, own), (m, any), e.controller(), basic);
    }
    let [nonmana_any, mana_any] = any;
    let seat = usize::from(e.controller());
    Ok(((nonmana_any || mana_any) && seat < f.n).then_some(Class {
        seat,
        nonmana_any,
        mana_any,
        masks: m,
    }))
}

/// The masks of the abilities `face` prints, `(mana, {T})` of each in order, and how many there are: more than
/// [`INLINE_ABILITIES`] are marked [`OVERFLOW`].
pub fn fold_masks(abilities: impl Iterator<Item = (bool, bool)>) -> ([u8; 3], u8) {
    let (mut m, mut own) = ([0u8; 3], 0u8);
    for (mana, tap) in abilities {
        if own < INLINE_ABILITIES {
            put_bits(&mut m, own, (mana, tap));
        } else {
            m = [OVERFLOW, OVERFLOW, 0];
        }
        own += 1;
    }
    (m, own)
}

/// [`fold_masks`] of `face`: the program's own table where it keeps one.
#[inline]
pub fn printed_masks(prog: &dyn Program, face: Option<(u16, u8)>) -> ([u8; 3], u8) {
    let Some((card, f)) = face else {
        return ([0; 3], 0);
    };
    prog.printed_ability_masks(card, f).unwrap_or_else(|| {
        let all = (0..MAX_ABILITIES).map_while(|i| prog.ability(card, f, i));
        fold_masks(all.map(|ab| (ab.mana, ab.tap)))
    })
}

/// Whether `face`, whose masks are marked [`OVERFLOW`], prints a non-mana and a mana ability not in `lost`.
#[cold]
#[inline(never)]
fn printed_any(prog: &dyn Program, face: Option<(u16, u8)>, lost: u16) -> [bool; 2] {
    let mut any = [false; 2];
    let Some((card, f)) = face else {
        return any;
    };
    for i in (0..MAX_ABILITIES).filter(|i| lost >> i & 1 == 0) {
        let Some(ab) = prog.ability(card, f, i) else {
            break;
        };
        let [nonmana, mana] = &mut any;
        *(if ab.mana { mana } else { nonmana }) = true;
    }
    any
}

/// Folds granted abilities (`own + j`), then the intrinsic basic-land mana
/// abilities of WUBRG mask `basic` (CR 305.6, 305.7), into `m` or marks
/// overflow past 8.
fn classify_granted(
    prog: &dyn Program,
    v: &View<'_>,
    n_seats: usize,
    (si, own): (usize, u8),
    (mut m, any): ([u8; 3], [bool; 2]),
    controller: u8,
    basic: u8,
) -> Result<Option<Class>, crate::derive::DeriveError> {
    let [mut nonmana_any, mut mana_any] = any;
    let mut overflow = is_overflow(m);
    let granted = granted_abilities(prog, v, si).filter(|_| !granted_ignored());
    for (j, ab) in granted.chain(basic_abilities(basic)).enumerate() {
        let i = usize::from(own) + j;
        if i >= usize::from(MAX_SLOT_ABILITIES) {
            return Err(crate::derive::DeriveError::Capacity(
                crate::derive::ViewId::SbaCand,
            ));
        }
        if ab.mana {
            mana_any = true;
        } else {
            nonmana_any = true;
        }
        if i < usize::from(INLINE_ABILITIES) && !overflow {
            put_bits(&mut m, i as u8, (ab.mana, ab.tap));
        } else {
            overflow = true;
        }
    }
    if overflow {
        m = [OVERFLOW, OVERFLOW, 0];
    }
    let seat = usize::from(controller);
    Ok(
        ((nonmana_any || mana_any) && seat < n_seats).then_some(Class {
            seat,
            nonmana_any,
            mana_any,
            masks: m,
        }),
    )
}

/// Sets ability `i`'s bits in masks `m` (`[non-mana, mana, {T}]`) by whether it is a mana ability and costs `{T}`.
fn put_bits(m: &mut [u8; 3], i: u8, (is_mana, taps): (bool, bool)) {
    let bit = 1u8 << i;
    let [nonmana, mana, tap] = m;
    if is_mana {
        *mana |= bit;
    } else {
        *nonmana |= bit;
    }
    if taps {
        *tap |= bit;
    }
}

/// How many activated abilities face `face` of `card` prints: the indices
/// `prog.ability` serves, from 0 (CR 602.1).
pub fn own_count(prog: &dyn Program, card: u16, face: u8) -> u8 {
    (0..MAX_ABILITIES)
        .find(|&i| prog.ability(card, face, i).is_none())
        .unwrap_or(MAX_ABILITIES)
}

/// The activated abilities layer 6 granted slot `si` (CR 113.10, 113.10a),
/// in the `chars` chain's order: the chain's routines the program serves as
/// abilities. A granted trigger in the same chain is not one.
pub fn granted_abilities<'p>(
    prog: &'p dyn Program,
    v: &View<'_>,
    si: usize,
) -> impl Iterator<Item = Ability<'p>> {
    let (head, count) = chars::grants_at(v.chars, si);
    chars::granted_routines(v.chars_spill, head, count).filter_map(|r| given_ability(prog, r))
}

/// Ability `i` of slot `si` in its one index space (see [`try_classify`]):
/// printed ability `i` of `face` (the face [`chars::ability_face`] names,
/// `None` face down; suppressed under `LOST_ALL`, CR 613.1f / 305.7), then
/// layer-6 granted abilities from `own` on (CR 113.10a; a cost that is the
/// source's mana cost read from `face`, [`with_source_cost`]), then layer-4
/// intrinsic basic-land mana abilities (CR 305.6, 305.7).
pub fn ability_at<'p>(
    prog: &'p dyn Program,
    v: &View<'_>,
    face: Option<(u16, u8)>,
    si: usize,
    i: u8,
) -> Option<Ability<'p>> {
    let printed = face.and_then(|(card, f)| prog.ability(card, f, i));
    if printed.is_some() {
        return printed.filter(|_| printed_lost_at(prog, v, face, si) >> i & 1 == 0);
    }
    let flags = chars::flags_at(v.chars, si);
    let granted = chars::grants_at(v.chars, si).1 != 0;
    let has_sub = flags & ch_flag::SUBTYPES != 0;
    if !granted && !has_sub {
        return None;
    }
    let own = face.map_or(0, |(card, f)| own_count(prog, card, f));
    let j = usize::from(i.checked_sub(own)?);
    let basic = chars::get(v, si)
        .filter(|_| has_sub)
        .map_or(0, |e| basic_mana_mask(prog, &e, face));
    let granted = granted_abilities(prog, v, si).filter(|_| !granted_ignored());
    let given = |ab| with_source_cost(prog, face, ab).at_place(i.saturating_add(1));
    granted.chain(basic_abilities(basic)).nth(j).map(given)
}

/// The most granted abilities a [`Reader`] holds.
const READER_MAX: usize = 24;

/// One slot's ability list, read once for a caller that asks several indices
/// in a row ([`ability_at`] decodes the granted ones from the first for each
/// ask: `k` granted cost `k * k`). It holds the board as it was when made:
/// use it inside one loop that writes nothing, never longer.
pub struct Reader {
    own: u8,
    /// The printed abilities it does not have now ([`printed_lost_at`]).
    lost: u16,
    basic: u8,
    n: u8,
    routines: [u16; READER_MAX],
}

impl Reader {
    /// The list of slot `si`, printed face `face`. `None` (ask [`ability_at`])
    /// when the slot has no grant and no type-given ability, more than
    /// [`READER_MAX`] granted ones, or the `granted-ability-ignored` point is on.
    pub fn of(
        prog: &dyn Program,
        v: &View<'_>,
        face: Option<(u16, u8)>,
        si: usize,
    ) -> Option<Self> {
        let flags = chars::flags_at(v.chars, si);
        let (head, count) = chars::grants_at(v.chars, si);
        let has_sub = flags & ch_flag::SUBTYPES != 0;
        if (count == 0 && !has_sub) || granted_ignored() {
            return None;
        }
        let mut out = Self {
            own: face.map_or(0, |(card, f)| own_count(prog, card, f)),
            lost: printed_lost_at(prog, v, face, si),
            basic: 0,
            n: 0,
            routines: [0; READER_MAX],
        };
        for r in chars::granted_routines(v.chars_spill, head, count) {
            if given_ability(prog, r).is_some() {
                *out.routines.get_mut(usize::from(out.n))? = r;
                out.n += 1;
            }
        }
        if has_sub {
            out.basic = chars::get(v, si).map_or(0, |e| basic_mana_mask(prog, &e, face));
        }
        Some(out)
    }

    /// Ability `i`, as [`ability_at`] answers it for the same `face`.
    pub fn get<'p>(
        &self,
        prog: &'p dyn Program,
        face: Option<(u16, u8)>,
        i: u8,
    ) -> Option<Ability<'p>> {
        let Some(j) = i.checked_sub(self.own) else {
            return face
                .and_then(|(card, f)| prog.ability(card, f, i))
                .filter(|_| self.lost >> i & 1 == 0);
        };
        match self
            .routines
            .get(..usize::from(self.n))
            .and_then(|r| r.get(usize::from(j)))
        {
            Some(&r) => (given_ability(prog, r))
                .map(|ab| with_source_cost(prog, face, ab).at_place(i.saturating_add(1))),
            None => basic_abilities(self.basic).nth(usize::from(j.saturating_sub(self.n))),
        }
    }
}

/// Whether slot `si` is a face-down permanent on the battlefield (CR 708.2).
pub fn is_face_down(f: &Facts<'_>, si: usize) -> bool {
    f.slots.get(si).is_some_and(|s| {
        s.zone == zone::battlefield(f.n) && s.status & gx_state::zone::status::FACE_DOWN != 0
    })
}

/// The activation sets of one `derived`, for a refresh.
pub struct ActSets<'a> {
    bytes: &'a mut [u8],
    n: usize,
    set: usize,
    slots_at: usize,
    fd_at: usize,
    all_empty: bool,
    fd_empty: bool,
}

impl<'a> ActSets<'a> {
    /// The sets in `region` at `n` seats and `s` slots; `None` when it is
    /// too short.
    pub fn new(region: &'a mut [u8], n: usize, s: usize) -> Option<Self> {
        let len = bytes(n, s);
        let bytes = region.get_mut(..len)?;
        let set = s / 8;
        let slots_at = 3 * n * (set + 8);
        let fd_at = len - (set + 8);
        let mut any = 0u64;
        for w in bytes.as_chunks::<8>().0.iter().take(n) {
            any |= u64::from_le_bytes(*w);
        }
        let fd_mask = bytes
            .get(fd_at..fd_at + 8)
            .map_or(0, |x| u64::from_le_bytes(x.try_into().unwrap_or([0; 8])));
        Some(Self {
            bytes,
            n,
            set,
            slots_at,
            fd_at,
            all_empty: any == 0,
            fd_empty: fd_mask == 0,
        })
    }

    /// Empties every set.
    pub fn clear(&mut self) {
        self.bytes.fill(0);
        self.all_empty = true;
        self.fd_empty = true;
    }

    /// Writes slot `si`'s membership from [`classify`]: out of every set,
    /// then into the sets it is in. A slot whose masks are zero is in no
    /// set, so it clears nothing.
    #[inline]
    pub fn put(&mut self, si: usize, class: Option<Class>) {
        if self.all_empty {
            if class.is_some() {
                self.add(si, class);
            }
            return;
        }
        let at = self.slot_at(si);
        let prev = match self.bytes.get(at..at + 3) {
            Some(&[a, b, c]) => [a, b, c],
            _ => [0; 3],
        };
        let was = prev[0] | prev[1] | prev[2] != 0;
        if !was {
            if class.is_some() {
                self.add(si, class);
            }
            return;
        }
        if let Some(c) = class
            && prev == c.masks
            && self.has_bit(c.seat, si)
            && self.has_bit(self.n + c.seat, si) == c.mana_any
            && self.has_bit(2 * self.n + c.seat, si) == c.nonmana_any
        {
            return;
        }
        for k in 0..3 * self.n {
            self.bit(k, si, false);
        }
        if class.is_none() {
            self.masks(si, [0; 3]);
        } else {
            self.add(si, class);
        }
    }

    /// Adds slot `si`'s membership from [`classify`] to sets it is not in
    /// yet and writes its masks: [`Self::put`] over empty sets, a
    /// rebuild's step.
    #[inline]
    pub fn add(&mut self, si: usize, class: Option<Class>) {
        if let Some(c) = class {
            self.all_empty = false;
            self.bit(c.seat, si, true);
            if c.mana_any {
                self.bit(self.n + c.seat, si, true);
            }
            if c.nonmana_any {
                self.bit(2 * self.n + c.seat, si, true);
            }
            self.masks(si, c.masks);
        }
    }

    /// Updates slot `si`'s membership in the battlefield face-down set.
    /// Fast path: when `on` is false and the set is empty, checks one cached bool.
    #[inline(always)]
    pub fn put_face_down(&mut self, si: usize, on: bool) {
        if !on && self.fd_empty {
            return;
        }
        self.fd_bit(si, on);
    }

    /// Adds slot `si` to the battlefield face-down set during a rebuild.
    #[inline(always)]
    pub fn add_face_down(&mut self, si: usize, on: bool) {
        if on {
            self.fd_bit(si, true);
        }
    }

    #[inline(always)]
    fn fd_at(&self) -> usize {
        self.fd_at
    }

    fn fd_bit(&mut self, si: usize, on: bool) {
        if on {
            self.fd_empty = false;
        }
        let mask_at = self.fd_at();
        let base = mask_at + 8;
        let Some(b) = self.bytes.get_mut(base + si / 8) else {
            return;
        };
        if (*b & (1 << (si % 8)) != 0) == on {
            return;
        }
        *b ^= 1 << (si % 8);
        let w = si / 32;
        let from = base + 4 * w;
        let live = self
            .bytes
            .get(from..from + 4)
            .is_some_and(|x| x.iter().any(|&b| b != 0));
        if let Some(x) = self.bytes.get_mut(mask_at..mask_at + 8) {
            let mut mask = u64::from_le_bytes(x.try_into().unwrap_or([0; 8]));
            mask = (mask & !(1 << w)) | u64::from(live) << w;
            x.copy_from_slice(&mask.to_le_bytes());
            self.fd_empty = mask == 0;
        }
    }

    /// Where slot `si`'s masks start.
    #[inline(always)]
    fn slot_at(&self, si: usize) -> usize {
        self.slots_at + 3 * si
    }

    #[inline(always)]
    fn has_bit(&self, k: usize, si: usize) -> bool {
        let base = 24 * self.n + k * self.set;
        self.bytes
            .get(base + si / 8)
            .is_some_and(|&b| b & (1 << (si % 8)) != 0)
    }

    fn masks(&mut self, si: usize, m: [u8; 3]) {
        let at = self.slot_at(si);
        if let Some(x) = self.bytes.get_mut(at..at + 3) {
            x.copy_from_slice(&m);
        }
    }

    fn bit(&mut self, k: usize, si: usize, on: bool) {
        let base = 24 * self.n + k * self.set;
        let Some(b) = self.bytes.get_mut(base + si / 8) else {
            return;
        };
        // Already as wanted: the word and its mask stand.
        if (*b & (1 << (si % 8)) != 0) == on {
            return;
        }
        *b ^= 1 << (si % 8);
        // The word mask follows the word (4 bytes) the bit is in.
        let w = si / 32;
        let from = base + 4 * w;
        let live = self
            .bytes
            .get(from..from + 4)
            .is_some_and(|x| x.iter().any(|&b| b != 0));
        if let Some(x) = self.bytes.get_mut(8 * k..8 * k + 8) {
            let mut mask = u64::from_le_bytes(x.try_into().unwrap_or([0; 8]));
            mask = (mask & !(1 << w)) | u64::from(live) << w;
            x.copy_from_slice(&mask.to_le_bytes());
        }
    }
}

/// One activation set, read from a current `derived`.
#[derive(Clone, Copy)]
pub struct Set<'v> {
    bytes: &'v [u8],
    mask: u64,
}

impl Set<'_> {
    /// Bit `k` set when [`Self::word`] `k` is not zero.
    #[inline]
    pub fn mask(&self) -> u64 {
        self.mask
    }

    /// Word `k`: bit `b` is slot `32 k + b`.
    #[inline]
    pub fn word(&self, k: usize) -> u32 {
        self.bytes
            .get(4 * k..4 * k + 4)
            .map_or(0, |x| u32::from_le_bytes(x.try_into().unwrap_or([0; 4])))
    }

    /// The members, ascending.
    pub fn members(&self) -> impl Iterator<Item = u16> + '_ {
        let nz = self.mask;
        (0..64usize)
            .filter(move |k| nz & (1 << k) != 0)
            .flat_map(move |k| {
                let mut m = self.word(k);
                core::iter::from_fn(move || {
                    if m == 0 {
                        return None;
                    }
                    let b = m.trailing_zeros() as usize;
                    m &= m - 1;
                    Some((32 * k + b) as u16)
                })
            })
    }
}

/// `seat`'s activators (`mana` false) or mana sources (`mana` true), empty
/// for a seat past N. Current after a pull of `sba_cand`.
#[inline]
pub fn set<'v>(v: &View<'v>, seat: usize, mana: bool) -> Set<'v> {
    set_k(v, seat, if mana { v.n } else { 0 })
}

/// `seat`'s activators with a non-mana ability (CR 602.1, 605.1a), empty
/// for a seat past N. Current after a pull of `sba_cand`.
#[inline]
pub fn nonmana<'v>(v: &View<'v>, seat: usize) -> Set<'v> {
    set_k(v, seat, 2 * v.n)
}

/// Slot `si`'s ability masks `[non-mana, mana, {T}]`: bit `i` of each for
/// ability `i` of the face its activator set membership was classified
/// from; zero for a slot in no set. Current after a pull of `sba_cand`.
#[inline]
pub fn masks(v: &View<'_>, si: usize) -> [u8; 3] {
    let at = 3 * v.n * (v.s / 8 + 8) + 3 * si;
    v.mana_potential
        .get(at..at + 3)
        .and_then(|x| x.try_into().ok())
        .unwrap_or([0; 3])
}

/// `seat`'s mana sources (`mana` true) or activators with a non-mana
/// ability: the sets the priority listing walks.
#[inline]
pub fn walked<'v>(v: &View<'v>, seat: usize, mana: bool) -> Set<'v> {
    if mana {
        set(v, seat, true)
    } else {
        nonmana(v, seat)
    }
}

/// The abilities of slot `si` the listing of mana (`mana` true) or non-mana
/// abilities decodes: its mask for the class, less the `{T}` ones when the
/// store says it is `tapped` (CR 602.5a, 107.5).
#[inline]
pub fn to_decode(v: &View<'_>, si: usize, mana: bool, tapped: bool) -> u8 {
    let [nonmana, mana_m, tap] = masks(v, si);
    (if mana { mana_m } else { nonmana }) & if tapped { !tap } else { 0xFF }
}

/// Cold `u64` mask decode invoked only when an 8-bit decoded mask equals
/// [`OVERFLOW`] (`0xFF`): returns `0xFF` for a normal 8-ability slot, else
/// decodes the full `0..MAX_SLOT_ABILITIES` mask.
#[cold]
#[inline(never)]
pub fn decode_maybe_overflow(
    v: &View<'_>,
    slot: &gx_state::store::d01_store_identity_zones::Slot,
    prog: &dyn Program,
    si: usize,
    mana: bool,
    tapped: bool,
) -> u64 {
    if !is_overflow(masks(v, si)) {
        return u64::from(OVERFLOW);
    }
    let face = chars::ability_face(prog, chars::copies(v.ce_orders), slot, v.chars, si);
    let lost = printed_lost_at(prog, v, face, si);
    let mut out = 0u64;
    let mut own = 0u8;
    if let Some((card, f)) = face {
        for i in 0..MAX_ABILITIES {
            let Some(ab) = prog.ability(card, f, i) else {
                break;
            };
            own = i + 1;
            // Engine point (CR 602.1): wrong, an ability with no inline bit is never offered.
            let unlisted =
                i >= INLINE_ABILITIES && gx_state::mutant::on("abilities-past-eight-unlisted");
            if lost >> i & 1 == 0 && ab.mana == mana && !(tapped && ab.tap) && !unlisted {
                out |= 1u64 << i;
            }
        }
    }
    let basic = chars::get(v, si).map_or(0, |e| {
        if chars::flags_at(v.chars, si) & ch_flag::SUBTYPES != 0 {
            basic_mana_mask(prog, &e, face)
        } else {
            0
        }
    });
    let granted = granted_abilities(prog, v, si).filter(|_| !granted_ignored());
    for (j, ab) in granted.chain(basic_abilities(basic)).enumerate() {
        let i = usize::from(own) + j;
        if i >= usize::from(MAX_SLOT_ABILITIES) {
            break;
        }
        if ab.mana == mana && !(tapped && ab.tap) {
            out |= 1u64 << i;
        }
    }
    out
}

/// Battlefield face-down permanents (CR 708.2), ascending by slot. Current
/// after a pull of `sba_cand`; an empty set reads one u64 word mask only.
pub fn face_down<'v>(v: &View<'v>) -> Set<'v> {
    let none = Set {
        bytes: &[],
        mask: 0,
    };
    let base = 3 * v.n * (v.s / 8 + 8) + 3 * v.s;
    let region: &'v [u8] = v.mana_potential;
    let mask = match region.get(base..base + 8) {
        Some(x) => u64::from_le_bytes(x.try_into().unwrap_or([0; 8])),
        None => return none,
    };
    if mask == 0 {
        return none;
    }
    let sb = v.s / 8;
    region
        .get(base + 8..base + 8 + sb)
        .map_or(none, |bytes| Set { bytes, mask })
}

/// Set `base + seat`; an empty set reads its word mask only.
#[inline]
fn set_k<'v>(v: &View<'v>, seat: usize, base: usize) -> Set<'v> {
    let none = Set {
        bytes: &[],
        mask: 0,
    };
    let k = base + seat;
    let region: &'v [u8] = v.mana_potential;
    let mask = match region.get(8 * k..8 * k + 8) {
        Some(x) if seat < v.n => u64::from_le_bytes(x.try_into().unwrap_or([0; 8])),
        _ => return none,
    };
    if mask == 0 {
        return none;
    }
    let sb = v.s / 8;
    let at = 24 * v.n + k * sb;
    region
        .get(at..at + sb)
        .map_or(none, |bytes| Set { bytes, mask })
}
