//! `gx-core::control::activate::potential::surely`: whether a payment stands whatever is done with
//! any one source of it, so that no answer of its window can lose it (CR 601.2g, 118.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".

use gx_prog::spell::GENERIC;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::sacrifice::losing::note_all;
use super::super::{Eats, pay, plain};
use super::cells::{PlainLookup, lookup_plain};
use super::{Ctx, GameStore, StepError, walk};
use crate::mana;

/// The place of colourless mana in a total.
const COLOURLESS: u8 = unit::TYPES as u8 - 1;

/// Permanents that could be tapped to help to pay (CR 702.51a), and the pips each may pay.
#[derive(Clone, Copy)]
pub(crate) struct Helps {
    rows: [(u16, u8); Self::HELD],
    n: usize,
}

impl Helps {
    const HELD: usize = 32;
    pub(crate) const NONE: Self = Self {
        rows: [(0, 0); Self::HELD],
        n: 0,
    };

    /// One more. One past those held is counted for nothing, also as a source: `false`.
    pub(crate) fn push(&mut self, slot: u16, pips: u8) -> bool {
        let to = self.rows.get_mut(self.n);
        self.n += usize::from(to.is_some());
        to.map(|to| *to = (slot, pips)).is_some()
    }

    /// Takes the pips the permanent in `slot` may pay.
    fn take(&mut self, slot: u16) -> u8 {
        let mut rows = self.rows.iter_mut().take(self.n);
        rows.find(|r| r.0 == slot)
            .map_or(0, |r| core::mem::take(&mut r.1))
    }
}

/// The unit that `a` and `b` both can stand for: the same, or one that pays generic alone.
fn least(a: u32, b: u32) -> u32 {
    let (k, l) = (unit::key_of(a), unit::key_of(b));
    if k == l {
        return if unit::count(a) < unit::count(b) {
            a
        } else {
            b
        };
    }
    if unit::class(k) != 0 || unit::class(l) != 0 {
        return 0;
    }
    let n = u32::from(unit::count(a).min(unit::count(b)));
    let attr = unit::attr(k) & unit::attr(l) & unit::GENERIC;
    n << 16 | u32::from(unit::key(0, COLOURLESS, attr))
}

/// One unit of what one tapped for `pips` pays: a colour, or generic alone.
fn helping(pips: u8) -> u32 {
    if pips >> GENERIC & 1 == 0 {
        return 0;
    }
    let k = pips.trailing_zeros() as u8;
    1 << 16 | u32::from(unit::key(0, k.min(COLOURLESS), unit::GENERIC))
}

/// The least that any use of the permanent in `slot` gives: of its mana abilities `want`, or tapped to
/// help for `pips`. `None` where it does nothing, or something that is not told.
#[inline]
fn fewest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, mut want): (u8, u16, u64),
    pips: u8,
    memo: &mut plain::Memo,
) -> Option<u32> {
    let (card, face) = plain::face_of(cx.g, &*cx.d, cx.env.derive.prog, slot)?;
    if chars::flags_at(cx.d.view().chars, usize::from(slot)) & chars::ch_flag::LOST_ALL != 0 {
        return None;
    }
    let mut one = (pips != 0).then(|| helping(pips));
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let w = match lookup_plain(cx, seat, (card, face, i), true, memo) {
            PlainLookup::Word(w) => w,
            PlainLookup::Skip => continue,
            _ => return None,
        };
        one = Some(one.map_or(w, |o| least(o, w)));
    }
    one
}

/// Words of mana that differ, held for a cost that takes an object.
const WORDS: usize = 8;

/// Whether the pool, the plain sources of `seat` that `bar` leaves and what `helps` pay `total`, each
/// source counted for the least that any use of it gives, and also what one ability that costs no more
/// than `eats` takes. Then the payment is not lost with any one answer like that. A no says nothing.
#[inline(never)]
pub(crate) fn surely<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: &super::super::Bar,
    mut helps: Helps,
    (total, admit): (&crate::cost::WidePips, u128),
    eats: &Eats,
) -> Result<bool, StepError> {
    if total
        .typed
        .get(usize::from(COLOURLESS))
        .is_none_or(|&n| n != 0)
    {
        return Ok(false);
    }
    cx.pull(ViewId::SbaCand)?;
    let pool = mana::pool(cx.g, seat);
    let fee = eats.fee;
    if fee != 0
        && pool
            .iter()
            .any(|&c| unit::count(c) != 0 && unit::class(unit::key_of(c)) != 0)
    {
        return Ok(false);
    }
    let mut s = mana::Supply::of(pool);
    let (mut words, mut n) = ([0u32; WORDS], 0usize);
    let mut add = |s: &mut mana::Supply, w: u32| {
        mana::merge(&mut s.cells, w);
        if eats.objs != 0 && !words.iter().take(n).any(|&x| x == w) {
            if let Some(to) = words.get_mut(n) {
                *to = w;
            }
            n += 1;
        }
    };
    let need = total
        .typed
        .iter()
        .fold(total.generic, |n, &t| n + u16::from(t));
    let (plain, mut paid) = (fee == 0 && eats.objs == 0, false);
    let mut memo = plain::Memo::new();
    walk(cx, seat, true, true, |cx, slot, want| {
        let pips = helps.take(slot);
        if bar.bars_plain(slot) || !pay::can_tap(cx, slot) {
            return Ok(true);
        }
        let one = fewest(cx, (seat, slot, want), pips, &mut memo);
        if let Some(w) = one.filter(|&w| fee == 0 || unit::class(unit::key_of(w)) == 0) {
            let snow = pips == 0 && mana::slot_is_snow(&*cx.d, slot);
            add(&mut s, mana::with_snow(w, snow));
            paid = plain && s.units() >= u32::from(need) && mana::pays(&s, total, admit);
        }
        Ok(!paid)
    })?;
    if paid {
        return Ok(true);
    }
    for &(_, pips) in helps.rows.iter().take(helps.n).filter(|r| r.1 != 0) {
        add(&mut s, helping(pips));
    }
    let words = words.get(..n);
    if eats.objs != 0 && words.is_none() {
        return Ok(false);
    }
    let how = (total, admit, fee);
    if !stands(&s, &pool, how) {
        return Ok(false);
    }
    // Engine point (wrong): no object an ability takes is one that is counted here.
    if gx_state::mutant::on("pay-window-object-is-no-source") {
        return Ok(true);
    }
    // Any object an ability takes may be one that is counted here.
    Ok(words.unwrap_or(&[]).iter().all(|&w| {
        let mut rest = s;
        let of = |c: &&mut u32| unit::key_of(**c) == unit::key_of(w) && unit::count(**c) != 0;
        if let Some(c) = rest.cells.iter_mut().find(of) {
            less(c, unit::count(w));
        }
        stands(&rest, &pool, how)
    }))
}

/// Whether a window that nothing is kept for surely lists two answers or more, whatever the judge says:
/// sources with one plain ability and no other use, whose mana can only help, and, where `generic` mana
/// is due, the choice of who helps, if one of `helps` is no source.
#[inline(never)]
pub(crate) fn two_stay<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mut helps: Helps,
    generic: bool,
) -> Result<bool, StepError> {
    let (mut memo, mut others, mut n) = (plain::Memo::new(), Eats::default(), 0u8);
    walk(cx, seat, true, true, |cx, slot, want| {
        let prog = cx.env.derive.prog;
        let lone = want.is_power_of_two() && helps.take(slot) == 0;
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        let flags = chars::flags_at(cx.d.view().chars, usize::from(slot));
        let i = want.trailing_zeros() as u8;
        if let Some((card, face)) = at.filter(|_| lone && flags & chars::ch_flag::LOST_ALL == 0)
            && pay::can_tap(cx, slot)
            && let PlainLookup::Word(_) = lookup_plain(cx, seat, (card, face, i), true, &mut memo)
        {
            n = (n + 1).min(2);
        } else {
            note_all(cx, slot, want, &mut others);
        }
        Ok(others.objs == 0)
    })?;
    let mut left = helps.rows.iter().take(helps.n);
    let help = generic && left.any(|r| r.1 >> GENERIC & 1 != 0);
    Ok(n + u8::from(help) >= 2 && others.objs == 0)
}

/// Takes `n` units out of the cell `c`, which has them.
fn less(c: &mut u32, n: u16) {
    *c = c.saturating_sub(u32::from(n) << 16);
    if unit::count(*c) == 0 {
        *c = 0;
    }
}

/// Whether `s`, `pool` among it, pays `total` once an ability that costs up to `fee` generic mana is
/// activated.
fn stands(
    s: &mana::Supply,
    pool: &[u32; unit::CELLS],
    (total, admit, fee): (&crate::cost::WidePips, u128, u8),
) -> bool {
    let have = pool
        .iter()
        .fold(0u16, |n, &c| n.saturating_add(unit::count(c)));
    if have < fee.into() || fee == 0 {
        let all = crate::cost::WidePips {
            generic: total.generic.saturating_add(fee.into()),
            ..*total
        };
        if !mana::pays(s, &all, admit) {
            return false;
        }
    }
    // A pool that pays the fee does, before anything else is tapped (CR 602.2b).
    let n = have.min(fee.into());
    n == 0
        || (0..pool.len()).any(|i| {
            let mut rest = *s;
            let left = pool.get(i).is_some_and(|&c| unit::count(c) >= n);
            if let Some(c) = rest.cells.get_mut(i).filter(|_| left) {
                less(c, n);
            }
            left && mana::pays(&rest, total, admit)
        })
}
