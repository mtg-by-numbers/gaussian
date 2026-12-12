//! `gx-core::control::activate::potential::manatrig`: the mana a seat's
//! "tapped for mana" triggers will add to its potential (CR 106.12a, 605.1b,
//! 605.4a).
//!
//! A trigger row is a `Tap` entry of `trig_index` whose program row carries
//! `this::FOR_MANA`, with the mana type it hears in its qualifier; the
//! compiler lowers only a routine that adds one unit of that type, so the
//! potential counts one more unit of it for every untapped source that taps
//! for it (CR 601.2g). Gated on `Program::has_mana_trigger`, so a game with
//! no such card pays one test.

use super::slot::lost_ab;
use super::{
    Ctx, GameStore, SkipSlots, StepError, ability_of, each, free, mana_mask, try_ready, yield_of,
};
use crate::mana;
use gx_prog::spell::On;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::trig_index::{self, filter as pfilter};

use crate::control::activate::mana_trigger::{MAX_FOR_MANA, hears};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::TrigEntry;

/// One "tapped for mana" row of `seat`, as the potential counts it: the mana
/// type it hears and adds one unit of (CR 106.12a, 605.4a; the compiler only
/// lowers a routine that adds exactly that one unit).
#[derive(Clone, Copy)]
struct ForMana {
    ty: u8,
    snow: bool,
    entry: TrigEntry,
}

/// One unit of the mana type `ty`, unrestricted and able to pay generic pips
/// (CR 106.1, 106.6): the key an `ADD_MANA` of the type carries.
fn unit_word(ty: u8) -> u32 {
    unit::word(unit::key(0, ty, unit::GENERIC), 1)
}

/// Whether a "tapped for mana" trigger of any seat is in play (CR 106.12a): a game
/// that only holds such a card somewhere has none.
pub(crate) fn in_play<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    Ok(for_mana_rows(cx, None)?.1 != 0)
}

/// The rows of `seat` (of every seat for `None`) the potential counts, as one fixed array and its length
/// (`trig_index`'s `Tap` bucket, the program rows carrying
/// [`gx_prog::spell::this::FOR_MANA`]).
fn for_mana_rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: Option<u8>,
) -> Result<([ForMana; MAX_FOR_MANA], usize), StepError> {
    let mut rows = [ForMana {
        ty: 0,
        snow: false,
        entry: TrigEntry::ZERO,
    }; MAX_FOR_MANA];
    let mut n = 0;
    let prog = cx.env.derive.prog;
    if !prog.has_mana_trigger() {
        return Ok((rows, 0));
    }
    cx.pull(gx_view::derive::ViewId::TrigIndex)?;
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let g = &mut *cx.g;
    let d = &*cx.d;
    let idx = trig_index::read(d).map_err(crate::control::derive_error)?;
    if idx.kinds() & gx_state::event::EventKind::Tap.mask() == 0 {
        return Ok((rows, n));
    }
    let set = idx.bucket(gx_state::event::bucket::id(
        gx_state::event::EventKind::Tap,
        gx_state::zone::ZoneClass::Enter,
    ));
    for i in set_bits(&set) {
        if n == MAX_FOR_MANA {
            break;
        }
        let e = idx.entry(i);
        if e.subject_filter & pfilter::PROGRAM == 0 {
            continue;
        }
        let Some(t) = prog.trigger_by_routine(e.ability) else {
            continue;
        };
        if t.on != On::Tapped || t.this & gx_prog::spell::this::FOR_MANA == 0 {
            continue;
        }
        let ctl = crate::control::activate::mana_trigger::controller_of(g, d, e.source);
        if ctl.is_none() || seat.is_some() && ctl != seat {
            continue;
        }
        let Some(slot) = rows.get_mut(n) else {
            break;
        };
        *slot = ForMana {
            ty: e.qualifier,
            snow: mana::slot_is_snow(d, ObjRef::from_u32(e.source).slot),
            entry: e,
        };
        n += 1;
    }
    Ok((rows, n))
}

/// An E-bit set's indices, ascending, one step per set bit.
fn set_bits(b: &[u64]) -> impl Iterator<Item = usize> + '_ {
    b.iter().enumerate().flat_map(|(w, &x)| {
        let mut m = x;
        core::iter::from_fn(move || {
            if m == 0 {
                return None;
            }
            let i = m.trailing_zeros() as usize;
            m &= m - 1;
            Some(64 * w + i)
        })
    })
}

/// Adds the mana `seat`'s "tapped for mana" rows give it (CR 106.12a): once
/// per untapped source that taps for a type such a row hears (CR 605.1b,
/// 605.4a). `skip` and `lost` are `try_potential_into_without`'s, so a source
/// reserved for a cost is not counted. Returns whether `seat` has such a row
/// in play.
pub(super) fn bonus<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    S: SkipSlots,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    skip: S,
    lost: Option<&crate::control::activate::bar::Lost>,
    extra_life: u32,
    cells: &mut [u32; unit::CELLS],
) -> Result<bool, StepError> {
    let (rows, n) = for_mana_rows(cx, Some(seat))?;
    // No such trigger of the seat in play: no source adds anything.
    if n == 0 {
        return Ok(false);
    }
    let mut gain = [0u32; unit::CELLS];
    let mut budget = super::legs::Budget::with_skip(extra_life, &skip);
    each(cx, seat, true, |cx, slot| {
        if skip.skipped(slot) {
            return Ok(true);
        }
        let prog = cx.env.derive.prog;
        let mut want = mana_mask(cx, slot)?;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            // CR 106.12a: a `{T}` in the cost is the tap the row hears.
            let life = super::life_cost(&ab);
            let pooled = super::legs::has_pool_leg(&ab);
            let self_sac = crate::control::activate::costs::sacrifices_self(&ab);
            if !free(&ab)
                || !ab.tap
                || lost_ab(lost, slot, &ab)
                || !try_ready(cx, seat, slot, &ab, true)?
                || !budget.tap_fits(cx, (seat, slot), (&ab, life, pooled, self_sac), lost)?
            {
                continue;
            }
            budget.commit_single(cx, (seat, slot), (&ab, life, pooled, self_sac), lost)?;
            let mut made = 0u16;
            for &op in ab.effect.ops {
                if let Some(w) = yield_of(op, ab.effect.consts) {
                    made |= 1 << unit::ty(unit::key_of(w));
                }
            }
            let Some(src) = cx.g.regions().slots.get(usize::from(slot)).map(|s| ObjRef {
                slot,
                incarnation: s.incarnation,
            }) else {
                break;
            };
            let prog = cx.env.derive.prog;
            for row in rows.get(..n).unwrap_or(&[]) {
                // The runtime's own test (CR 106.12a): seat, subject, type.
                if made & (1 << row.ty) != 0
                    && hears(cx.g, &*cx.d, prog, &row.entry, seat, src, 1 << row.ty).is_some()
                {
                    mana::merge(&mut gain, mana::with_snow(unit_word(row.ty), row.snow));
                }
            }
            break;
        }
        Ok(true)
    })?;
    for w in gain {
        if unit::count(w) != 0 {
            mana::merge(cells, w);
        }
    }
    Ok(true)
}
