//! `gx-core::control::activate::potential::alts`: a source's cost-free mana
//! alternatives, bucketed by restriction key (CR 106.6, 106.1; 05 "Mana
//! potential").
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! One permanent can serve several restriction classes: a land with `{T}: add
//! {C}` (class 0) and `{T}: add {W}` / `{T}: add {U}` (class 64) has two
//! buckets, one per class, because one mana unit carries one class; the
//! source makes one unit under one of them (it taps once, CR 605.3a). Per type the first
//! ability adding it names the unit's key, unless a later one adds it without a
//! restriction, so abilities that share a key stay one unit with every type in its mask.

use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::branch::{branched_const, one_unit_branched};
use super::{Ctx, GameStore, SingleAdd, single_add};
use crate::mana::{self, ALTS};

/// The class-and-attributes part of a unit key (`k & 0xf0ff`): the type nibble
/// is what a bucket's mask holds instead.
pub(super) const REST: u16 = 0xf0ff;

/// Encoded multi-unit alternatives for a source past [`ALTS`] distinct keys,
/// ready for [`crate::mana::Multi::push_with`].
pub(super) struct GroupedAlts {
    pub(super) keys: [u16; ALTS],
    pub(super) amts: [u8; ALTS],
    pub(super) masks: [u8; ALTS],
    pub(super) len: usize,
}

/// How the multi-unit tracker in [`Alts`] stores constant single-word
/// alternatives.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MultiMode {
    /// Up to [`ALTS`] distinct keys stored individually in `(m_keys, m_amts)`
    /// sorted by `key`.
    Exact,
    /// Past [`ALTS`] distinct keys: up to [`ALTS`] groups stored in
    /// `(m_keys, m_amts, m_masks)` sorted by `(rest, amt)`, where `m_keys[i]`
    /// is `key & REST`, `m_amts[i]` is the amount, and `m_masks[i]` is the
    /// non-zero bitmask of mana types with that `(rest, amt)` (disjoint per
    /// `rest`).
    Grouped,
    /// Past capacity, non-constant, unproved branch, or the
    /// `one-type-arm-unread` mutant.
    Approx,
}

/// A source's alternatives so far: single-unit flex tracking (`mask`, `keys`,
/// `units`) and constant single-word multi-unit tracking (`m_keys`, `m_amts`,
/// `m_masks`, `m_n`, `mode`).
pub(super) struct Alts {
    pub(super) mask: u8,
    keys: [u16; unit::TYPES],
    pub(super) units: bool,
    m_keys: [u16; ALTS],
    m_amts: [u8; ALTS],
    m_masks: [u8; ALTS],
    m_n: u8,
    mode: MultiMode,
    /// The each-unit abilities read ([`super::each::shape`]): per ability its
    /// restriction key, the units it adds and the types each unit may be.
    e_keys: [u16; ALTS],
    e_amts: [u8; ALTS],
    e_masks: [u8; ALTS],
    e_n: u8,
    /// An each-unit ability adds two or more units: the single-unit and
    /// constant trackers leave it out, so only [`each_alts`](Self::each_alts)
    /// reads the source whole.
    wide: bool,
    /// Every ability read is a constant word or an each-unit ability, and all
    /// of them fit [`ALTS`] places.
    e_ok: bool,
}

impl Alts {
    /// Empty: no type, no key, every alternative a single unit and exact.
    pub(super) const fn new() -> Self {
        Self {
            mask: 0,
            keys: [0; unit::TYPES],
            units: true,
            m_keys: [0; ALTS],
            m_amts: [0; ALTS],
            m_masks: [0; ALTS],
            m_n: 0,
            mode: MultiMode::Exact,
            e_keys: [0; ALTS],
            e_amts: [0; ALTS],
            e_masks: [0; ALTS],
            e_n: 0,
            wide: false,
            e_ok: true,
        }
    }

    /// Notes an each-unit ability for [`each_alts`](Self::each_alts): `n`
    /// units of key `key`, each any type of `mask` (CR 106.1, 605.3a).
    fn record_each(&mut self, key: u16, amt: u8, mask: u8) {
        let n = usize::from(self.e_n);
        if let (Some(k), Some(a), Some(m)) = (
            self.e_keys.get_mut(n),
            self.e_amts.get_mut(n),
            self.e_masks.get_mut(n),
        ) {
            (*k, *a, *m) = (key, amt, mask);
            self.e_n += 1;
        } else {
            self.e_ok = false;
        }
    }

    /// The alternatives of a source whose every ability is a constant word or
    /// an each-unit ability, at least one adding two or more units: `(key,
    /// amount, mask)` per alternative, a constant word with mask `0` and an
    /// each-unit ability with the types each of its units may be (CR 605.3a:
    /// the source taps once and makes one of them; CR 106.6: each keeps its
    /// own restriction key). `None` for any other source.
    pub(super) fn each_alts(&self) -> Option<GroupedAlts> {
        let e = usize::from(self.e_n);
        if !self.e_ok
            || !self.wide
            || self.mode == MultiMode::Approx
            || gx_state::mutant::on("potential-each-alts-unread")
        {
            return None;
        }
        let mut out = self.const_alts().unwrap_or(GroupedAlts {
            keys: [0; ALTS],
            amts: [0; ALTS],
            masks: [0; ALTS],
            len: 0,
        });
        if out.len + e > ALTS {
            return None;
        }
        for i in 0..e {
            let at = out.len + i;
            *out.keys.get_mut(at)? = *self.e_keys.get(i)?;
            *out.amts.get_mut(at)? = *self.e_amts.get(i)?;
            *out.masks.get_mut(at)? = *self.e_masks.get(i)?;
        }
        out.len += e;
        Some(out)
    }

    fn record_unit(&mut self, k: u16) {
        let t = usize::from(unit::ty(k));
        let seen = self.mask & (1 << t) != 0;
        self.mask |= 1 << t;
        let Some(key) = self.keys.get_mut(t) else {
            return;
        };
        if !seen {
            *key = k;
        } else if unit::class(*key) != 0
            && unit::class(*key) != unit::class(k)
            && !gx_state::mutant::on("first-ability-names-the-restriction")
        {
            // CR 106.6: mana that pays anything stands for mana of the same
            // type that does not; two restrictions are two alternatives.
            if unit::class(k) == 0 {
                *key = k;
            } else {
                self.units = false;
            }
        }
    }

    fn record_const(&mut self, k: u16, amt: u8) {
        if amt == 1 && self.units {
            self.record_unit(k);
        } else {
            self.units = false;
        }
        match self.mode {
            MultiMode::Exact => self.record_multi(k, amt),
            MultiMode::Grouped => self.insert_grouped(k, amt),
            MultiMode::Approx => {}
        }
    }

    /// Inserts `(key, amt)` into `(m_keys, m_amts)` kept sorted by `key` so
    /// identical alternative sets bucket together regardless of ability order.
    /// Two abilities with the same key keep the larger amount; exceeding
    /// [`ALTS`] distinct keys switches to [`MultiMode::Grouped`].
    fn record_multi(&mut self, key: u16, amt: u8) {
        let n = usize::from(self.m_n);
        let mut pos = n;
        for i in 0..n {
            let Some(&cur) = self.m_keys.get(i) else {
                break;
            };
            if cur == key {
                if let Some(a) = self.m_amts.get_mut(i)
                    && amt > *a
                {
                    *a = amt;
                }
                return;
            }
            if cur > key {
                pos = i;
                break;
            }
        }
        if n >= ALTS {
            self.enter_grouped(key, amt);
            return;
        }
        for i in (pos..n).rev() {
            if let (Some(&pk), Some(&pa)) = (self.m_keys.get(i), self.m_amts.get(i))
                && let (Some(dk), Some(da)) =
                    (self.m_keys.get_mut(i + 1), self.m_amts.get_mut(i + 1))
            {
                *dk = pk;
                *da = pa;
            }
        }
        if let (Some(dk), Some(da)) = (self.m_keys.get_mut(pos), self.m_amts.get_mut(pos)) {
            *dk = key;
            *da = amt;
            self.m_n += 1;
        } else {
            self.mode = MultiMode::Approx;
        }
    }

    /// Switches from [`MultiMode::Exact`] to [`MultiMode::Grouped`], folding
    /// the [`ALTS`] recorded keys and `(key, amt)` into groups keyed by
    /// `(key & REST, amt)`.
    fn enter_grouped(&mut self, key: u16, amt: u8) {
        // The engine point drops the alternative: the source then counts its
        // first ability's yield alone (one colour).
        if gx_state::mutant::on("one-type-arm-unread") {
            self.mode = MultiMode::Approx;
            return;
        }
        let old_keys = self.m_keys;
        let old_amts = self.m_amts;
        let old_n = usize::from(self.m_n).min(ALTS);
        self.m_keys = [0; ALTS];
        self.m_amts = [0; ALTS];
        self.m_masks = [0; ALTS];
        self.m_n = 0;
        self.mode = MultiMode::Grouped;
        for (&k, &a) in old_keys.iter().zip(&old_amts).take(old_n) {
            self.insert_grouped(k, a);
        }
        self.insert_grouped(key, amt);
    }

    /// Removes group `idx` from `(m_keys, m_amts, m_masks)`, shifting later
    /// entries down.
    fn remove_group(&mut self, idx: usize) {
        let n = usize::from(self.m_n).min(ALTS);
        if idx >= n {
            return;
        }
        for i in idx..n.saturating_sub(1) {
            if let (Some(&nk), Some(&na), Some(&nm)) = (
                self.m_keys.get(i + 1),
                self.m_amts.get(i + 1),
                self.m_masks.get(i + 1),
            ) && let (Some(dk), Some(da), Some(dm)) = (
                self.m_keys.get_mut(i),
                self.m_amts.get_mut(i),
                self.m_masks.get_mut(i),
            ) {
                (*dk, *da, *dm) = (nk, na, nm);
            }
        }
        let last = n - 1;
        if let (Some(dk), Some(da), Some(dm)) = (
            self.m_keys.get_mut(last),
            self.m_amts.get_mut(last),
            self.m_masks.get_mut(last),
        ) {
            (*dk, *da, *dm) = (0, 0, 0);
        }
        self.m_n = last as u8;
    }

    /// Checks whether `(rest, bit)` is already recorded in a group: returns
    /// `true` if the existing amount dominates `amt` (`old >= amt`), or removes
    /// `bit` from the weaker group (dropping the group when empty) and returns
    /// `false`.
    fn drop_dominated_type(&mut self, rest: u16, amt: u8, bit: u8) -> bool {
        let n = usize::from(self.m_n).min(ALTS);
        for i in 0..n {
            let (Some(&k), Some(&a), Some(&m)) =
                (self.m_keys.get(i), self.m_amts.get(i), self.m_masks.get(i))
            else {
                break;
            };
            if k == rest && m & bit != 0 {
                if amt <= a {
                    return true;
                }
                let next = m & !bit;
                if next == 0 {
                    self.remove_group(i);
                } else if let Some(dm) = self.m_masks.get_mut(i) {
                    *dm = next;
                }
                return false;
            }
        }
        false
    }

    /// Inserts `(key, amt)` into `(m_keys, m_amts, m_masks)` sorted by
    /// `(key & REST, amt)`. Same-key lower amounts are ignored; a higher amount
    /// upgrades the type out of its weaker group. Exceeding [`ALTS`] distinct
    /// `(rest, amt)` groups switches to [`MultiMode::Approx`].
    fn insert_grouped(&mut self, key: u16, amt: u8) {
        if self.mode != MultiMode::Grouped {
            return;
        }
        let ty = unit::ty(key);
        if usize::from(ty) >= unit::TYPES {
            self.mode = MultiMode::Approx;
            return;
        }
        let rest = key & REST;
        let bit = 1u8 << ty;
        if self.drop_dominated_type(rest, amt, bit) {
            return;
        }
        let n = usize::from(self.m_n).min(ALTS);
        let mut pos = n;
        for i in 0..n {
            let (Some(&cur_k), Some(&cur_a)) = (self.m_keys.get(i), self.m_amts.get(i)) else {
                break;
            };
            if (cur_k, cur_a) == (rest, amt) {
                if let Some(dm) = self.m_masks.get_mut(i) {
                    *dm |= bit;
                }
                return;
            }
            if (cur_k, cur_a) > (rest, amt) {
                pos = i;
                break;
            }
        }
        if n >= ALTS {
            self.mode = MultiMode::Approx;
            return;
        }
        for i in (pos..n).rev() {
            if let (Some(&pk), Some(&pa), Some(&pm)) =
                (self.m_keys.get(i), self.m_amts.get(i), self.m_masks.get(i))
                && let (Some(dk), Some(da), Some(dm)) = (
                    self.m_keys.get_mut(i + 1),
                    self.m_amts.get_mut(i + 1),
                    self.m_masks.get_mut(i + 1),
                )
            {
                (*dk, *da, *dm) = (pk, pa, pm);
            }
        }
        if let (Some(dk), Some(da), Some(dm)) = (
            self.m_keys.get_mut(pos),
            self.m_amts.get_mut(pos),
            self.m_masks.get_mut(pos),
        ) {
            (*dk, *da, *dm) = (rest, amt, bit);
            self.m_n += 1;
        } else {
            self.mode = MultiMode::Approx;
        }
    }

    /// Encoded alternatives for a multi-unit source with more than [`ALTS`]
    /// distinct keys whose `(key & REST, amt)` groups fit in [`ALTS`] slots
    /// (CR 106.1, 605.3a): single-type groups encode as fixed keys (`mask = 0`),
    /// single-unit multi-type groups as flexible masks, and multi-unit
    /// multi-type groups with [`mana::multi::ONE_TYPE`].
    pub(super) fn grouped_alts(&self) -> Option<GroupedAlts> {
        if self.mode != MultiMode::Grouped || self.units || self.wide {
            return None;
        }
        self.const_alts()
    }

    /// The recorded constant words as multi alternatives, `(key, amount,
    /// mask)` each: exact keys as they are, grouped types as [`grouped_alts`]
    /// encodes them. `None` past [`ALTS`], with no word, or in any other mode.
    fn const_alts(&self) -> Option<GroupedAlts> {
        let len = usize::from(self.m_n);
        if self.mode == MultiMode::Approx || len == 0 || len > ALTS {
            return None;
        }
        let (mut keys, mut amts, mut masks) = ([0u16; ALTS], [0u8; ALTS], [0u8; ALTS]);
        for i in 0..len {
            let (Some(&rest), Some(&amt), Some(&mask)) =
                (self.m_keys.get(i), self.m_amts.get(i), self.m_masks.get(i))
            else {
                return None;
            };
            let (k, mk) = if self.mode == MultiMode::Exact {
                (rest, 0)
            } else if mask.count_ones() == 1 {
                (rest | u16::from(mask.trailing_zeros() as u8) << 8, 0)
            } else if amt == 1 {
                (rest, mask)
            } else {
                (rest, mask | mana::multi::ONE_TYPE)
            };
            if let (Some(dk), Some(da), Some(dm)) =
                (keys.get_mut(i), amts.get_mut(i), masks.get_mut(i))
            {
                (*dk, *da, *dm) = (k, amt, mk);
            }
        }
        Some(GroupedAlts {
            keys,
            amts,
            masks,
            len,
        })
    }

    /// Reads one ready mana ability into both single-unit and multi-unit
    /// trackers in a single op pass.
    pub(super) fn note<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        me: Option<u16>,
        ab: &Ability<'_>,
        src: (u16, bool),
    ) {
        // An each-unit ability is read as before and also kept whole.
        let each = super::each::shape(ab, src.1);
        if let Some(e) = &each {
            self.record_each(e.key, e.n, e.mask);
            if e.n >= 2 {
                self.wide = true;
                return;
            }
        }
        match single_add(ab, src) {
            SingleAdd::Const(k, amt) => self.record_const(k, amt),
            SingleAdd::Branched => {
                self.e_ok &= each.is_some();
                // CR 605.3a: a proved arm that is one typed constant is that
                // constant, at its amount (two units for "add two instead").
                if let Some((k, amt)) = branched_const(cx, ab, seat, src) {
                    self.record_const(k, amt);
                    return;
                }
                self.mode = MultiMode::Approx;
                if self.units {
                    match one_unit_branched(cx, ab, seat, src) {
                        Some(k) => self.record_unit(k),
                        None => self.units = false,
                    }
                }
            }
            SingleAdd::Other => {
                self.e_ok &= each.is_some();
                // CR 605.3b, 106.4: one `ADD_MANA` of a count read from the
                // board is that count's word as it would resolve now, one
                // alternative of its own (a number of mana of one chosen
                // colour is one such ability per colour, CR 106.1).
                if let Some((k, amt)) = counted_const(cx, ab, seat, me) {
                    self.record_const(k, amt);
                    return;
                }
                self.units = false;
                self.mode = MultiMode::Approx;
            }
        }
    }

    /// One bucket per distinct restriction key, masked to the types that key
    /// adds; writes `(key, mask)` into `out` and returns how many. Zero when
    /// an alternative is not a single unit, or when there is no type at all.
    pub(super) fn buckets(&self, out: &mut [(u16, u8); unit::TYPES]) -> usize {
        if self.units && !self.wide {
            buckets(self.mask, &self.keys, out)
        } else {
            0
        }
    }

    /// The recorded `(keys, amounts)` slices when every noted ability was one
    /// unbranched constant `ADD_MANA` word and at most [`ALTS`] distinct keys
    /// appeared.
    pub(super) fn multi_alts(&self) -> Option<(&[u16], &[u8])> {
        let n = usize::from(self.m_n);
        if self.mode != MultiMode::Exact || n == 0 || n > ALTS || self.wide {
            return None;
        }
        Some((self.m_keys.get(..n)?, self.m_amts.get(..n)?))
    }
}

/// The `(key, amount)` of the one `ADD_MANA` of `ab` whose amount is counted
/// from the board ([`super::counted_yield`]), as it would add if it
/// resolved now; `None` for any other shape, for a second `ADD_MANA`, for a
/// count of none (it adds nothing, CR 106.5) and for a type no unit has.
#[cold]
#[inline(never)]
fn counted_const<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    seat: u8,
    me: Option<u16>,
) -> Option<(u16, u8)> {
    use gx_prog::op::Opcode;
    let ops = ab.effect.ops;
    let mut adds = ops
        .iter()
        .enumerate()
        .filter(|(_, o)| o.is(Opcode::AddMana));
    let ((pc, _), None) = (adds.next()?, adds.next()) else {
        return None;
    };
    if super::has_branch(ops) {
        return None;
    }
    let w = super::counted_yield(cx, ops, ab.effect.consts, seat, me, pc)?;
    let (k, amt) = (unit::key_of(w), ((w >> 16) & 0xff) as u8);
    (amt > 0 && usize::from(unit::ty(k)) < unit::TYPES).then_some((k, amt))
}

/// One bucket per distinct restriction key (`class` and attributes) among the
/// types in `mask`, each masked to the types that key adds: a source whose
/// abilities share one key is one unit with every type in its mask, a source
/// admitted under two classes is one unit per class. Writes `(key, mask)`
/// pairs into `out` and returns how many.
pub(crate) fn buckets(
    mask: u8,
    keys: &[u16; unit::TYPES],
    out: &mut [(u16, u8); unit::TYPES],
) -> usize {
    let mut n = 0;
    for t in 0..unit::TYPES {
        if mask & (1 << t) == 0 {
            continue;
        }
        let key = keys.get(t).copied().unwrap_or(0) & REST;
        match out
            .get_mut(..n)
            .and_then(|b| b.iter_mut().find(|b| b.0 == key))
        {
            Some(b) => b.1 |= 1 << t,
            None => {
                if let Some(dst) = out.get_mut(n) {
                    *dst = (key, 1 << t);
                }
                n += 1;
            }
        }
    }
    n
}
