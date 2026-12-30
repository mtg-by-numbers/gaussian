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

use super::branch::counted_type;
use super::slot::lost_ab;
use super::word::{fixed, settled};
use super::{Ctx, GameStore, SkipSlots, StepError, ability_of, each, free, mana_mask, try_ready};
use crate::control::activate::SLOT_WORDS;
use crate::mana::{self, Supply};
use gx_prog::spell::On;
use gx_state::event::EventKind as K;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::ZoneClass;
use gx_view::trig_index::{self, filter as pfilter};

use crate::control::activate::mana_trigger::{MAX_FOR_MANA, hears, hears_sacrifice};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::TrigEntry;

/// One "tapped for mana" row of `seat`, as the potential counts it: the mana
/// type it hears and adds one unit of (CR 106.12a, 605.4a; the compiler only
/// lowers a routine that adds exactly that one unit).
#[derive(Clone, Copy)]
pub(in crate::control::activate) struct ForMana {
    /// A "sacrifice" row (CR 605.1b), whose mana is its routine's own constants.
    pub(in crate::control::activate) sac: bool,
    /// The mana type it hears, or [`gx_prog::spell::this::MANA_ANY`].
    pub(in crate::control::activate) ty: u8,
    /// Whether its source is snow.
    pub(in crate::control::activate) snow: bool,
    /// The colour its source chose as it entered, as [`super::word::settled`] reads it (CR 607.2).
    pub(in crate::control::activate) chosen: u16,
    /// Its entry.
    pub(in crate::control::activate) entry: TrigEntry,
}

/// One unit of the mana type `ty`, unrestricted and able to pay generic pips
/// (CR 106.1, 106.6): the key an `ADD_MANA` of the type carries.
pub(in crate::control::activate) fn unit_word(ty: u8) -> u32 {
    unit::word(unit::key(0, ty, unit::GENERIC), 1)
}

/// Whether a "tapped for mana" trigger of any seat is in play (CR 106.12a): a game
/// that only holds such a card somewhere has none.
pub(crate) fn in_play<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    Ok(for_mana_rows(cx, None)?.1 != 0)
}

/// Whether the walk counted the mana of a "tapped for mana" trigger whose source it also looked at as something
/// that a mana ability's cost can take (CR 118.3, 605.4a): the source adds nothing once it is given up.
#[cold]
#[inline(never)]
pub(in crate::control) fn given_up<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    met: &super::Met,
) -> bool {
    let Ok((rows, n)) = in_play_rows(cx) else {
        return false;
    };
    let mut rows = rows.iter().take(n);
    n == MAX_FOR_MANA || rows.any(|r| met.saw(ObjRef::from_u32(r.entry.source).slot))
}

/// Whether a "tapped for mana" trigger of `seat` is in play (CR 106.12a): what a
/// tap adds is then more than its ability says.
pub(in crate::control::activate) fn adds_on_tap<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    Ok(for_mana_rows(cx, Some(seat))?.1 != 0)
}

/// The rows of every seat in play, and how many; [`MAX_FOR_MANA`] for that or more.
pub(in crate::control::activate) fn in_play_rows<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<([ForMana; MAX_FOR_MANA], usize), StepError> {
    for_mana_rows(cx, None)
}

/// The rows of `seat` (of every seat for `None`) the potential counts, as one fixed array and its length
/// (`trig_index`'s `Tap` bucket, the program rows carrying
/// [`gx_prog::spell::this::FOR_MANA`]).
fn for_mana_rows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: Option<u8>,
) -> Result<([ForMana; MAX_FOR_MANA], usize), StepError> {
    let mut rows = [ForMana {
        sac: false,
        ty: 0,
        snow: false,
        chosen: u16::from(unit::NO_TYPE),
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
    for (kind, class, sac) in [
        (K::Tap, ZoneClass::Enter, false),
        (K::ZoneMove, ZoneClass::Die, true),
    ] {
        if idx.kinds() & kind.mask() == 0 {
            continue;
        }
        let set = idx.bucket(gx_state::event::bucket::id(kind, class));
        for i in set_bits(&set) {
            if n == MAX_FOR_MANA {
                break;
            }
            let e = idx.entry(i);
            if !counted(g, d, prog, &e, (sac, seat)) {
                continue;
            }
            let Some(slot) = rows.get_mut(n) else {
                break;
            };
            let at = ObjRef::from_u32(e.source).slot;
            // CR 607.5a: a choice made for other abilities than the source has now is none.
            let colour = crate::chosen::chosen_colour(g, usize::from(at))
                .filter(|_| !crate::chosen::unlinked(g, usize::from(at)));
            *slot = ForMana {
                sac,
                ty: e.qualifier,
                snow: mana::slot_is_snow(d, at),
                chosen: colour.unwrap_or(unit::NO_TYPE).into(),
                entry: e,
            };
            n += 1;
        }
    }
    Ok((rows, n))
}

/// Adds to `gain` the mana the rows that hear `src` add: its tap (`made` the
/// mana types it makes, CR 106.12a) and its sacrifice of itself (CR 605.1b),
/// each by the runtime's own test of seat, subject and filter.
fn heard<G: gx_state::event::EmitStore, D: gx_view::derive::Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn gx_view::derive::Program,
    rows: &[ForMana],
    (seat, src): (u8, ObjRef),
    (tap, (self_sac, leaves), made): (bool, (bool, bool), u16),
    gain: &mut Supply,
) {
    let tapped = (seat, src, leaves);
    for row in rows {
        if row.sac {
            if self_sac && hears_sacrifice(g, d, prog, &row.entry, (seat, src)).is_some() {
                sac_units(prog, row, &mut gain.cells);
            }
        } else if row.ty == gx_prog::spell::this::MANA_ANY {
            // CR 106.12a: a row that hears any type adds its routine's own units.
            if tap && made != 0 && hears(g, d, prog, &row.entry, tapped, made as u8).is_some() {
                any_units(prog, row, gain);
            }
        } else if tap
            && made & (1 << row.ty) != 0
            && hears(g, d, prog, &row.entry, tapped, 1 << row.ty).is_some()
        {
            mana::merge(
                &mut gain.cells,
                mana::with_snow(unit_word(row.ty), row.snow),
            );
        }
    }
}

/// Adds to `gain` what a row that hears any type adds (CR 106.12a, 605.4a): the
/// units of its routine, or, when it chooses the type of its mana as it runs
/// (CR 106.1b), flexible units that pay as any type it offers. A choice the
/// walk cannot read adds nothing, so the listing under-counts, never over-.
fn any_units(prog: &dyn gx_view::derive::Program, row: &ForMana, gain: &mut Supply) {
    let Some(t) = prog.trigger_by_routine(row.entry.ability) else {
        return;
    };
    if !t
        .effect
        .ops
        .iter()
        .any(|o| o.is(gx_prog::op::Opcode::ChooseValue))
    {
        return sac_units(prog, row, &mut gain.cells);
    }
    if gx_state::mutant::on("for-mana-choice-uncounted") {
        return;
    }
    let Some(e) = super::each::shape_of(t.effect.ops, t.effect.consts, row.snow) else {
        return;
    };
    for _ in 0..e.n {
        gain.flex.push_counted(e.key, e.mask);
    }
}

/// Adds to `into` the mana the "sacrifice" rows of `seat` add when the
/// permanent in `slot` sacrifices itself (CR 605.1b, 601.2g): what its
/// ability gives besides its own mana, so the payment window and the listing
/// count the same units the runtime adds. Nothing unless the program has such
/// a row.
pub(in crate::control::activate) fn sacrifice_units<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    into: &mut [u32; unit::CELLS],
) -> Result<(), StepError> {
    if !cx.env.derive.prog.has_mana_trigger() {
        return Ok(());
    }
    let (rows, n) = for_mana_rows(cx, Some(seat))?;
    let Some(src) = cx.g.regions().slots.get(usize::from(slot)).map(|s| ObjRef {
        slot,
        incarnation: s.incarnation,
    }) else {
        return Ok(());
    };
    let prog = cx.env.derive.prog;
    for row in rows.get(..n).unwrap_or(&[]) {
        if row.sac && hears_sacrifice(cx.g, &*cx.d, prog, &row.entry, (seat, src)).is_some() {
            sac_units(prog, row, into);
        }
    }
    Ok(())
}

/// Adds the mana a "sacrifice" row's routine adds to `gain` (CR 605.1b): each
/// `ADD_MANA` of a constant word. A routine with an amount the walk cannot
/// read adds nothing here, so the listing under-counts and never over-counts.
fn sac_units(prog: &dyn gx_view::derive::Program, row: &ForMana, gain: &mut [u32; unit::CELLS]) {
    let Some(t) = prog.trigger_by_routine(row.entry.ability) else {
        return;
    };
    for &op in t.effect.ops {
        // CR 607.2, 106.5: mana of the colour the source chose, and none where it chose none.
        if let Some(w) = fixed(op, t.effect.consts).and_then(|w| settled(w, (row.chosen, row.snow)))
        {
            mana::merge(gain, w);
        }
    }
}

/// Whether the `Tap` (or, for `sac`, `Sacrifice`) entry `e` is a program row
/// marked [`gx_prog::spell::this::FOR_MANA`] of `seat` (of any seat for `None`).
fn counted<G: gx_state::event::EmitStore, D: gx_view::derive::Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn gx_view::derive::Program,
    e: &TrigEntry,
    (sac, seat): (bool, Option<u8>),
) -> bool {
    if e.subject_filter & pfilter::PROGRAM == 0 {
        return false;
    }
    let Some(t) = prog.trigger_by_routine(e.ability) else {
        return false;
    };
    let want = if sac { On::Sacrifice } else { On::Tapped };
    if t.on != want || t.this & gx_prog::spell::this::FOR_MANA == 0 {
        return false;
    }
    let ctl = crate::control::activate::mana_trigger::controller_of(g, d, e.source);
    // CR 106.12a: a row for the player who tapped is any seat's, whoever controls it.
    let tapper = t.this & gx_prog::spell::this::FOR_MANA_TAPPER != 0;
    ctl.is_some() && (seat.is_none() || ctl == seat || tapper)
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
/// reserved for a cost is not counted. Returns `None` when `seat` has no such
/// row in play, else the objects the walk's cost legs looked at (`None` when no
/// leg asked).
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
    (lost, outer): (
        Option<&crate::control::activate::bar::Lost>,
        Option<super::super::costs::Outer>,
    ),
    (extra_life, extra_energy): (u32, u32),
    supply: &mut Supply,
) -> Result<Option<Option<[u32; SLOT_WORDS]>>, StepError> {
    // A program with no such card pays this one test.
    if !cx.env.derive.prog.has_mana_trigger() {
        return Ok(None);
    }
    let (rows, n) = for_mana_rows(cx, Some(seat))?;
    // No such trigger of the seat in play: no source adds anything.
    if n == 0 {
        return Ok(None);
    }
    let mut gain = Supply::of([0; unit::CELLS]);
    // CR 118.10, 107.14: the energy an ability's own cost takes is not there
    // for a mana ability to pay here either.
    let mut budget = super::legs::Budget::with_skip(extra_life, &skip, outer).spent_energy(
        if gx_state::mutant::on("energy-bonus-not-reserved") {
            0
        } else {
            extra_energy
        },
    );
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
            let life = super::spend(&ab);
            let pooled = super::legs::has_pool_leg(&ab);
            let self_sac = crate::control::activate::costs::sacrifices_self(&ab);
            // CR 605.1b: the tap, or the source sacrificing itself, is what a
            // row hears; any other sacrifice is a choice the walk does not make.
            if !free(&ab)
                || !(ab.tap || self_sac)
                || lost_ab(lost, slot, &ab)
                || !try_ready(cx, seat, slot, &ab, true)?
                || !budget.tap_fits(cx, (seat, slot), (&ab, life, pooled, self_sac), lost)?
            {
                continue;
            }
            budget.commit_single(cx, (seat, slot), (&ab, life, pooled, self_sac), lost)?;
            let mut made = 0u16;
            for (pc, &op) in ab.effect.ops.iter().enumerate() {
                if let Some(w) = fixed(op, ab.effect.consts) {
                    made |= 1 << unit::ty(unit::key_of(w));
                } else if op.is(gx_prog::op::Opcode::AddMana)
                    && let Some(ty) = counted_type(cx, &ab, seat, slot, pc)
                {
                    // CR 106.12a: a counted amount is mana made as well.
                    made |= 1 << ty;
                }
            }
            let Some(src) = cx.g.regions().slots.get(usize::from(slot)).map(|s| ObjRef {
                slot,
                incarnation: s.incarnation,
            }) else {
                break;
            };
            let prog = cx.env.derive.prog;
            let leaves = crate::control::activate::costs::removes_self(&ab);
            let cause = (ab.tap, (self_sac, leaves), made);
            let (g, d) = (&mut *cx.g, &*cx.d);
            heard(
                g,
                d,
                prog,
                rows.get(..n).unwrap_or(&[]),
                (seat, src),
                cause,
                &mut gain,
            );
            break;
        }
        Ok(true)
    })?;
    fold(gain, supply);
    Ok(Some(budget.seen()))
}

/// Merges what the rows added (`gain`) into the potential `supply`.
fn fold(gain: Supply, supply: &mut Supply) {
    for w in gain.cells {
        if unit::count(w) != 0 {
            mana::merge(&mut supply.cells, w);
        }
    }
    for i in 0..usize::from(gain.flex.len) {
        let (Some(&k), Some(&m), Some(&n)) = (
            gain.flex.keys.get(i),
            gain.flex.masks.get(i),
            gain.flex.counts.get(i),
        ) else {
            break;
        };
        for _ in 0..n {
            supply.flex.push_counted(k, m);
        }
    }
}

/// What the "tapped for mana" rows of `seat` add for the permanent in `slot`
/// alone (CR 106.12a): [`bonus`] with every other slot left out. Empty when it
/// is no source or no row hears it.
pub(in crate::control::activate) fn alone<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<[u32; unit::CELLS], StepError> {
    let mut skip = [u32::MAX; SLOT_WORDS];
    if let Some(w) = skip.get_mut(usize::from(slot) / 32) {
        *w &= !(1 << (slot % 32));
    }
    let mut gain = Supply::of([0; unit::CELLS]);
    bonus(cx, seat, skip, (None, None), (0, 0), &mut gain)?;
    Ok(gain.cells)
}
