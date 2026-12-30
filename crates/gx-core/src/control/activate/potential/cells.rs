//! `gx-core::control::activate::potential::cells`: the cells-only potential
//! walk for programs with no flexible mana source (CR 601.2g, 605.3a, 106.1):
//! moved out of `potential.rs` so that file keeps room under the line cap.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::op::Opcode;
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::{Buffer, Program};

use super::super::{pay, plain};
use super::alts;
use super::slot::source_with_want_memo;
use super::{
    Budget, Ctx, GameStore, Left, StepError, chosen_ty, has_legged_free, is_flow_op, merge_all,
    source_with_want, try_ready, walk, yield_of,
};
use crate::mana;

/// Fast cells-only potential for programs without flexible mana sources: fills
/// `cells` without zeroing a [`mana::Supply`], returning `Ok(false)` if the program
/// has flexible sources or a ready legged mana source is encountered (in which
/// case the caller falls back to [`super::try_potential_into`]).
#[inline]
pub(crate) fn potential_cells_only<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cells: &mut [u32; unit::CELLS],
    memo: Option<&mut plain::Memo>,
) -> Result<bool, StepError> {
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    let prog = cx.env.derive.prog;
    let trig_ok = !prog.has_mana_trigger()
        || gx_view::derive::fresh_or_answered(&*cx.d, gx_view::derive::ViewId::TrigIndex);
    if gx_view::act_sets::walked(&cx.d.view(), usize::from(seat), true).mask() == 0 {
        *cells = mana::pool(cx.g, seat);
        return Ok(trig_ok);
    }
    let key = trig_ok.then(|| super::cache::key_of(cx, seat)).flatten();
    if let Some(k) = key
        && let Some(hit) = super::cache::try_load_cells(cx, seat, k, cells)
    {
        return Ok(hit);
    }
    *cells = mana::pool(cx.g, seat);
    // CR 106.12a: a "tapped for mana" trigger or flexible source needs the full
    // walk whenever at least one mana source is live; when tapped out, the pool
    // alone is already exact.
    if prog.features().flex_mana || prog.has_mana_trigger() {
        let ok = trig_ok && !super::super::walk::any_live_mana(cx, seat);
        if ok && let Some(k) = key {
            super::cache::store_cells(cx, seat, k, cells);
        }
        return Ok(ok);
    }
    // A mana ability with a mana cost is no cell (CR 605.1a): the full walk reads it.
    let outer = core::mem::take(&mut cx.env.cond_read);
    let out = core::mem::replace(&mut cx.env.left_out, Left::NONE);
    let note = super::coupled::begin(cx);
    let ok = potential_cells_only_nonempty(cx, seat, cells, memo);
    let seen = super::coupled::end(cx, note);
    let read = cx.env.cond_read;
    cx.env.cond_read |= outer;
    // Nor does a cell say that a source was left out: the full walk notes it.
    let left = core::mem::replace(&mut cx.env.left_out, out);
    let res = ok? && seen == [0; 2] && left == Left::NONE;
    if res
        && !read
        && let Some(k) = key
    {
        super::cache::store_cells(cx, seat, k, cells);
    }
    Ok(res)
}

/// Static plain-mana classification for precomputation (`FlatBook`): `None` if
/// not plain (ignoring `ab.identity`), `Some(u32::MAX)` if plain without a
/// single constant word, else `Some(w)`.
pub fn plain_ability_word(ab: &Ability<'_>, gated: bool) -> Option<u32> {
    if gated
        || ab.priced() & gx_prog::spell::priced::OPEN != 0
        || !ab.mana
        || !ab.tap
        || ab.cost != [0; 8]
        || !ab.costs.is_empty()
        || ab.zone != 0
        || ab.effect.timing != gx_prog::spell::Timing::Instant
        || !ab.effect.targets.is_empty()
    {
        return None;
    }
    Some(single_const_word(ab).unwrap_or(plain::NO_WORD))
}

fn single_const_word(ab: &Ability<'_>) -> Option<u32> {
    let mut found = None;
    for op in ab.effect.ops {
        if is_flow_op(op) {
            return None;
        }
        if op.is(Opcode::AddMana) {
            if found.is_some() {
                return None;
            }
            found = Some(*op);
        }
    }
    let w = yield_of(found?, ab.effect.consts)?;
    (mana::resolved(w, None) == Some(w) && w != plain::NO_WORD).then_some(w)
}

/// The one word a plain ability (`plain::is_plain`) adds whatever its source
/// chose: no flow op, one `ADD_MANA` op, a constant word that is not of the
/// chosen type. For such an ability [`merge_all`] is `mana::merge` of that
/// word for every `chosen`: `classify_op` reads it as `Add(w)` (`resolved`
/// keeps a word not of the chosen type) and every other op as `Other`.
pub(in crate::control::activate) fn plain_word(
    prog: &dyn Program,
    ab: &Ability<'_>,
) -> Option<u32> {
    plain::is_plain(prog, ab)
        .then(|| single_const_word(ab))
        .flatten()
}

pub(in crate::control::activate) enum PlainLookup {
    Word(u32),
    Skip,
    Fallback,
    Miss,
}

#[inline(always)]
pub(in crate::control::activate) fn lookup_plain<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (card, face, i): (u16, u8, u8),
    pre_ok: bool,
    memo: &mut plain::Memo,
) -> PlainLookup {
    if !pre_ok {
        return PlainLookup::Miss;
    }
    let key = plain::key(card, face, i);
    if let Some(w) = memo.get_word(key) {
        return PlainLookup::Word(w);
    }
    if let Some(pre) = cx.env.derive.prog.plain_mana_word(card, face, i) {
        return match pre {
            Some((_, id)) if id != 0 && !super::super::identity::identity_ok(cx.g, seat, id) => {
                PlainLookup::Skip
            }
            Some((w, id)) if w != plain::NO_WORD => {
                if id == 0 {
                    memo.note(key, w);
                }
                PlainLookup::Word(w)
            }
            _ => PlainLookup::Fallback,
        };
    }
    PlainLookup::Miss
}

/// Whether the pool and the plain sources of `seat` that `bar` leaves, each tapped for its first
/// plain ability, pay `total` (CR 601.2g). It stops at the first source that is enough; a no says
/// nothing.
#[inline(never)]
pub(crate) fn plain_covers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    bar: &super::super::Bar,
    (total, admit): (&crate::cost::WidePips, u128),
) -> Result<bool, StepError> {
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    let mut s = mana::Supply::of(mana::pool(cx.g, seat));
    let need = total
        .typed
        .iter()
        .fold(total.generic, |n, &t| n + u16::from(t));
    let (mut have, mut memo, mut paid) = (s.units(), plain::Memo::new(), false);
    walk(cx, seat, true, true, |cx, slot, mut want| {
        if bar.bars_plain(slot) || !super::super::pay::can_tap(cx, slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        let Some((card, face)) = plain::face_of(cx.g, &*cx.d, prog, slot) else {
            return Ok(true);
        };
        let flags = chars::flags_at(cx.d.view().chars, usize::from(slot));
        while want != 0 && flags & chars::ch_flag::LOST_ALL == 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            if let PlainLookup::Word(w) = lookup_plain(cx, seat, (card, face, i), true, &mut memo) {
                let snow = mana::slot_is_snow(&*cx.d, slot);
                mana::merge(&mut s.cells, mana::with_snow(w, snow));
                have += u32::from(unit::count(w));
                paid = have >= u32::from(need) && mana::pays(&s, total, admit);
                break;
            }
        }
        Ok(!paid)
    })?;
    Ok(paid)
}

#[inline(never)]
fn potential_cells_only_nonempty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cells: &mut [u32; unit::CELLS],
    memo: Option<&mut plain::Memo>,
) -> Result<bool, StepError> {
    let mut ok = true;
    let mut local = None;
    let memo = match memo {
        Some(m) => m,
        None => local.insert(plain::Memo::new()),
    };
    // The masked walk hands each source its `mana_mask` (`walk::live_word`
    // reads the same view and status), and skips a source with none.
    walk(cx, seat, true, true, |cx, slot, mut want| {
        let (prog, mut saw) = (cx.env.derive.prog, 0u8);
        // `ability_of` is `face_of` then `ability_at`; the face is read once.
        let (at, flags, st) = plain::bf_slot_info(cx.g, &*cx.d, prog, slot);
        let (card, face) = at.unwrap_or((0, u8::MAX));
        let pre_ok = at.is_some() && flags & chars::ch_flag::LOST_ALL == 0;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let w = match lookup_plain(cx, seat, (card, face, i), pre_ok, memo) {
                PlainLookup::Word(w) => w,
                PlainLookup::Skip => continue,
                lookup => {
                    let Some((ab, own)) = plain::ability_in(cx, at, slot, i) else {
                        break;
                    };
                    let w = matches!(lookup, PlainLookup::Miss)
                        .then(|| plain_word(prog, &ab).filter(|_| own))
                        .flatten();
                    let Some(w) = w else {
                        if !super::coupled::free_or_mark(&ab, &mut saw)
                            || !try_ready(cx, seat, slot, &ab, true)?
                        {
                            continue;
                        }
                        super::coupled::note(cx, slot, saw);
                        if super::each::fixed(cx, slot, want, &ab) {
                            let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
                            merge_all(cx, cells, &ab, seat, Some(slot), src);
                            return Ok(true);
                        }
                        ok = false;
                        return Ok(false);
                    };
                    memo.note(plain::key(card, face, i), w);
                    w
                }
            };
            // A plain ability, decoded now or before: `free`, ready is `{T}`
            // (see `plain`), no cost leg, and `merge_all` merges its one word.
            if !pay::can_tap_status(cx, slot, st) {
                continue;
            }
            super::coupled::note(cx, slot, saw);
            if want == 0 || !has_legged_free(cx, slot, want) {
                mana::merge(cells, mana::with_snow(w, mana::slot_is_snow(&*cx.d, slot)));
                return Ok(true);
            }
            ok = false;
            return Ok(false);
        }
        super::coupled::note(cx, slot, saw);
        Ok(true)
    })?;
    Ok(ok)
}

/// One source of the full walk in a program with flexible sources: `source`,
/// with the plain-source memo (`plain::Memo`, [`plain_word`]) for a slot with
/// one mana ability worth decoding. `want` is the slot's `mana_mask`, not zero
/// (the masked walk skips a slot with none, to which `source` adds nothing).
///
/// Exact: `slot::scan_source` visits only the abilities in `mana_mask`; with
/// none it returns `None` and `source` adds nothing, and with one, `i`, it
/// decodes that ability alone. A granted one (CR 605.1a) names no printed
/// ability, so it goes to `source`, which reads it through `ability_at`. For
/// a plain ability it is `free` and a mana ability, `lost_ab` reads only the
/// `{T}` half of `lost` (`lost_halves` is `[false, true]`), and `try_ready`
/// (paying) is `can_tap` on a walked slot (see `plain`); if that passes, `n`
/// is 1, so `source_tracked` merges it with `merge_all`, which is
/// `mana::merge` of its one word, else nothing. `chosen_ty` and the face read
/// only. Any other slot or ability goes to `source` unchanged.
#[inline(always)]
fn lookup_multi<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, card, face, want): (u8, u16, u8, u64),
    memo: &plain::Memo,
) -> Option<(u32, u8)> {
    if want < 128
        && let Some(m) = memo.get_multi(plain::multi_key(card, face, want as u8))
    {
        return Some(m);
    }
    if want < 256 {
        let sid = super::super::identity::seat_identity(cx.g, seat);
        return cx
            .env
            .derive
            .prog
            .plain_mana_multi(card, face, want as u8, sid)
            .flatten();
    }
    None
}

pub(super) fn flex_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, want): (u8, u16, u64),
    lost: Option<&super::super::bar::Lost>,
    budget: &mut Budget<'_>,
    s: &mut mana::Supply,
    memo: &mut plain::Memo,
) -> Result<(), StepError> {
    let n = want.count_ones();
    if n == 0 || n > 6 {
        return source_with_want(cx, seat, slot, want, lost, budget, s);
    }
    let prog = cx.env.derive.prog;
    // A face-down permanent or one that lost all abilities has granted ones only.
    if chars::flags_at(cx.d.view().chars, usize::from(slot)) & chars::ch_flag::LOST_ALL != 0 {
        return source_with_want(cx, seat, slot, want, lost, budget, s);
    }
    let Some((card, face)) = plain::face_of(cx.g, &*cx.d, prog, slot) else {
        return source_with_want(cx, seat, slot, want, lost, budget, s);
    };
    if n == 1 {
        let i = want.trailing_zeros() as u8;
        let w = match lookup_plain(cx, seat, (card, face, i), true, memo) {
            PlainLookup::Word(w) => w,
            PlainLookup::Skip => return Ok(()),
            lookup => {
                let w = matches!(lookup, PlainLookup::Miss)
                    .then(|| {
                        prog.ability(card, face, i)
                            .and_then(|ab| plain_word(prog, &ab))
                    })
                    .flatten();
                let Some(w) = w else {
                    return source_with_want_memo(
                        cx,
                        (seat, slot),
                        (want, Some((card, face))),
                        lost,
                        budget,
                        s,
                        None,
                    );
                };
                memo.note(plain::key(card, face, i), w);
                w
            }
        };
        if !lost.is_some_and(|l| super::super::bar::lost_bit(l, 1, slot)) && pay::can_tap(cx, slot)
        {
            mana::merge(
                &mut s.cells,
                mana::with_snow(w, mana::slot_is_snow(&*cx.d, slot)),
            );
        }
        return Ok(());
    }
    // 2..=6 plain single-unit same-restriction `{T}` abilities: hit memo or precomputed table.
    if let Some((w0, mask)) = lookup_multi(cx, (seat, card, face, want), memo) {
        if mask == 0
            || lost.is_some_and(|l| super::super::bar::lost_bit(l, 1, slot))
            || !pay::can_tap(cx, slot)
        {
            return Ok(());
        }
        let w0 = mana::with_snow(w0, mana::slot_is_snow(&*cx.d, slot));
        if mask.count_ones() == 1 {
            mana::merge(&mut s.cells, w0);
        } else {
            let key = unit::key_of(w0) & alts::REST;
            if !s.flex.push_buckets(&[(key, mask)]) {
                cx.env.mana_approx = cx.env.mana_approx.saturating_add(1);
                mana::merge(&mut s.cells, w0);
            }
        }
        return Ok(());
    }
    source_with_want_memo(
        cx,
        (seat, slot),
        (want, Some((card, face))),
        lost,
        budget,
        s,
        Some(memo),
    )
}

/// Tracks whether every ability scanned on a 2..=6 ability permanent is a
/// plain single-unit same-restriction `{T}` ability, recording it in
/// `plain::Memo` on completion.
pub(in crate::control::activate) struct MultiTrack {
    key: Option<u32>,
    w0: u32,
    mask: u8,
    rest: u16,
}

impl MultiTrack {
    #[inline]
    pub(in crate::control::activate) fn new(
        has_memo: bool,
        at: Option<(u16, u8)>,
        want: u64,
    ) -> Self {
        let key = if has_memo && want < 128 {
            at.map(|(card, face)| plain::multi_key(card, face, want as u8))
        } else {
            None
        };
        Self {
            key,
            w0: 0,
            mask: 0,
            rest: 0,
        }
    }

    #[inline]
    pub(in crate::control::activate) fn new_plain(
        memo: &plain::Memo,
        at: Option<(u16, u8)>,
        want: u64,
        flags: u8,
    ) -> Self {
        let key = at.and_then(|(card, face)| {
            ((2..=6).contains(&want.count_ones())
                && want < 128
                && flags & chars::ch_flag::LOST_ALL == 0)
                .then(|| plain::multi_key(card, face, want as u8))
                .filter(|&k| memo.get_multi(k).is_none())
        });
        Self {
            key,
            w0: 0,
            mask: 0,
            rest: 0,
        }
    }

    #[inline]
    pub(in crate::control::activate) fn drop_out(&mut self) {
        self.key = None;
    }

    #[inline]
    pub(in crate::control::activate) fn step_word(&mut self, w: u32) {
        if self.key.is_none() {
            return;
        }
        if w == plain::NO_WORD {
            self.key = None;
            return;
        }
        let k = unit::key_of(w);
        let ty = usize::from(unit::ty(k));
        let rest = k & alts::REST;
        if ((w >> 16) & 0xff) != 1 || ty >= unit::TYPES || (self.mask != 0 && rest != self.rest) {
            self.key = None;
            return;
        }
        if self.mask == 0 {
            (self.w0, self.rest) = (w, rest);
        }
        self.mask |= 1u8 << ty;
    }

    #[inline]
    pub(super) fn step(&mut self, prog: &dyn Program, ab: &Ability<'_>, ok: bool) {
        if self.key.is_none() {
            return;
        }
        let Some(w) = ok.then(|| plain_word(prog, ab)).flatten() else {
            self.key = None;
            return;
        };
        self.step_word(w);
    }

    #[inline]
    pub(super) fn finish(self, memo: Option<&mut plain::Memo>) {
        if let Some(memo) = memo {
            self.finish_into(memo);
        }
    }

    #[inline]
    pub(in crate::control::activate) fn finish_into(self, memo: &mut plain::Memo) {
        if let Some(key) = self.key
            && self.mask != 0
        {
            memo.note_multi(key, self.w0, self.mask);
        }
    }
}
