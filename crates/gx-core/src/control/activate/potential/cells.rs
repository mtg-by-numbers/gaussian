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
    Budget, Ctx, GameStore, StepError, chosen_ty, has_legged_free, is_flow_op, merge_all,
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
) -> Result<bool, StepError> {
    // CR 106.12a: a "tapped for mana" trigger adds mana no source of its own
    // holds, so the cells-only walk cannot be exact; the caller falls back.
    if cx.env.derive.prog.features().flex_mana || cx.env.derive.prog.has_mana_trigger() {
        return Ok(false);
    }
    *cells = mana::pool(cx.g, seat);
    cx.pull(gx_view::derive::ViewId::SbaCand)?;
    if gx_view::act_sets::walked(&cx.d.view(), usize::from(seat), true).mask() == 0 {
        return Ok(true);
    }
    // A mana ability with a mana cost is no cell (CR 605.1a): the full walk reads it.
    let note = super::coupled::begin(cx);
    let ok = potential_cells_only_nonempty(cx, seat, cells);
    let seen = super::coupled::end(cx, note);
    Ok(ok? && seen == [0; 2])
}

/// The one word a plain ability (`plain::is_plain`) adds whatever its source
/// chose: no flow op, one `ADD_MANA` op, a constant word that is not of the
/// chosen type. For such an ability [`merge_all`] is `mana::merge` of that
/// word for every `chosen`: `classify_op` reads it as `Add(w)` (`resolved`
/// keeps a word not of the chosen type) and every other op as `Other`.
pub(super) fn plain_word(prog: &dyn Program, ab: &Ability<'_>) -> Option<u32> {
    if !plain::is_plain(prog, ab) {
        return None;
    }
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
    (mana::resolved(w, None) == Some(w)).then_some(w)
}

#[inline(never)]
fn potential_cells_only_nonempty<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cells: &mut [u32; unit::CELLS],
) -> Result<bool, StepError> {
    let mut ok = true;
    let mut memo = plain::Memo::new();
    // The masked walk hands each source its `mana_mask` (`walk::live_word`
    // reads the same view and status), and skips a source with none.
    walk(cx, seat, true, true, |cx, slot, mut want| {
        let (prog, mut saw) = (cx.env.derive.prog, 0u8);
        // `ability_of` is `face_of` then `ability_at`; the face is read once.
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        let (card, face) = at.unwrap_or((0, u8::MAX));
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let key = plain::key(card, face, i);
            let w = if let Some(w) = memo.get(key) {
                w
            } else {
                let Some((ab, own)) = plain::ability_in(&*cx.d, prog, at, slot, i) else {
                    break;
                };
                let Some(w) = plain_word(prog, &ab).filter(|_| own) else {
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
                memo.note(key, w);
                w
            };
            // A plain ability, decoded now or before: `free`, ready is `{T}`
            // (see `plain`), no cost leg, and `merge_all` merges its one word.
            if !pay::can_tap(cx, slot) {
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
pub(super) fn flex_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, want): (u8, u16, u64),
    lost: Option<&super::super::bar::Lost>,
    budget: &mut Budget<'_>,
    s: &mut mana::Supply,
    memo: &mut plain::Memo,
) -> Result<(), StepError> {
    let n = want.count_ones();
    if n == 0 || n > 4 {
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
        let key = plain::key(card, face, i);
        let w = match memo.get(key) {
            Some(w) => w,
            None => {
                let Some(w) = prog
                    .ability(card, face, i)
                    .and_then(|ab| plain_word(prog, &ab))
                else {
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
                memo.note(key, w);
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
    // 2..=4 plain single-unit same-restriction `{T}` abilities (dual/bridge/gate/triome lands):
    // hit memo with zero `prog.ability` reads; on miss, `scan_source` decodes once and populates memo.
    if want < 128
        && let Some((w0, mask)) = memo.get_multi(plain::multi_key(card, face, want as u8))
    {
        if lost.is_some_and(|l| super::super::bar::lost_bit(l, 1, slot)) || !pay::can_tap(cx, slot)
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

/// Tracks whether every ability scanned by `slot::scan_source` on a 2..=4
/// ability permanent is a plain single-unit same-restriction `{T}` ability,
/// recording it in `plain::Memo` on completion.
pub(super) struct MultiTrack {
    key: Option<u32>,
    w0: u32,
    mask: u8,
    rest: u16,
}

impl MultiTrack {
    #[inline]
    pub(super) fn new(has_memo: bool, at: Option<(u16, u8)>, want: u64) -> Self {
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
    pub(super) fn drop_out(&mut self) {
        self.key = None;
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
    pub(super) fn finish(self, memo: Option<&mut plain::Memo>) {
        if let (Some(memo), Some(key)) = (memo, self.key)
            && self.mask != 0
        {
            memo.note_multi(key, self.w0, self.mask);
        }
    }
}
