//! `gx-core::control::activate::costs::lost`: the mana sources an activation
//! cannot use, and which of them a reader acts on (CR 602.2b, 601.2h).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md),
//! "Mana potential".
//!
//! Two kinds of source are lost to an activation: one a chosen cost leg needs
//! as a candidate, which a mana ability that takes it away as its cost would
//! take with it (CR 602.2b), and one a tap leg needs, whose `{T}` would leave
//! the leg short (CR 601.2h, 702.122a). [`lost`] answers with the two sets
//! back to back, and a reader acts on a bit only through
//! [`bar::lost_bars`](super::super::bar::lost_bars), which reads the first set
//! for a mana ability that takes its source away and the second for one with
//! `{T}`. A source with no mana ability of the matching kind is therefore
//! barred in nothing anyone looks at, so [`barrable`] collects the sources that
//! have one, once per listing, and [`lost_with`] asks the payment test of those
//! alone.

use gx_prog::spell::{Ability, leg};
use gx_prog::spell_legs;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::derive::Buffer;

use super::super::super::{Ctx, GameStore, StepError};
use super::super::bar::{self, Lost};
use super::super::potential::has_tap_pool;
use super::super::walk::decode_overflow_slot;
use super::super::{SLOT_WORDS, bits, plain, try_controlled};
use super::{
    Outer, Who, each_unordered, needs_candidates, needs_self, payable_without, removes_self, spent,
    tap,
};

mod spare;

/// The mana sources of `seat` whose bit of a [`Lost`] set some reader acts on:
/// those with a mana ability that takes it away (the first set) and those with
/// one that has `{T}` (the second). Every mana ability the slot's mask names is
/// decoded, tapped or not: whether a source is barred may not depend on its
/// tapped state, which is `ready`'s test alone (CR 602.5a), and a slot's
/// [`act_sets::masks`] names those of a tapped permanent too — `mana_mask` does
/// not.
fn barrable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    memo: Option<&plain::Memo>,
) -> Result<Lost, StepError> {
    let mut out = [0u32; 2 * SLOT_WORDS];
    let sources = try_controlled(cx, seat, true)?;
    let prog = cx.env.derive.prog;
    for slot in bits(&sources) {
        let v = cx.d.view();
        let m1 = act_sets::masks(&v, usize::from(slot))[1];
        let mut want = if m1 != act_sets::OVERFLOW {
            u64::from(m1)
        } else {
            decode_overflow_slot(cx, slot, true, false)
        };
        let mut halves = [false; 2];
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        let (card, face) = at.unwrap_or((0, u8::MAX));
        let lost_all = gx_view::chars::flags_at(cx.d.view().chars, usize::from(slot))
            & gx_view::chars::ch_flag::LOST_ALL
            != 0;
        let mut past = plain::Past::new();
        while want != 0 && !(halves[0] && halves[1]) {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            if !lost_all
                && at.is_some()
                && memo.is_some_and(|m| m.get(plain::key(card, face, i)).is_some())
            {
                halves[1] = true;
                continue;
            }
            let Some(ab) = past.get(&*cx.d, prog, at, (slot, i, want != 0)) else {
                break;
            };
            let [sacs, taps] = bar::lost_halves(&ab);
            halves = [halves[0] | sacs, halves[1] | taps];
        }
        for (half, &on) in halves.iter().enumerate() {
            if on && let Some(w) = out.get_mut(half * SLOT_WORDS + usize::from(slot) / 32) {
                *w |= 1 << (slot % 32);
            }
        }
    }
    Ok(out)
}

/// The mana sources `ab` cannot use: its own source when it removes it as
/// "this", and the mana sources that `ab`'s chosen and tap legs need as
/// candidates. A source in the first set, once a mana ability paid for `ab`'s
/// activation has taken it away, leaves a chosen leg short; one in the second,
/// once tapped by its `{T}`, leaves a tap leg short (CR 602.2b, 601.2h). `None`
/// when there are none, which is every ability with no chosen or tap leg.
///
/// `among` carries [`barrable`] across one listing: only the sources it holds
/// can be barred in a bit a reader acts on, so the payment test is asked of
/// those alone, and an answer holding no such bit is `None` rather than an
/// all-zero set.
///
/// # Why leaving the other bits out is exact
///
/// Every reader of a [`Lost`] set tests a bit through
/// [`bar::lost_bars`](super::super::bar::lost_bars): the first set for a mana
/// ability that sacrifices its source only (CR 602.2b), the second for one with
/// `{T}` only (CR 601.2h). A source with neither ability has a bit that changes
/// no answer any reader computes, so [`barrable`] drops exactly those.
///
/// In `afford::pays_with_admit`, when the old set held only such bits and
/// nothing was reserved, the old path built
/// `try_potential_into_without(([None, None], lost))`, which is the walk the
/// listing had already cached in its `pot` — no `lost_ab` is true for any
/// ability, so it is `try_potential_into`'s walk — and answered `mana::pays` of
/// that supply. The new path answers `af.exact || mana::pays(pot, ...)` over the
/// same supply, and with `af.exact` the SP4 prefilter above it has already
/// returned `true` whenever `pays` is true, so both answer alike.
/// `env.mana_approx` counts fewer of those re-walks: it is a report counter, not
/// store state, and no hash or decision reads it.
pub(in super::super) fn lost_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
    among: &mut Option<Lost>,
    memo: Option<&plain::Memo>,
) -> Result<Option<Lost>, StepError> {
    let mine = needs_self(ab);
    if !mine && !ab.costs.iter().any(|l| needs_candidates(l.kind)) {
        return Ok(None);
    }
    let mut out = [0u32; 2 * SLOT_WORDS];
    let mut any = false;
    // An activation that removes its own source as "this", or takes counters from it,
    // cannot pay with that source's own mana ability that would take it away (CR
    // 601.2h, 701.21a, 118.3).
    if mine && let Some(w) = out.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
        any = true;
    }
    if !ab.costs.iter().any(|l| needs_candidates(l.kind)) {
        return Ok(any.then_some(out));
    }
    let among = match among {
        Some(among) => *among,
        None => {
            let set = barrable(cx, seat, memo)?;
            *among = Some(set);
            set
        }
    };
    let tap_leg = ab.costs.iter().any(|l| tap::taps(l.kind));
    // The sources to decide: `among` was built from `try_controlled(cx, seat, true)`
    // on this same board, so every bit in `sacrificed` and `tapped` is already owned.
    let (sacrificed, tapped) = among.split_at(SLOT_WORDS);
    let taps = if tap_leg { u32::MAX } else { 0 };
    let to_ask = sacrificed
        .iter()
        .zip(tapped)
        .fold(0, |all, (&s, &t)| all | (s | t & taps));
    if to_ask != 0 {
        any |= mark(cx, (seat, slot), ab, (&among, taps), &mut out);
    }
    if tap_leg && tap_total(ab) > 1 {
        any |= reserve(cx, (seat, slot), ab, tapped, &mut out)?;
    }
    if tap_leg && has_tap_pool(cx, seat)? {
        any |= mark_tap_helpers(cx, (seat, slot), ab, &mut out)?;
    }
    Ok(any.then_some(out))
}

/// The leg of `ab` whose candidates the mana must leave on the battlefield,
/// when it is `ab`'s only leg that needs candidates: one that sacrifices, returns
/// or exiles permanents, or puts counters on one or removes them from one
/// (CR 601.2h: it is paid after the mana, CR 118.3). A sacrifice whose power, toughness
/// or mana value the effect reads ([`super::power_x::records`]) is one too. `afford::kept`
/// keeps a set of its candidates out of the potential; `None` for every other ability.
pub(in super::super) fn kept_leg<'a>(ab: &'a Ability<'_>) -> Option<&'a gx_prog::spell::Leg> {
    let mut legs = ab.costs.iter().filter(|l| needs_candidates(l.kind));
    let l = legs.next()?;
    let kept = matches!(
        l.kind,
        leg::SACRIFICE
            | leg::SACRIFICE_OTHER
            | leg::MOVE
            | leg::MOVE_EXILE
            | spell_legs::BLIGHT
            | spell_legs::REMOVE_COUNTERS_FROM
    ) || (super::power_x::records(l.kind).is_some()
        // Engine point (CR 118.3): wrong, what such a sacrifice takes is counted as mana too.
        && !gx_state::mutant::on("act-read-sacrifice-unreserved"));
    (kept && legs.next().is_none()).then_some(l)
}

/// How many permanents `ab`'s [`leg::TAP_UNTAPPED`] legs take together.
fn tap_total(ab: &Ability<'_>) -> u32 {
    ab.costs
        .iter()
        .filter(|l| l.kind == leg::TAP_UNTAPPED)
        .map(|l| u32::from(l.n))
        .sum()
}

/// Marks in the tapped half of `out` the `{T}` mana sources `ab`'s tap legs must
/// keep (CR 601.2g), lowest slots first: [`payable_without`] asks of one at a time.
#[cold]
#[inline(never)]
fn reserve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    tapped: &[u32],
    out: &mut Lost,
) -> Result<bool, StepError> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let who: Who = (
        seat,
        slot,
        removes_self(ab),
        ab.tap.then_some(Outer::gone(slot)),
        None,
    );
    // Paying `m` units taps at most `m` permanents: `m` spare candidates keep none.
    let (taking, m) = (
        tap_total(ab),
        ab.cost.iter().map(|&p| u32::from(p)).sum::<u32>(),
    );
    let (mut cands, mut seen) = ([0u32; SLOT_WORDS], 0u32);
    for l in ab.costs.iter().filter(|l| l.kind == leg::TAP_UNTAPPED) {
        each_unordered(cx, l, who, |c| {
            if let Some(w) = cands.get_mut(usize::from(c) / 32)
                && *w >> (c % 32) & 1 == 0
            {
                *w |= 1 << (c % 32);
                seen += 1;
            }
            seen < taking.saturating_add(m)
        });
    }
    if seen >= taking.saturating_add(m) {
        return Ok(false);
    }
    let kept = out.split_at_mut(SLOT_WORDS).1;
    let has = |set: &[u32], c: u16| {
        set.get(usize::from(c) / 32)
            .is_some_and(|w| w >> (c % 32) & 1 != 0)
    };
    let free = bits(&cands).filter(|&c| !has(tapped, c) || has(kept, c));
    let mut need = taking.saturating_sub(free.count() as u32);
    let mut any = false;
    for c in bits(&cands) {
        if need == 0 {
            break;
        }
        if !has(tapped, c) || has(kept, c) {
            continue;
        }
        need -= 1;
        any = true;
        if let Some(w) = kept.get_mut(usize::from(c) / 32) {
            *w |= 1 << (c % 32);
        }
    }
    Ok(any)
}

/// Marks in `out` the mana sources `ab` cannot spare: of `sources`, those of
/// the first half of `among`, and of the second half those under the mask
/// `taps`. Whether any was marked. Two or more are decided together
/// ([`spare::short`]) where that is exact.
#[inline(never)]
fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    (among, taps): (&Lost, u32),
    out: &mut Lost,
) -> bool {
    let mut asked = *among;
    if taps == 0 {
        let (_, tapped) = asked.split_at_mut(SLOT_WORDS);
        tapped.fill(0);
    }
    let short = if asked.iter().map(|w| w.count_ones()).sum::<u32>() > 1 {
        spare::short(cx, (seat, slot), ab)
    } else {
        None
    };
    let mut any = false;
    for (at, (&a, o)) in asked
        .iter()
        .zip(out)
        .enumerate()
        .filter(|(_, (a, _))| **a != 0)
    {
        let lost = match &short {
            Some(short) => a & short.get(at).copied().unwrap_or(0),
            None => each_asked(cx, (seat, slot), ab, (at / SLOT_WORDS, at % SLOT_WORDS), a),
        };
        *o |= lost;
        any |= lost != 0;
    }
    any
}

/// The sources among the bits `asked` of word `i` without which `ab` is no
/// longer payable, each by a payment test of its own ([`payable_without`]):
/// gone for half 0, tapped for half 1.
fn each_asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    (half, i): (usize, usize),
    asked: u32,
) -> u32 {
    let (mut lost, mut left) = (0, asked);
    while left != 0 {
        let s = Some((i * 32) as u16 + left.trailing_zeros() as u16);
        let without = if half == 0 {
            (s.map(Outer::gone), None)
        } else {
            (None, s)
        };
        if !payable_without(cx, seat, slot, ab, without, 0) {
            lost |= left.isolate_lowest_one();
        }
        left &= left - 1;
    }
    lost
}

/// Marks non-mana permanents needed by `ab`'s tap legs in half 1 of `out` when
/// `seat` controls a `leg::TAP_UNTAPPED` mana source (CR 601.2h, 118.10).
#[cold]
fn mark_tap_helpers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    out: &mut Lost,
) -> Result<bool, StepError> {
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let who: Who = (
        seat,
        slot,
        spent(cx, (seat, slot), ab),
        ab.tap.then_some(Outer::gone(slot)),
        None,
    );
    let mut cands = [0u32; SLOT_WORDS];
    for l in ab.costs.iter().filter(|l| tap::taps(l.kind)) {
        each_unordered(cx, l, who, |c| {
            if !bar::lost_bit(out, 1, c)
                && let Some(w) = cands.get_mut(usize::from(c) / 32)
            {
                *w |= 1 << (c % 32);
            }
            true
        });
    }
    let mut any = false;
    for c in bits(&cands) {
        if !payable_without(cx, seat, slot, ab, (None, Some(c)), 0)
            && let Some(w) = out.get_mut(SLOT_WORDS + usize::from(c) / 32)
        {
            *w |= 1 << (c % 32);
            any = true;
        }
    }
    Ok(any)
}

/// [`lost_with`] with nothing cached: the whole answer, as
/// `bar::try_frame_bar` asks it once per frame.
pub(in super::super) fn lost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Result<Option<Lost>, StepError> {
    lost_with(cx, seat, slot, ab, &mut None, None)
}
