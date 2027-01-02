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

use super::branch::{counted_type, counted_yield};
use super::slot::lost_ab;
use super::word::{chosen_ty, fixed, settled, word_of};
use super::{Ctx, GameStore, SkipSlots, StepError, ability_of, each, free, mana_mask, try_ready};
use crate::control::activate::SLOT_WORDS;
use crate::control::activate::question::after;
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
    /// Its entry.
    pub(in crate::control::activate) entry: TrigEntry,
    /// What its source chose as it entered (CR 607.2d; [`chosen_ty`]).
    chosen: u16,
    /// The mana that it adds in an amount counted on the board now ([`counted_yield`]); `None` where that is
    /// not told.
    pub(in crate::control::activate) counted: Option<u32>,
}

impl ForMana {
    /// Calls `f` with each mana word that its routine adds: those of a constant amount, with the colour that the
    /// source chose (CR 607.2d) and none where it chose none (CR 106.5), and the counted one.
    pub(in crate::control::activate) fn words(
        &self,
        prog: &dyn gx_view::derive::Program,
        mut f: impl FnMut(u32),
    ) {
        let Some(t) = prog.trigger_by_routine(self.entry.ability) else {
            return;
        };
        for &op in t.effect.ops {
            let w = word_of(op, t.effect.consts);
            if let Some(w) = w.and_then(|w| settled(w, (self.chosen, self.snow))) {
                f(w);
            }
        }
        // Engine point (CR 605.4a, 601.2g): wrong, a counted amount is taken for none.
        let counted = self.counted.filter(|&w| unit::count(w) != 0);
        if let Some(w) = counted.filter(|_| !gx_state::mutant::on("for-mana-count-uncounted")) {
            f(w);
        }
    }

    /// Whether it adds an amount that is counted on the board.
    pub(in crate::control::activate) fn counts(
        prog: &dyn gx_view::derive::Program,
        routine: u16,
    ) -> bool {
        let t = prog.trigger_by_routine(routine);
        t.is_some_and(|t| {
            t.effect
                .ops
                .iter()
                .any(|o| o.is(gx_prog::op::Opcode::Count))
        })
    }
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
        entry: TrigEntry::ZERO,
        chosen: u16::from(unit::NO_TYPE),
        counted: Some(0),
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
            *slot = ForMana {
                sac,
                ty: e.qualifier,
                snow: mana::slot_is_snow(d, ObjRef::from_u32(e.source).slot),
                entry: e,
                chosen: u16::from(unit::NO_TYPE),
                counted: Some(0),
            };
            n += 1;
        }
    }
    let prog = cx.env.derive.prog;
    for r in rows.iter_mut().take(n) {
        let slot = ObjRef::from_u32(r.entry.source).slot;
        r.chosen = chosen_ty(cx, slot);
        let Some(t) = prog
            .trigger_by_routine(r.entry.ability)
            .filter(|_| ForMana::counts(prog, r.entry.ability))
        else {
            continue;
        };
        let (ops, consts) = (t.effect.ops, t.effect.consts);
        let at = ops.iter().rposition(|o| o.is(gx_prog::op::Opcode::AddMana));
        // It counts permanents whoever controls them, so any seat will do.
        let w = at.and_then(|at| counted_yield(cx, ops, consts, 0, Some(slot), at));
        r.counted = w.map(|w| mana::with_snow(w, r.snow));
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
    (tap, (self_sac, leaves), (made, tied)): (bool, (bool, bool), (u16, bool)),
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
                any_units(prog, row, (made as u8, tied), gain);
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
/// walk cannot read adds nothing, so the listing under-counts, never over-. One of a type that the tap made
/// (CR 106.12a) pays as any of `made`, unless it is `tied` to the one that the source is tapped for.
fn any_units(
    prog: &dyn gx_view::derive::Program,
    row: &ForMana,
    (made, tied): (u8, bool),
    gain: &mut Supply,
) {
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
    if gx_prog::op::adds_of_tap(t.effect.ops) {
        let w = mana::with_snow(unit_word(made.trailing_zeros() as u8), row.snow);
        if tied {
            return;
        }
        if made.is_power_of_two() {
            mana::merge(&mut gain.cells, w);
        } else {
            let k = unit::key_of(w);
            let k = unit::key(unit::class(k), unit::NO_TYPE, unit::attr(k));
            gain.flex.push_counted(k, made);
        }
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
    row.words(prog, |w| mana::merge(gain, w));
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
    let of_tap = rows.iter().take(n).any(|r| {
        let t = cx.env.derive.prog.trigger_by_routine(r.entry.ability);
        t.is_some_and(|t| gx_prog::op::adds_of_tap(t.effect.ops))
    });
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
            let self_sac = after::sacrifices(cx, slot, &ab);
            // What a trigger adds to one that costs mana is not counted here; the payment's rows have it.
            if ab.tap && !free(&ab) {
                cx.env.left_out.note(slot);
            }
            // CR 605.1b: the tap, or the source sacrificing itself, is what a
            // row hears; any other sacrifice is a choice the walk does not make.
            if !free(&ab)
                || !(ab.tap || self_sac)
                || lost_ab(cx, lost, slot, &ab)
                || !try_ready(cx, seat, slot, &ab, true)?
                || !budget.tap_fits(cx, (seat, slot), (&ab, life, pooled, self_sac), lost)?
            {
                continue;
            }
            budget.commit_single(cx, (seat, slot), (&ab, life, pooled, self_sac), lost)?;
            let made = made_by(cx, &ab, seat, slot);
            // Engine point (CR 106.12a): wrong, that mana is of any type that the source could make.
            let untied = gx_state::mutant::on("tapped-type-untied");
            let tied =
                of_tap && !untied && ab.tap && chosen_with(cx, (&ab, made), (seat, slot), want);
            if tied {
                cx.env.left_out.note(slot);
            }
            let Some(src) = cx.g.regions().slots.get(usize::from(slot)).map(|s| ObjRef {
                slot,
                incarnation: s.incarnation,
            }) else {
                break;
            };
            let prog = cx.env.derive.prog;
            let leaves = after::uses_up(cx, slot, &ab);
            let cause = (ab.tap, (self_sac, leaves), (made, tied));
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

/// Whether the types of mana that `slot` makes for `{T}` hang on a choice: on what `ab` picks, which can make the
/// types `made`, or on which of its abilities is taken, `ab` or one of `rest`. The mana of a trigger that adds a
/// type that the tap made is tied to that choice (CR 106.12a), so that this walk leaves it out and the rows of
/// the payment tell it ([`super::super::rows::heard`]).
fn chosen_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (ab, made): (&gx_prog::spell::Ability<'_>, u16),
    (seat, slot): (u8, u16),
    mut rest: u64,
) -> bool {
    let picks =
        |o: &gx_prog::op::d02_ir_program_filters::Op| o.is(gx_prog::op::Opcode::ChooseValue);
    if !made.is_power_of_two() && ab.effect.ops.iter().any(picks) {
        return true;
    }
    while rest != 0 {
        let i = rest.trailing_zeros() as u8;
        rest &= rest - 1;
        let prog = cx.env.derive.prog;
        let other = ability_of(cx.g, &*cx.d, prog, slot, i).filter(|ab| ab.tap);
        if other.is_some_and(|ab| made_by(cx, &ab, seat, slot) != made) {
            return true;
        }
    }
    false
}

/// The types of mana that `ab`, a mana ability of `slot`, adds for `seat`, a bit for each.
fn made_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &gx_prog::spell::Ability<'_>,
    seat: u8,
    slot: u16,
) -> u16 {
    let mut made = 0u16;
    for (pc, &op) in ab.effect.ops.iter().enumerate() {
        if let Some(w) = fixed(op, ab.effect.consts) {
            made |= 1 << unit::ty(unit::key_of(w));
        } else if op.is(gx_prog::op::Opcode::AddMana)
            && let Some(ty) = counted_type(cx, ab, seat, slot, pc)
        {
            // CR 106.12a: a counted amount is mana made as well.
            made |= 1 << ty;
        }
    }
    made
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
/// is no source or no row hears it; `None` where a row picks the type of what it adds.
pub(in crate::control::activate) fn alone<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<Option<[u32; unit::CELLS]>, StepError> {
    let mut skip = [u32::MAX; SLOT_WORDS];
    if let Some(w) = skip.get_mut(usize::from(slot) / 32) {
        *w &= !(1 << (slot % 32));
    }
    let mut gain = Supply::of([0; unit::CELLS]);
    bonus(cx, seat, skip, (None, None), (0, 0), &mut gain)?;
    Ok((gain.flex.len == 0).then_some(gain.cells))
}
