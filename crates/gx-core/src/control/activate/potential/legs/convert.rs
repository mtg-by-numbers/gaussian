//! `gx-core::control::activate::potential::convert`: a mana ability whose cost
//! taps another untapped permanent, when every permanent left for that cost is
//! a mana source the walk already counted (CR 605.1a, 601.2g, 118.10).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! The counted source makes its own unit or is tapped for the cost, and then the
//! ability makes its unit: one or the other, never both. So the source's unit
//! leaves the supply and the choice of the two takes its place: one flexible unit
//! of both type sets when they carry the same restriction and attributes, else
//! a bucket of two alternatives. Nothing that was payable stops being so. Only a
//! leg of one permanent is read: a leg of more takes out more than it adds.
//!
//! A source whose `{T}` also adds a cost-free word the walk counted gives up
//! that word too (CR 605.3a: one `{T}` pays one ability): the pair is then one
//! coupled entry ([`Coupled::push_pair`](crate::mana::Coupled::push_pair)) that
//! trades the source's word and the helper's unit for the ability's unit.
//! A source of several such abilities gives up the one unit the walk counted
//! for them: with `flex_mana`, one flexible unit of their types.
//!
//! A helper counted with two or more units of one key (`{T}: add {B}{B}`, or
//! the same with a sacrifice of itself) is paired the same way, by a coupled
//! entry that forfeits all of them: its units, or the ability's one.

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::derive::{Buffer, View};

use super::super::alts::REST;
use super::super::coupled::tap_free_word;
use super::super::slot::{self, MultiShape, SlotMana, lost_ab};
use super::super::{Ctx, GameStore, StepError, mana_mask};
use super::{Budget, Pools, STARVED, Skip, bit, clear_bit, has_tap_leg, set_bit};
use crate::control::activate::bar::Lost;
use crate::control::activate::walk::decode_overflow_slot;
use crate::control::activate::{SLOT_WORDS, bits, costs, pay, plain, try_ready};
use crate::mana::coupled::flex_word;
use crate::mana::{Supply, merge, type_mask};

/// Counts each tap-leg ability `budget` found without a free helper, taking
/// one counted source's unit out of `s` for its cost. With `freed`, the free
/// helpers of each paired leg of several are noted there too.
#[cold]
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lost: Option<&Lost>,
    budget: &mut Budget<'_>,
    s: &mut Supply,
    mut freed: Option<&mut [u32; SLOT_WORDS]>,
) -> Result<(), StepError> {
    let (starved, n) = (budget.starved, usize::from(budget.n_starved));
    let list = starved.get(..n.min(STARVED)).unwrap_or(&[]);
    for &slot in list {
        let Some((ab, mask)) = tap_leg(cx, slot)? else {
            continue;
        };
        let Some(l) = ab.costs.iter().find(|l| l.kind == leg::TAP_UNTAPPED) else {
            continue;
        };
        if !budget.can_tap_self(slot) {
            continue;
        }
        let (pools, mut cands) = helpers(cx, seat, (slot, &ab, l), (lost, list), budget);
        let free = match l.n {
            1 => [0; SLOT_WORDS],
            k => match split(
                cx,
                seat,
                (slot, k),
                (lost, budget.skip),
                (&pools, &mut cands),
            )? {
                Some(free) => free,
                None => continue,
            },
        };
        if pair(cx, seat, (slot, mask, l.n), (&cands, lost), budget, s)? {
            mark_free(budget, &free, freed.as_deref_mut());
        }
    }
    Ok(())
}

/// The first mana ability of `slot` with a tap leg, and the mask of all of
/// them.
fn tap_leg<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    slot: u16,
) -> Result<Option<(Ability<'e>, u64)>, StepError> {
    let prog = cx.env.derive.prog;
    let at = plain::face_of(cx.g, &*cx.d, prog, slot);
    let (mut mask, mut want) = (0u64, mana_mask(cx, slot)?);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        if plain::ability_in(&*cx.d, prog, at, slot, i).is_some_and(|(a, _)| has_tap_leg(&a)) {
            mask |= 1u64 << i;
        }
    }
    let ab = plain::ability_in(&*cx.d, prog, at, slot, mask.trailing_zeros() as u8);
    Ok(ab.map(|(a, _)| (a, mask)))
}

/// The walk's pools as the pairing reads them, and the candidates of `slot`'s
/// tap leg `l` they leave: none another starved ability's source (`list`),
/// but for a leg of several the source itself. A source only its own `{T}`
/// mana ability tapped is a candidate: `pair` trades that mana away (CR
/// 605.3a).
fn helpers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, ab, l): (u16, &Ability<'_>, &Leg),
    (lost, list): (Option<&Lost>, &[u16]),
    budget: &Budget<'_>,
) -> (Pools, [u32; SLOT_WORDS]) {
    let (mut pools, skip) = (budget.pools.unwrap_or(Pools::EMPTY), budget.skip);
    if !(gx_state::mutant::LIVE && gx_state::mutant::on("tap-pair-skips-own-tapped")) {
        for (t, o) in pools.tapped.iter_mut().zip(&pools.own_tap) {
            *t &= !o;
        }
    }
    let who: costs::Who = (
        seat,
        slot,
        costs::removes_self(ab),
        budget.outer_reserved,
        ab.tap.then_some(slot),
    );
    let mut cands = [0u32; SLOT_WORDS];
    costs::each_unordered(cx, l, who, |c| {
        let starved_c = list.contains(&c) && (l.n == 1 || c != slot);
        if !starved_c
            && !pools.excluded(lost, skip, l.kind, slot, c)
            && let Some(w) = cands.get_mut(usize::from(c) / 32)
        {
            *w |= 1 << (c % 32);
        }
        true
    });
    (pools, cands)
}

/// Taps the free helpers `free` of a paired leg, noting them in `freed`.
fn mark_free(
    budget: &mut Budget<'_>,
    free: &[u32; SLOT_WORDS],
    freed: Option<&mut [u32; SLOT_WORDS]>,
) {
    let p = budget.pools.get_or_insert(Pools::EMPTY);
    for (t, f) in p.tapped.iter_mut().zip(free) {
        *t |= f;
    }
    if let Some(x) = freed {
        for (w, f) in x.iter_mut().zip(free) {
            *w |= f;
        }
    }
}

/// The pairing for `claimed_pools` (convoke and improvise candidates, CR
/// 605.3a, 702.51a): of what it marks, only the free helpers of a paired leg
/// of several are kept as taken. A source paired, or tapped for its own
/// ability, stays as the walk left it: convoke merges its tap with its own
/// mana (`merge_slot_tap_pay`), which the pairing already traded.
pub(super) fn take_free<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<(), StepError> {
    let (before, mut freed) = (budget.pools, [0u32; SLOT_WORDS]);
    run(cx, seat, None, budget, s, Some(&mut freed))?;
    budget.pools = before;
    if freed != [0; SLOT_WORDS] {
        let p = budget.pools.get_or_insert(Pools::EMPTY);
        for (t, f) in p.tapped.iter_mut().zip(&freed) {
            *t |= f;
        }
    }
    Ok(())
}

/// For a leg tapping `k` (two or more) permanents, takes the free helpers out
/// of `cands`, leaving the counted sources (`is_counted_tap_source`), and
/// returns them; `None` unless exactly one counted source is wanted beside
/// them: a leg of two counted sources gives up two units for one. The
/// source itself, when its ability has no `{T}`, may be one of the free
/// helpers, never a counted one.
fn split<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, k): (u16, u16),
    (lost, skip): (Option<&Lost>, Skip<'_>),
    (pools, cands): (&Pools, &mut [u32; SLOT_WORDS]),
) -> Result<Option<[u32; SLOT_WORDS]>, StepError> {
    let (mut free, mut n, raw) = ([0u32; SLOT_WORDS], 0u16, *cands);
    for c in bits(&raw) {
        let counted = act_sets::has_mana(&cx.d.view(), usize::from(c))
            && is_counted_tap_source(cx, seat, c, (lost, skip), pools)?;
        if counted && c != slot {
            continue;
        }
        if let (Some(w), Some(f)) = (
            cands.get_mut(usize::from(c) / 32),
            free.get_mut(usize::from(c) / 32),
        ) {
            *w &= !(1 << (c % 32));
            *f |= u32::from(!counted) << (c % 32);
            n += u16::from(!counted);
        }
    }
    Ok((n + 1 == k).then_some(free))
}

/// The permanent that chooses otherwise in a walk for one payment (`one_pay`,
/// CR 605.3a, 118.3): it makes no mana of its own and any leg may take it
/// (`Fodder`); no leg but its own takes it (`Keep`); or the first sacrifice leg
/// to meet it leaves it to the next (`Pass`; its own mana made).
#[derive(Clone, Copy)]
pub(in super::super) enum Alt {
    Fodder(u16),
    Keep(u16),
    Pass(u16),
}

impl Budget<'_> {
    /// The walk where `alt`'s permanent chooses otherwise ([`Alt`]).
    pub(in super::super) fn alt(mut self, alt: Option<Alt>) -> Self {
        let (alt, pass) = match alt {
            None => return self,
            Some(Alt::Fodder(c)) => (Some((c, true)), None),
            Some(Alt::Keep(c)) => (Some((c, false)), None),
            Some(Alt::Pass(c)) => (None, Some((c, u16::MAX))),
        };
        self.pools = Some(Pools {
            alt,
            pass,
            ..Pools::EMPTY
        });
        self
    }
    /// Whether the walk claimed for some ability with a tap leg.
    pub(in super::super) const fn tap_leg(&self) -> bool {
        self.tap_leg
    }
    /// Whether a sacrifice leg of the walk met a permanent taken or wanted
    /// otherwise (`order`).
    pub(in super::super) fn contested(&self) -> Option<[u32; SLOT_WORDS]> {
        let p = self.pools.as_ref()?;
        p.contest.iter().any(|&w| w != 0).then_some(p.contest)
    }
    /// [`Budget::claim`] of up to `cap` activations of `ab`, an ability of
    /// `who` without `{T}` (`emit_pools`), noting it starved when its tap leg
    /// found no free helper, as `tap_fits` does for one with `{T}`.
    pub(super) fn claim_pool<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        who: (u8, u16),
        (ab, lost): (&Ability<'_>, Option<&Lost>),
        cap: u16,
    ) -> Result<u16, StepError> {
        let reps = self.claim(cx, who, (ab, lost), (cap, true))?;
        let off = gx_state::mutant::LIVE && gx_state::mutant::on("tapless-tap-leg-never-paired");
        if reps == 0 && cap != 0 && has_tap_leg(ab) && !off {
            self.note_starved(who.1);
        }
        Ok(reps)
    }
}

/// Taps one helper of `cands` for the ability `mask` of `slot`. The one-unit
/// helper whose unit `s` holds most copies of goes first: the other copies
/// still make that type, where a lone unit's type is gone (CR 601.2g, 605.1a).
/// Slot order breaks ties and is the fallback; a helper of several units,
/// which takes them all, comes last.
fn pair<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, mask, k): (u16, u64, u16),
    (cands, lost): (&[u32; SLOT_WORDS], Option<&Lost>),
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<bool, StepError> {
    // The word `slot`'s cost-free `{T}` put in the supply: the pairing forfeits it.
    let plain = match free_side(cx, seat, (slot, mask), lost)? {
        _ if gx_state::mutant::on("tap-pair-keeps-plain-unit") => None,
        w => w,
    };
    let mut most = 0;
    for c in bits(cands) {
        if let Some((own, 1)) = single(cx, seat, c)? {
            most = most.max(copies(s, own));
        }
    }
    for pass in 0..3 {
        for c in bits(cands) {
            let Some((own, units)) = single(cx, seat, c)? else {
                continue;
            };
            if (pass == 2) != (units > 1) || pass == 0 && copies(s, own) != most {
                continue;
            }
            let mut made = Supply::of([0; unit::CELLS]);
            budget.converting = true;
            let r = slot::source_with_want(cx, seat, slot, mask, lost, budget, &mut made);
            budget.converting = false;
            r?;
            let Some(other) = only_unit(&made) else {
                return Ok(false);
            };
            // Engine point (CR 605.3a, 601.2h): a helper only its own `{T}`
            // tapped, or one of a leg of several, keeps its mana beside the cost's.
            let only_own_tap = budget.pools.is_some_and(|p| bit(&p.own_tap, c));
            if (only_own_tap || k > 1)
                && gx_state::mutant::LIVE
                && gx_state::mutant::on("tap-cost-helper-counted-twice")
            {
                put_back(s, other);
                return Ok(true);
            }
            let bonus = super::trade::bonus(cx, seat, lost, budget, c)?;
            match put(
                s,
                ((own, units), other),
                (plain, bonus),
                &mut cx.env.mana_approx,
            ) {
                None => continue,
                Some(true) => {
                    let p = budget.pools.get_or_insert(Pools::EMPTY);
                    set_bit(&mut p.tapped, c);
                    clear_bit(&mut p.own_tap, c);
                    return Ok(true);
                }
                Some(false) => return Ok(false),
            }
        }
    }
    Ok(false)
}

/// The word `slot`'s ready cost-free `{T}` mana abilities (all but those of
/// `mask`) put in the supply; `None` for none or a shape not read here. One
/// ability: its constant word ([`tap_free_word`]). Several of one unit each,
/// of one restriction key: the one unit of their types the scan counted for
/// the one `{T}` (CR 605.3a, 106.1), a [`flex_word`], or the cell word when
/// the types are one. A starved tap-leg ability is a legged one, so its
/// source was scanned whole, with `flex_mana` or without.
fn free_side<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, mask): (u16, u64),
    lost: Option<&Lost>,
) -> Result<Option<u32>, StepError> {
    match tap_free_word(cx, seat, (slot, mask), lost)? {
        Some(w) => return Ok((w != 0).then_some(w)),
        None if gx_state::mutant::on("many-plain-taps-unpaired") => return Ok(None),
        None => {}
    }
    let (mut want, mut first, mut types) = (mana_mask(cx, slot)? & !mask, 0u32, 0u8);
    while want != 0 {
        let i = want.trailing_zeros();
        want &= want - 1;
        // This ability alone: 0 when it is no ready cost-free `{T}` one.
        let Some(w) = tap_free_word(cx, seat, (slot, !(1u64 << i)), lost)? else {
            return Ok(None);
        };
        if w == 0 {
            continue;
        }
        first = if first == 0 { w } else { first };
        let k = unit::key_of(w);
        if unit::count(w) != 1 || type_mask(k) == 0 || k & REST != unit::key_of(first) & REST {
            return Ok(None);
        }
        types |= type_mask(k);
    }
    Ok(match types.count_ones() {
        0 => None,
        1 => Some(first),
        _ => Some(flex_word(unit::key_of(first) & REST, types, 1)),
    })
}

/// Trades the helper's `units` units of `own` for the ability's unit `other`
/// in `s`, the source's counted cost-free word `plain` forfeited with them
/// (CR 605.3a): `Some(true)` when the helper is spent, `Some(false)` when `s`
/// keeps both sides and the pairing stops, `None` when `s` lacks `own`. With
/// `bonus`, the word an outlet adds for the tapped helper joins `other`
/// (`trade::bonus`, CR 701.21a).
pub(super) fn put(
    s: &mut Supply,
    ((own, units), other): ((Unit, u8), Unit),
    (plain, bonus): (Option<u32>, Option<u32>),
    approx: &mut u32,
) -> Option<bool> {
    if gx_state::mutant::on("tap-cost-source-keeps-mana") {
        either(s, other, other);
        return Some(true);
    }
    // Several units: only an entry that forfeits them all is exact (CR 118.10).
    let plain = plain.or((units > 1 || bonus.is_some()).then_some(0));
    if let Some(fw) = plain {
        let ok = s
            .coupled
            .push_pair([word(other), bonus.unwrap_or(0)], fw, words(own, units));
        // No room: both units stay, the ability's left out.
        *approx = approx.saturating_add(u32::from(!ok));
        return Some(ok);
    }
    if !take_out(s, own) {
        return None;
    }
    if !either(s, own, other) {
        // No room for the choice: the source's own unit, as before.
        put_back(s, own);
        return Some(false);
    }
    Some(true)
}

/// How many units of `(key, 0)` the fixed cells of `s` hold; a flexible unit
/// has none counted.
fn copies(s: &Supply, (key, mask): Unit) -> u32 {
    if mask != 0 {
        return 0;
    }
    s.cells
        .iter()
        .filter(|&&c| unit::count(c) > 0 && unit::key_of(c) == key)
        .map(|&c| u32::from(unit::count(c)))
        .sum()
}

/// One unit: its key, and the types it can be (0: the key's own type).
pub(super) type Unit = (u16, u8);

/// `u` as one mana word: a cell word, or a [`flex_word`] of one unit.
pub(super) fn word(u: Unit) -> u32 {
    words(u, 1)
}

/// `n` units of `u` as one mana word; a flexible unit is only ever one.
pub(super) fn words((key, mask): Unit, n: u8) -> u32 {
    if mask == 0 {
        unit::word(key, n)
    } else {
        flex_word(key, mask, 1)
    }
}

/// The units source `c` was counted with: one unit, or two or more of one
/// key in the cells, with their number; `None` for none, or for a shape this
/// does not take out.
pub(super) fn single<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    c: u16,
) -> Result<Option<(Unit, u8)>, StepError> {
    Ok(match slot::slot_mana(cx, seat, c, u128::MAX)? {
        SlotMana::SingleFixed { key } => Some(((key, 0), 1)),
        SlotMana::SingleFlex { key, mask } => Some(((key, mask), 1)),
        SlotMana::Multi(MultiShape::Cells { key, amount })
            if !gx_state::mutant::on("multi-unit-helper-unpaired") =>
        {
            Some(((key, 0), amount))
        }
        SlotMana::None | SlotMana::Multi(_) => None,
    })
}

/// Whether the pairing trades source `c`'s units: a shape [`single`] reads,
/// its engine point aside (`one_pay` leaves such a source to the pairing).
pub(in super::super) fn reads<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    c: u16,
) -> Result<bool, StepError> {
    Ok(matches!(
        slot::slot_mana(cx, seat, c, u128::MAX)?,
        SlotMana::SingleFixed { .. }
            | SlotMana::SingleFlex { .. }
            | SlotMana::Multi(MultiShape::Cells { .. })
    ))
}

/// The unit of a supply that holds exactly one, fixed or flexible.
pub(super) fn only_unit(s: &Supply) -> Option<Unit> {
    if s.units() != 1 || s.multi.len != 0 || s.coupled.len != 0 {
        return None;
    }
    let cell = s.cells.iter().find(|&&c| unit::count(c) > 0);
    match cell {
        Some(&c) => Some((unit::key_of(c), 0)),
        None => Some((*s.flex.keys.first()?, *s.flex.masks.first()?)),
    }
}

fn take_out(s: &mut Supply, (key, mask): Unit) -> bool {
    if mask == 0 {
        slot::unmerge_unit(&mut s.cells, key)
    } else {
        s.flex.remove_one(key, mask)
    }
}

pub(super) fn put_back(s: &mut Supply, (key, mask): Unit) {
    if mask == 0 {
        merge(&mut s.cells, unit::word(key, 1));
    } else {
        s.flex.push_counted(key, mask);
    }
}

/// Adds one source that makes unit `a` or unit `b`; `false`, nothing added,
/// when there is no room.
fn either(s: &mut Supply, a: Unit, b: Unit) -> bool {
    let types = |(key, mask): Unit| if mask == 0 { type_mask(key) } else { mask };
    if a.0 & REST == b.0 & REST {
        return s.flex.push_counted(a.0 & REST, types(a) | types(b));
    }
    s.multi.push_with(&[a.0, b.0], &[1, 1], &[a.1, b.1])
}

/// Union of every seat's mana-source bitset in `v` (used by `claim_leg` dry runs).
pub(super) fn all_mana_bits(v: &View<'_>, seats: usize) -> [u32; SLOT_WORDS] {
    let mut out = [0u32; SLOT_WORDS];
    for s in 0..seats {
        let set = act_sets::walked(v, s, true);
        let mut m = set.mask();
        while m != 0 {
            let k = m.trailing_zeros() as usize;
            m &= m - 1;
            if let Some(dst) = out.get_mut(k) {
                *dst |= set.word(k);
            }
        }
    }
    out
}

/// Marks `rem` candidates from `cands` in `pools`, preferring non-mana sources first.
pub(super) fn mark_claimed(
    v: &View<'_>,
    (kind, slot, all): (u8, u16, bool),
    cands: &[u32; SLOT_WORDS],
    mut rem: u16,
    pools: &mut Pools,
) {
    for pass in 0..3u8 {
        for c in bits(cands) {
            if rem == 0 {
                return;
            }
            let has_mana = act_sets::has_mana(v, usize::from(c));
            if all || u8::from(has_mana) * (1 + u8::from(c != slot)) == pass {
                pools.mark(kind, c, slot);
                rem -= 1;
            }
        }
    }
}

/// Whether `cand` already contributes a `{T}` mana ability to `Supply` (CR 118.10).
/// One that also sacrifices `cand` contributes unless another leg sacrificed
/// `cand` first (CR 118.3, 601.2h); one whose graveyard leg has no card left
/// once `skip` and `lost` are left out contributes nothing (`yard::short`).
pub(super) fn is_counted_tap_source<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cand: u16,
    (lost, skip): (Option<&Lost>, Skip<'_>),
    pools: &Pools,
) -> Result<bool, StepError> {
    // A permanent whose own mana `one_pay` leaves out is free for the leg.
    if pools.alt == Some((cand, true)) {
        return Ok(false);
    }
    let m = act_sets::masks(&cx.d.view(), usize::from(cand));
    let mut want = if m[1] != act_sets::OVERFLOW || !act_sets::is_overflow(m) {
        u64::from(m[1] & m[2])
    } else {
        decode_overflow_slot(cx, cand, true, false)
    };
    if want == 0 || !pay::can_tap(cx, cand) {
        return Ok(false);
    }
    let prog = cx.env.derive.prog;
    let at = plain::face_of(cx.g, &*cx.d, prog, cand);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, cand, i) else {
            break;
        };
        if !ab.mana
            || !ab.tap
            || lost_ab(lost, cand, &ab)
            || has_tap_leg(&ab)
            || (costs::removes_self(&ab)
                && bit(&pools.sac, cand)
                && (!bit(&pools.own_sac, cand)
                    || gx_state::mutant::on("tap-sac-source-also-helps")))
        {
            continue;
        }
        if (super::super::coupled::shaped(&ab)
            || (super::super::free(&ab) && try_ready(cx, seat, cand, &ab, true)?))
            && !super::yard::short(cx, (seat, cand), &ab, (skip, lost))
        {
            return Ok(true);
        }
    }
    Ok(false)
}
