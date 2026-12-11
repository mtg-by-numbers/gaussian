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
use gx_view::derive::{Buffer, Program};

use super::super::{pay, plain};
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
    Ok(ok? && !seen)
}

/// The one word a plain ability (`plain::is_plain`) adds whatever its source
/// chose: no flow op, one `ADD_MANA` op, a constant word that is not of the
/// chosen type. For such an ability [`merge_all`] is `mana::merge` of that
/// word for every `chosen`: `classify_op` reads it as `Add(w)` (`resolved`
/// keeps a word not of the chosen type) and every other op as `Other`.
pub(super) fn plain_word(prog: &dyn Program, ab: &Ability<'_>) -> Option<u32> {
    if !plain::is_plain(prog, ab) || ab.effect.ops.iter().any(is_flow_op) {
        return None;
    }
    let mut adds = ab.effect.ops.iter().filter(|op| op.is(Opcode::AddMana));
    let w = yield_of(*adds.next()?, ab.effect.consts)?;
    (adds.next().is_none() && mana::resolved(w, None) == Some(w)).then_some(w)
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
                    if ab.costs.is_empty() && (want == 0 || !has_legged_free(cx, slot, want)) {
                        let src = (chosen_ty(cx, slot), mana::slot_is_snow(&*cx.d, slot));
                        merge_all(cx, cells, &ab, seat, src);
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
    if want.count_ones() != 1 {
        return source_with_want(cx, seat, slot, want, lost, budget, s);
    }
    let prog = cx.env.derive.prog;
    // A face-down permanent's abilities are granted ones only (CR 708.2a).
    let Some((card, face)) = plain::face_of(cx.g, &*cx.d, prog, slot) else {
        return source_with_want(cx, seat, slot, want, lost, budget, s);
    };
    let i = want.trailing_zeros() as u8;
    let key = plain::key(card, face, i);
    let w = match memo.get(key) {
        Some(w) => w,
        None => {
            let Some(w) = prog
                .ability(card, face, i)
                .and_then(|ab| plain_word(prog, &ab))
            else {
                return source_with_want(cx, seat, slot, want, lost, budget, s);
            };
            memo.note(key, w);
            w
        }
    };
    if !lost.is_some_and(|l| super::super::bar::lost_bit(l, 1, slot)) && pay::can_tap(cx, slot) {
        mana::merge(
            &mut s.cells,
            mana::with_snow(w, mana::slot_is_snow(&*cx.d, slot)),
        );
    }
    Ok(())
}
