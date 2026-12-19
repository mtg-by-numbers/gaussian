//! `gx-core::control::activate::potential::coupled`: the mana abilities whose
//! cost includes mana, read into a seat's supply (CR 605.1a, 601.2g, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! The walks count only cost-free mana abilities ([`free`]); one whose cost
//! has mana is a conversion of other mana, not a unit (`mana::coupled`).
//! A walk tracks per slot whether it met such an ability ([`free_or_mark`],
//! and `slot::has_legged_free` past a ready cost-free one) and sets the
//! environment flag ([`note`]) when the source can pay `{T}`, so a board with
//! no coupled source pays no second walk; then [`fill`] walks the mana
//! sources once more and pushes each source with a ready `{T}` ability of that
//! shape (mana and `{T}` alone, constant words or one amount counted from the
//! board, [`counted_words`]) into `s.coupled`. A source
//! that also has a ready cost-free mana ability adds that ability's mana to
//! the cells as before, and its entry carries that word: activating the entry
//! takes it out first (one `{T}`, CR 605.3a), so the source is never counted
//! twice. A source whose cost-free side is more than one ready constant word
//! with no cost leg is counted by that side alone. An ability whose cost also
//! discards, sacrifices another permanent or exiles a graveyard card
//! ([`pooled`]) is pushed once the walk's budget claims what that leg takes.

use gx_prog::spell::{Ability, Timing, leg};
use gx_prog::spell_legs;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{class, costs, flex, hand, identity, pay, plain};
use super::legs::Budget;
use super::slot::LifeBudget;
use super::{
    Ctx, GameStore, SkipSlots, StepError, ability_of, chosen_ty, counted_yield, free, has_branch,
    is_flow_op, life_cost, lost_ab, steady_count, try_ready, walk, yield_chosen,
};
use crate::mana::coupled::{INDEPENDENT, REPEAT, bundle_pair, flex_word, half_word};
use crate::mana::{COUPLED_WORDS, Supply};

/// Whether `ab` has the coupled shape: a mana ability with a mana cost,
/// optional `{T}`, and only cost legs modeled by `Supply::coupled`.
#[inline]
pub(in crate::control::activate) fn shaped(ab: &Ability<'_>) -> bool {
    ab.mana
        && ab.cost != [0; 8]
        && if gx_state::mutant::on("coupled-filter-tap-only") {
            ab.tap && ab.costs.is_empty()
        } else {
            ab.costs.iter().all(|l| own_leg(l.kind))
        }
}

/// Whether a coupled ability's cost leg of `kind` takes nothing other sources share.
fn own_leg(kind: u8) -> bool {
    [
        leg::SACRIFICE_SELF,
        leg::REMOVE_COUNTERS_SELF,
        leg::ADD_COUNTERS_SELF,
    ]
    .contains(&kind)
        || (kind == leg::LIFE && !gx_state::mutant::on("coupled-filter-life-ignored"))
        || super::legs::is_per_ab_leg(kind)
}

/// Whether `ab` has the coupled shape but for legs that take an object other
/// sources' legs may take too: a card from the hand, another permanent to
/// sacrifice, a graveyard card (`legs::is_pool_leg`, but tapping another
/// permanent). [`fill`] pushes it once a leg of the walk's budget claims
/// what it takes from what the walk left (CR 118.10, 601.2g, 605.3a).
#[inline]
pub(super) fn pooled(ab: &Ability<'_>) -> bool {
    ab.mana
        && ab.cost != [0; 8]
        && super::legs::has_pool_leg(ab)
        && ab.costs.iter().all(|l| {
            (super::legs::is_pool_leg(l.kind) && l.kind != leg::TAP_UNTAPPED) || own_leg(l.kind)
        })
        && !gx_state::mutant::on("coupled-pool-legs-ignored")
}

/// [`free`], recording in `seen` when `ab` has the coupled shape ([`shaped`])
/// so the caller can [`note`] the slot if its own walk ends without a ready
/// cost-free mana ability.
#[inline]
pub(super) fn free_or_mark(ab: &Ability<'_>, seen: &mut u8) -> bool {
    if free(ab) {
        return true;
    }
    if shaped(ab) || pooled(ab) {
        *seen |= 1 << u8::from(!ab.tap);
    }
    false
}

/// Notes `slot` in the environment when `seen` (its walk met a coupled-shaped
/// mana ability) and `slot` can pay `{T}`: [`fill`] pushes no other
/// ([`ready_unpaid`] ends with the same test), so a board whose coupled
/// sources are tapped or summoning sick keeps the cells-only walk and pays
/// no second one.
#[inline]
pub(super) fn note<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    seen: u8,
) {
    let [lo, hi] = cx.env.coupled_seen;
    // A slot inside the range changes nothing: skip the `{T}` test.
    let inside = lo != 0 && !lo <= slot && slot < hi;
    if seen != 0 && !inside && (seen & 2 != 0 || pay::can_tap(cx, slot)) {
        cx.env.coupled_seen = [lo.max(!slot), hi.max(slot.saturating_add(1))];
    }
}

/// Starts a walk's note: clears the range, returning what it held (a walk
/// inside a walk, through `try_ready`, keeps the outer walk's note).
#[inline]
pub(super) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> [u16; 2] {
    core::mem::take(&mut cx.env.coupled_seen)
}

/// Ends a walk's note: the slots the walk met a coupled ability at (`!lowest`
/// and `highest + 1`; zero when none), restoring what [`begin`] returned.
#[inline]
pub(super) fn end<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prev: [u16; 2],
) -> [u16; 2] {
    core::mem::replace(&mut cx.env.coupled_seen, prev)
}

/// Pushes `seat`'s coupled sources into `s.coupled` (one walk of its mana
/// sources, less `skip` and what `lost` bars). A source with one ready
/// cost-free mana ability of one constant word and no cost leg is pushed
/// with that word to forfeit (the walks merged it into the cells); one with
/// any other ready cost-free side is left to the walk that counted it; one
/// past `mana::COUPLED` entries is left out and counted in `env.mana_approx`.
/// `seen` is what [`end`] returned: slots outside it are not read. A
/// [`pooled`] ability's legs claim from `budget`, after the walk's own legs.
pub(super) fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, S: SkipSlots>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (skip, lost): (S, Option<&super::super::bar::Lost>),
    seen: [u16; 2],
    budget: &mut Budget<'_>,
    s: &mut Supply,
) -> Result<(), StepError> {
    let (lo, hi, sacked) = (!seen[0], seen[1], budget.sacked());
    walk(cx, seat, true, true, |cx, slot, want| {
        // Only a slot `note` was called for can have a coupled ability to push.
        if slot < lo || slot >= hi || skip.skipped(slot) {
            return Ok(true);
        }
        // A permanent a leg of the walk sacrificed cannot sacrifice itself too (CR 118.3).
        let gone = match sacked {
            Some(m) if m.gone.skipped(slot) => Some(m.by(slot).map_or(Ok(0), |t| rep_word(cx, t))?),
            _ => None,
        };
        read_slot(
            cx,
            seat,
            (slot, want, gone),
            (lost, None, false),
            (budget, &mut *s),
        )?;
        Ok(true)
    })
}

fn push_groups<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, lost): (u8, u16, Option<&super::super::bar::Lost>),
    (frees, mut cmask, gone): (u64, u64, Option<u32>),
    (tap, budget, s): (Option<u32>, &mut Budget<'_>, &mut Supply),
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let snow = crate::mana::slot_is_snow(&*cx.d, slot);
    let (chosen, mut free_tap, mut used_tap, mut used_sac, mut spent) =
        (chosen_ty(cx, slot), None, false, false, 0u32);
    while cmask != 0 {
        let i0 = cmask.trailing_zeros() as u8;
        cmask &= cmask - 1;
        let Some(ab0) = ability_of(cx.g, &*cx.d, prog, slot, i0) else {
            continue;
        };
        let src = (chosen, snow);
        let Some((words, taken)) = live_yield(cx, (seat, slot), src, &ab0, (&mut cmask, gone))
        else {
            continue;
        };
        let self_sac = costs::removes_self(&ab0);
        let half = other_half(cx, (seat, slot), (chosen, snow), (&ab0, words), &mut cmask);
        if (ab0.tap && used_tap) || (self_sac && used_sac) {
            continue;
        }
        let fw = if !ab0.tap {
            0
        } else if let Some(w) = *free_tap.get_or_insert(free_word(cx, seat, slot, frees, snow)?) {
            w
        } else {
            continue;
        };
        let Some(fw) = tap_word(tap, (ab0.tap, fw)) else {
            continue;
        };
        let (cap, per) = uses(cx, (seat, slot, lost), (&ab0, self_sac), (budget, spent))?;
        if cap == 0 {
            continue;
        }
        let pays = cost_classes(cx, slot)?;
        if !s
            .coupled
            .push_for((ab0.cost, half), words, ([fw, taken], cap), pays)
        {
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
        (used_tap, used_sac) = (used_tap | ab0.tap, used_sac | self_sac);
        spent = spent.saturating_add(u32::from(cap).saturating_mul(per));
    }
    Ok(())
}

/// How many times `ab` (of `slot`) may be activated, and the counters each
/// use removes: once if it taps or sacrifices its source or is once per turn
/// or ever, else as many as its counters (after `spent`), the life left and
/// what its pool legs claim from `budget` allow. Charges the life it costs.
fn uses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, lost): (u8, u16, Option<&super::super::bar::Lost>),
    (ab, self_sac): (&Ability<'_>, bool),
    (budget, spent): (&mut Budget<'_>, u32),
) -> Result<(u8, u32), StepError> {
    let (ctr_cap, per) = costs::remove_reps(cx, slot, ab, spent);
    let once = ab
        .costs
        .iter()
        .any(|l| [leg::ONCE_PER_TURN, spell_legs::ONCE_EVER].contains(&l.kind));
    let cap = if ab.tap || self_sac || once {
        1
    } else {
        REPEAT
    };
    let cap = if per > 0 {
        cap.min(ctr_cap.min(u16::from(REPEAT - 1)) as u8)
    } else {
        cap
    };
    // Life it costs (CR 118.3, 119.4): as many uses as the life left.
    let (cap, lc) = (life_cap(cx, seat, ab, &mut budget.life, cap), life_cost(ab));
    // What its pool legs take, from what the walk's legs left (CR 118.10).
    let cap = if cap != 0 && pooled(ab) {
        let n = budget.claim_coupled(cx, (seat, slot), (ab, lost), u16::from(cap))?;
        u8::try_from(n).unwrap_or(REPEAT - 1).min(cap)
    } else {
        cap
    };
    budget.life.charge(u32::from(cap).saturating_mul(lc));
    Ok((cap, per))
}

/// Pushes the coupled abilities of `slot` (`want` its mana abilities) into `s`.
/// `tap` is the forfeited word of a tap-pay unit (`mana::coupled::tap_forfeit`):
/// then only an ability that taps its source and has no cost-free word is
/// pushed, carrying that word (one `{T}` is the ability or the tap-pay, CR
/// 702.51a, 702.126a, 605.3a); `None` pushes every ability as [`fill`] does.
/// With `takers`, only the [`takes_shared`] ones are pushed.
fn read_slot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, mut want, gone): (u16, u64, Option<u32>),
    (lost, tap, takers): (Option<&super::super::bar::Lost>, Option<u32>, bool),
    (budget, s): (&mut Budget<'_>, &mut Supply),
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let (mut frees, mut cmask) = (0u64, 0u64);
    let at = plain::face_of(cx.g, &*cx.d, prog, slot);
    let mut past = plain::Past::new();
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some(ab) = past.get(&*cx.d, prog, at, (slot, i, want != 0)) else {
            break;
        };
        if !ab.mana || lost_ab(lost, slot, &ab) {
            continue;
        }
        if free(&ab) {
            frees |= 1u64 << i;
        } else if (if takers {
            takes_shared(&ab)
        } else {
            shaped(&ab) || pooled(&ab)
        }) && ready_unpaid(cx, seat, slot, &ab)
        {
            cmask |= 1u64 << i;
        }
    }
    if cmask != 0 {
        push_groups(
            cx,
            (seat, slot, lost),
            (frees, cmask, gone),
            (tap, budget, s),
        )?;
    }
    Ok(())
}

/// The word an ability forfeits: a tap-pay read (`tap`) keeps the abilities
/// that tap and add no cost-free word, each forfeiting `tap`; any other read
/// keeps them all with their own word.
fn tap_word(tap: Option<u32>, (taps, free): (bool, u32)) -> Option<u32> {
    match tap {
        None => Some(free),
        Some(t) if taps && free == 0 => Some(t),
        Some(_) => None,
    }
}

/// Makes the coupled abilities of `slot` that tap it exclusive with its
/// tap-pay unit (convoke, improvise): `supply` already holds them as entries
/// that forfeit nothing, and each becomes one forfeiting `tap` (CR 702.126a,
/// 605.3a: the source's one `{T}` pays the ability or the spell, never both).
/// `None` when `slot` has no such ability; `Some(false)` when an entry cannot
/// be replaced, which the caller counts as an approximation.
pub(crate) fn tap_exclusive<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    tap: u32,
    supply: &mut Supply,
) -> Result<Option<bool>, StepError> {
    let want = super::super::walk::mana_mask(cx, slot)?;
    let mut mine = Supply::of([0; unit::CELLS]);
    read_slot(
        cx,
        seat,
        (slot, want, None),
        (None, Some(tap), false),
        (&mut Budget::new(0), &mut mine),
    )?;
    if mine.coupled.len == 0 {
        return Ok(None);
    }
    let mut next = *supply;
    let ok = next.coupled.swap_for_tap(&mine.coupled);
    if ok {
        *supply = next;
    }
    Ok(Some(ok))
}

/// Whether `ab` is a [`pooled`] ability whose cost takes a permanent or a
/// graveyard card: what a tap-pay unit (convoke, improvise) or delve may take
/// too (CR 702.51a, 702.126a, 702.66a, 118.10).
fn takes_shared(ab: &Ability<'_>) -> bool {
    pooled(ab)
        && ab
            .costs
            .iter()
            .any(|l| super::legs::is_pool_leg(l.kind) && !super::legs::is_hand_leg(l.kind))
}

/// Takes out of `supply` the coupled entries of `seat`'s sources whose cost
/// takes a permanent or a graveyard card ([`takes_shared`]), before tap-pay
/// units and delve are counted beside them: the walk did not see those, so an
/// entry might take the very creature, artifact or card one of them counts (CR
/// 118.10). An entry not found counts an approximation; the supply only shrinks.
#[cold]
pub(crate) fn drop_takers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    supply: &mut Supply,
) -> Result<(), StepError> {
    if supply.coupled.len == 0 || gx_state::mutant::on("coupled-takers-beside-tap-pay") {
        return Ok(());
    }
    walk(cx, seat, true, true, |cx, slot, want| {
        let mut mine = Supply::of([0; unit::CELLS]);
        let (who, mut budget) = ((slot, want, None), Budget::new(0));
        read_slot(cx, seat, who, (None, None, true), (&mut budget, &mut mine))?;
        if mine.coupled.len != 0 && !supply.coupled.remove_like(&mine.coupled) {
            cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
        }
        Ok(true)
    })
}

/// The classes the abilities of `slot` admit, whose units may pay the cost of
/// its coupled mana ability beside the any-ability ones (CR 106.6): the
/// subtype classes (64 to 127) and the card-type classes (1 to 63), such as
/// "abilities of artifact sources"; 0 with no restricted mana in the program.
fn cost_classes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u128, StepError> {
    if !cx.env.restricted_mana {
        return Ok(0);
    }
    super::super::super::admit::source_mask(cx, slot)
}

/// The `admit` mask of the cost of a mana ability of `slot` (CR 106.6): the
/// classes any source's cost admits, and the subtype classes `slot` admits as an
/// ability ([`cost_classes`]).
pub(crate) fn own_cost_admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<u128, StepError> {
    Ok(crate::mana::coupled::COST_ADMIT | cost_classes(cx, slot)? & !u128::from(u64::MAX))
}

/// The other half of `ab0`'s hybrid symbol (CR 107.4e): a `{T}` source with one
/// compiles to its yields once for each half, so the next group among `cmask`
/// is the same but for one pip of the cost, and is taken out of it. 0 for none.
fn other_half<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    src: (u16, bool),
    (ab0, words): (&Ability<'_>, [u32; COUPLED_WORDS]),
    cmask: &mut u64,
) -> u8 {
    if *cmask == 0 || !ab0.tap || gx_state::mutant::on("coupled-hybrid-first-half-only") {
        return 0;
    }
    let j = cmask.trailing_zeros() as u8;
    let half = match ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, j) {
        Some(ab) if ab.tap && ab.costs == ab0.costs => (half_word(&ab0.cost, &ab.cost), ab),
        _ => return 0,
    };
    if half.0 == 0 {
        return 0;
    }
    let mut rest = *cmask & (*cmask - 1);
    if group_yield(cx, (seat, slot), src, &half.1, &mut rest) != Some(words) {
        return 0;
    }
    *cmask = rest;
    half.0
}

fn group_yield<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    src: (u16, bool),
    ab0: &Ability<'_>,
    cmask: &mut u64,
) -> Option<[u32; COUPLED_WORDS]> {
    let (prog, mut peers, mut scan) = (cx.env.derive.prog, 0u64, *cmask);
    while scan != 0 {
        let j = scan.trailing_zeros() as u8;
        scan &= scan - 1;
        if let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, j)
            && (ab.cost, ab.tap, ab.costs) == (ab0.cost, ab0.tap, ab0.costs)
        {
            (*cmask, peers) = (*cmask & !(1u64 << j), peers | (1u64 << j));
        }
    }
    let first = first_words(cx, (seat, slot), src, ab0, peers != 0)?;
    let all = peers;
    if peers == 0 || gx_state::mutant::on("coupled-filter-first-colour-only") {
        return Some(first);
    }
    let (w0, n) = (first[0], ((first[0] >> 16) & 0xff) as u8);
    let mut ok = first[1] == 0
        && n >= 1
        && !(n > 1 && gx_state::mutant::on("coupled-filter-first-colour-only-n"));
    let (rest, mut ty_mask) = (unit::key_of(w0) & 0xf0ff, 1u8 << unit::ty(unit::key_of(w0)));
    while ok && peers != 0 {
        let j = peers.trailing_zeros() as u8;
        peers &= peers - 1;
        if let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, j) {
            if let Some([w, 0]) = const_words(&ab, src)
                && (unit::key_of(w) & 0xf0ff) == rest
                && ((w >> 16) & 0xff) as u8 == n
            {
                ty_mask |= 1u8 << unit::ty(unit::key_of(w));
            } else {
                ok = false;
            }
        }
    }
    if !ok && let Some(ws) = whole_bundles(cx, slot, src, ab0, all) {
        return Some(ws);
    }
    if !ok {
        cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
    }
    Some(if !ok || ty_mask.count_ones() <= 1 {
        first
    } else {
        [flex_word(rest, ty_mask, n), 0]
    })
}

/// The yield of a source whose peers are whole bundles: every way to choose
/// ([`bundle_word`]) or exactly two ([`bundle_set`]); `None` keeps the first.
fn whole_bundles<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    src: (u16, bool),
    ab0: &Ability<'_>,
    peers: u64,
) -> Option<[u32; COUPLED_WORDS]> {
    if !gx_state::mutant::on("coupled-bundles-first-only")
        && let Some(w) = bundle_word(cx, slot, src, ab0, peers)
    {
        return Some([w, 0]);
    }
    if gx_state::mutant::on("coupled-bundle-pair-first-only") {
        return None;
    }
    bundle_set(cx, slot, src, ab0, peers)
}

/// Most whole bundles one source's peers may offer ([`bundle_word`]).
const BUNDLES: usize = 8;

/// The yield of a source whose peers are every way to make `n` units from
/// a set of types (two of A, one each of A and B, or two of B: CR 106.1,
/// 605.1a, 605.3b): `n` units, each of one type of the set chosen on its own,
/// as one flex word ([`INDEPENDENT`]). `ab0` and the `peers` (ability bits)
/// must be constant, of one key but the type, of one total, all different,
/// and as many as the ways there are to choose, at most [`BUNDLES`]; any
/// other set of bundles is `None` and the caller keeps its first bundle.
fn bundle_word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    src: (u16, bool),
    ab0: &Ability<'_>,
    mut peers: u64,
) -> Option<u32> {
    let prog = cx.env.derive.prog;
    let (mut seen, mut len, mut rest, mut total) =
        ([[0u8; unit::TYPES]; BUNDLES], 0usize, None, 0u8);
    let mut one = |ab: &Ability<'_>| -> Option<()> {
        let v = seen.get_mut(len)?;
        let mut sum = 0u8;
        for w in const_words(ab, src)? {
            let (k, n) = (unit::key_of(w), ((w >> 16) & 0xff) as u8);
            if n == 0 {
                continue;
            }
            if *rest.get_or_insert(k & 0xf0ff) != k & 0xf0ff {
                return None;
            }
            *v.get_mut(usize::from(unit::ty(k)))? = n;
            sum = sum.checked_add(n)?;
        }
        if len > 0 && sum != total {
            return None;
        }
        (total, len) = (sum, len + 1);
        Some(())
    };
    one(ab0)?;
    while peers != 0 {
        let j = peers.trailing_zeros() as u8;
        peers &= peers - 1;
        one(&ability_of(cx.g, &*cx.d, prog, slot, j)?)?;
    }
    let found = seen.get(..len)?;
    let mask = found
        .iter()
        .flat_map(|v| v.iter().enumerate())
        .fold(0u8, |m, (t, &n)| m | u8::from(n > 0) << t);
    let (n, k) = (usize::from(total), mask.count_ones() as usize);
    // C(n + k - 1, n) ways to choose n units among k types.
    let ways = (1..=n).fold(1usize, |c, i| c * (k + i - 1) / i);
    let distinct = found
        .iter()
        .enumerate()
        .all(|(i, a)| found.iter().take(i).all(|b| a != b));
    let rest = rest?;
    (k >= 2 && ways == len && distinct).then(|| flex_word(rest, mask, total) | INDEPENDENT)
}

/// The yield of a source whose peers are exactly two different whole bundles
/// (CR 106.1, 605.1a, 605.3b: one ability per bundle, one chosen): two
/// constant bundles of one key but the type (no restriction class), of up to
/// two types and 15 units a type, as
/// one entry that adds either ([`bundle_pair`]). Any other set is `None` and
/// the caller keeps its first bundle.
fn bundle_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    src: (u16, bool),
    ab0: &Ability<'_>,
    mut peers: u64,
) -> Option<[u32; COUPLED_WORDS]> {
    let prog = cx.env.derive.prog;
    let (mut found, mut len, mut rest) = ([[0u8; unit::TYPES]; 2], 0usize, None);
    let mut one = |ab: &Ability<'_>| -> Option<()> {
        let mut v = [0u8; unit::TYPES];
        for w in const_words(ab, src)? {
            let (k, n) = (unit::key_of(w), ((w >> 16) & 0xff) as u8);
            if n == 0 {
                continue;
            }
            if k & 0x00ff != 0 || n > 15 || *rest.get_or_insert(k & 0xf000) != k & 0xf000 {
                return None;
            }
            *v.get_mut(usize::from(unit::ty(k)))? = n;
        }
        if found.get(..len)?.contains(&v) {
            return Some(());
        }
        *found.get_mut(len)? = v;
        len += 1;
        Some(())
    };
    one(ab0)?;
    while peers != 0 {
        let j = peers.trailing_zeros() as u8;
        peers &= peers - 1;
        one(&ability_of(cx.g, &*cx.d, prog, slot, j)?)?;
    }
    let [a, b] = found;
    (len == 2).then(|| bundle_pair(rest.unwrap_or(0), a, b))
}

/// The words `ab0` adds: constants, else (with no `peers` of the same cost)
/// units of a type each picked on its own, or one amount counted from the board, read as the ability resolves (CR 605.3b,
/// 608.2h); a peer of the same cost keeps today's answer.
fn first_words<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    src: (u16, bool),
    ab0: &Ability<'_>,
    peers: bool,
) -> Option<[u32; COUPLED_WORDS]> {
    match const_words(ab0, src) {
        Some(w) => Some(w),
        // More types than words: one bundle, every unit of it added (CR 106.1, 605.1a).
        None if !peers && let Some(w) = one_bundle(ab0, src) => Some(w),
        // "Add five mana in any combination of colors": units chosen one by one (CR 106.1b).
        None if !peers => match super::each::shape(ab0, src.1) {
            Some(e) => Some([flex_word(e.key, e.mask, e.n) | INDEPENDENT, 0]),
            None => counted_words(cx, seat, slot, ab0, src.1),
        },
        None => None,
    }
}

/// The one word `ab` adds when its one `ADD_MANA` counts permanents or
/// counters (`mana::coupled`'s yield, read as [`counted_yield`]); `None` for
/// any other shape, a branch, a count of none (CR 106.5) or a count the
/// payment can change (CR 605.3b, 608.2h).
#[cold]
#[inline(never)]
pub(in crate::control::activate) fn counted_word<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Option<u32> {
    let ops = ab.effect.ops;
    let mut adds = ops
        .iter()
        .enumerate()
        .filter(|(_, o)| o.is(gx_prog::op::Opcode::AddMana));
    let ((pc, _), None) = (adds.next()?, adds.next()) else {
        return None;
    };
    if has_branch(ops)
        || (!gx_state::mutant::on("coupled-counted-unsteady")
            && (costs::removes_self(ab) || !steady_count(ab)))
    {
        return None;
    }
    let w = counted_yield(cx, ops, ab.effect.consts, seat, Some(slot), pc)?;
    let (k, n) = (unit::key_of(w), ((w >> 16) & 0xff) as u8);
    if n == 0 || usize::from(unit::ty(k)) >= unit::TYPES {
        return None;
    }
    Some(if gx_state::mutant::on("coupled-counted-adds-one") {
        w & 0xffff | 1 << 16
    } else {
        w
    })
}

fn counted_words<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    snow: bool,
) -> Option<[u32; COUPLED_WORDS]> {
    let w = counted_word(cx, seat, slot, ab)?;
    let mut out = [0u32; COUPLED_WORDS];
    *out.first_mut()? = crate::mana::with_snow(w, snow);
    Some(out)
}

/// [`free_word`] over the cost-free mana abilities of `slot` but those of
/// `besides` (ability bits) and those `lost` bars: the one word its `{T}`
/// merged into the cells, 0 for none, `None` for any other shape.
pub(super) fn tap_free_word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, besides): (u16, u64),
    lost: Option<&super::super::bar::Lost>,
) -> Result<Option<u32>, StepError> {
    let prog = cx.env.derive.prog;
    let (mut want, mut frees) = (super::mana_mask(cx, slot)? & !besides, 0u64);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        if ability_of(cx.g, &*cx.d, prog, slot, i)
            .is_some_and(|ab| ab.mana && free(&ab) && !lost_ab(lost, slot, &ab))
        {
            frees |= 1u64 << i;
        }
    }
    let snow = crate::mana::slot_is_snow(&*cx.d, slot);
    free_word(cx, seat, slot, frees, snow)
}

/// What the walks merged into the cells for `slot`'s ready cost-free mana
/// abilities among `frees` (ability bits): `Some(0)` for none, `Some(w)` for
/// one ready ability with no cost leg adding the one constant word `w`, and
/// `None` for any other shape (the walks counted it some other way).
fn free_word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    mut frees: u64,
    snow: bool,
) -> Result<Option<u32>, StepError> {
    let prog = cx.env.derive.prog;
    let mut out = Some(0);
    while frees != 0 {
        let i = frees.trailing_zeros() as u8;
        frees &= frees - 1;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
            break;
        };
        if !ab.tap || !try_ready(cx, seat, slot, &ab, true)? {
            continue;
        }
        if out != Some(0) || !ab.costs.is_empty() {
            return Ok(None);
        }
        out = match const_words(&ab, (chosen_ty(cx, slot), snow)) {
            Some([w, 0]) => Some(w),
            _ => return Ok(None),
        };
    }
    Ok(out)
}

/// The unbranched constant `ADD_MANA` words of `ab` as one whole bundle (a
/// [`bundle_pair`] of it twice): every word of one key but the type, with no
/// restriction class, up to 15 units a type; `None` for any other yield.
fn one_bundle(ab: &Ability<'_>, src: (u16, bool)) -> Option<[u32; COUPLED_WORDS]> {
    if gx_state::mutant::on("coupled-bundle-of-many-skipped") {
        return None;
    }
    let (mut v, mut rest) = ([0u8; unit::TYPES], None);
    for &op in ab.effect.ops {
        if let Some(w) = yield_chosen(op, ab.effect.consts, src) {
            let (k, n) = (unit::key_of(w), ((w >> 16) & 0xff) as u8);
            if n == 0 || k & 0x00ff != 0 || *rest.get_or_insert(k & 0xf000) != k & 0xf000 {
                return None;
            }
            let t = v.get_mut(usize::from(unit::ty(k)))?;
            *t = t.checked_add(n).filter(|&n| n <= 15)?;
        } else if is_flow_op(&op) || op.is(gx_prog::op::Opcode::AddMana) {
            return None;
        }
    }
    Some(bundle_pair(rest?, v, v))
}

/// [`group_yield`] and the word its activation forfeits besides its own. A
/// source a leg of the walk sacrificed (`gone`: that leg's word, 0 unknown)
/// whose yield needs it to sacrifice itself feeds the leg or makes its own
/// mana, never both (CR 118.3): it forfeits the leg's word ([`rep_word`]), and
/// is left out (`None`) when that word is unknown. A leg that had another
/// permanent to sacrifice took that one (`legs::spared`).
fn live_yield<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    src: (u16, bool),
    ab0: &Ability<'_>,
    (cmask, gone): (&mut u64, Option<u32>),
) -> Option<([u32; COUPLED_WORDS], u32)> {
    let ws = group_yield(cx, at, src, ab0, cmask)?;
    match gone {
        _ if gx_state::mutant::on("coupled-sacked-source-adds") => Some((ws, 0)),
        Some(w) if costs::removes_self(ab0) => (w != 0).then_some((ws, w)),
        _ => Some((ws, 0)),
    }
}

/// The one constant word the single mana ability of `taker` that sacrifices
/// another permanent adds (CR 605.1a), which [`live_yield`] forfeits; 0 when
/// it has more such abilities or another yield.
#[cold]
fn rep_word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    taker: u16,
) -> Result<u32, StepError> {
    if gx_state::mutant::on("sacked-coupled-source-skipped") {
        return Ok(0);
    }
    let (prog, mut want) = (
        cx.env.derive.prog,
        super::super::walk::mana_mask(cx, taker)?,
    );
    let src = (
        chosen_ty(cx, taker),
        crate::mana::slot_is_snow(&*cx.d, taker),
    );
    let mut out = None;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, taker, i) else {
            continue;
        };
        if ab.mana
            && ab
                .costs
                .iter()
                .any(|l| [leg::SACRIFICE, leg::SACRIFICE_OTHER].contains(&l.kind))
        {
            let w = match const_words(&ab, src) {
                Some([w, 0]) => w,
                _ => 0,
            };
            out = if out.is_none() { Some(w) } else { Some(0) };
        }
    }
    Ok(out.unwrap_or(0))
}

/// Which mana ability of `slot` sacrifices it (CR 118.3): `Some(1)` for a
/// cost-free one ([`free`]), else `Some(0)` for a coupled one ([`shaped`]),
/// `None` for neither. A leg that sacrifices another permanent takes such a
/// source last (`legs::spared`).
pub(super) fn sacs_itself<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<Option<usize>, StepError> {
    let (prog, mut want) = (cx.env.derive.prog, super::super::walk::mana_mask(cx, slot)?);
    let mut out = None;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        match ability_of(cx.g, &*cx.d, prog, slot, i) {
            Some(ab) if ab.mana && costs::removes_self(&ab) && free(&ab) => return Ok(Some(1)),
            Some(ab) if shaped(&ab) && costs::removes_self(&ab) => out = Some(0),
            _ => {}
        }
    }
    Ok(out)
}

/// Up to [`COUPLED_WORDS`] unbranched constant `ADD_MANA` words of `ab`
/// (merging equal keys), or `None` for branched/non-constant/overflow yields.
fn const_words(ab: &Ability<'_>, src: (u16, bool)) -> Option<[u32; COUPLED_WORDS]> {
    let (mut out, mut len) = ([0u32; COUPLED_WORDS], 0usize);
    for &op in ab.effect.ops {
        if let Some(w) = yield_chosen(op, ab.effect.consts, src) {
            let (k, n) = (unit::key_of(w), ((w >> 16) & 0xff) as u8);
            if n == 0 || usize::from(unit::ty(k)) >= unit::TYPES {
                return None;
            }
            if let Some(s) = out
                .get_mut(..len)
                .and_then(|sl| sl.iter_mut().find(|&&mut c| unit::key_of(c) == k))
            {
                *s = unit::word(k, (((*s >> 16) & 0xff) as u8).checked_add(n)?);
            } else {
                *out.get_mut(len)? = unit::word(k, n);
                len += 1;
            }
        } else if is_flow_op(&op) || op.is(gx_prog::op::Opcode::AddMana) {
            return None;
        }
    }
    (len > 0).then_some(out)
}

/// `try_ready` for a coupled ability less its mana cost, which the supply's
/// search pays (`mana::coupled::pays`): a mana ability with instant timing
/// and no target, ready by class, identity and zone, whose source can pay
/// `{T}` (CR 602.5a, 302.6). Never asks the potential, so a walk inside it
/// does not recur.
fn ready_unpaid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> bool {
    if costs::instant_only(ab)
        || flex::any(ab)
        || !ab.effect.targets.is_empty()
        || ab.effect.timing != Timing::Instant
        || !class::ready(cx, seat, slot, ab.effect.routine)
        || !identity::identity_ok(cx.g, seat, ab.identity)
    {
        return false;
    }
    let r = cx.g.regions();
    let Some(st) = r.slots.get(usize::from(slot)) else {
        return false;
    };
    hand::zone_ok(ab.zone, st.zone, gx_state::zone::battlefield(r.n))
        && (!ab.tap || pay::can_tap(cx, slot))
        && (ab.costs.is_empty() || costs::payable(cx, seat, slot, ab))
}

/// Activation budget for one coupled mana ability of `slot` for `seat`.
pub(super) fn ready_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> u8 {
    if !shaped(ab) || !ready_unpaid(cx, seat, slot, ab) {
        return 0;
    }
    let lim =
        |l: &gx_prog::spell::Leg| [leg::ONCE_PER_TURN, spell_legs::ONCE_EVER].contains(&l.kind);
    let cap = if ab.tap || costs::removes_self(ab) || ab.costs.iter().any(lim) {
        1
    } else {
        REPEAT
    };
    let (ctr, per) = costs::remove_reps(cx, slot, ab, 0);
    let cap = if per > 0 {
        cap.min(ctr.min(u16::from(REPEAT - 1)) as u8)
    } else {
        cap
    };
    life_cap(cx, seat, ab, &mut LifeBudget::new(0), cap)
}

/// `cap` uses of `ab`, fewer when its life cost leaves the seat's `life` short
/// (CR 118.3, 119.4): the uses its remaining life pays.
fn life_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    ab: &Ability<'_>,
    life: &mut LifeBudget,
    cap: u8,
) -> u8 {
    match life_cost(ab) {
        0 => cap,
        lc if life.fits(cx, seat, lc) => {
            cap.min(u8::try_from(life.rem() / lc).unwrap_or(REPEAT - 1))
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests;
