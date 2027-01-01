//! `gx-core::control::cast::total`: stage `TOTAL` of the `Cast` frame,
//! the total cost locked at CR 601.2f (the commander tax, 903.8; X as
//! generic, 107.3; a modal spell's surcharge, 702.120a), split out of
//! `cast` for the file-length ratchet.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::{Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError, stall};
use super::origin::{spend::Spend, top_permit};
use super::{ADDL_AT, FLAGS, PLAN, X_AT, announce, costmods, flag, kick, modes, stage};
use crate::cost::{self, WidePips};

fn pool_stall(need: u64) -> StepError {
    stall(gx_state::journal::CapacityExceeded {
        what: gx_state::journal::Capacity::Pool,
        need: need.min(u64::from(u32::MAX)) as u32,
        free: u32::from(u16::MAX),
    })
}

/// The per-target cost `p` as the coloured pips a cost's byte lanes hold and its generic,
/// which the total counts in 16 bits. More than 255 of one colour is a counted stall.
#[cold]
#[inline(never)]
fn narrowed(p: [u16; 8]) -> Result<(Pips, u16), StepError> {
    let mut typed = [0u8; 8];
    let generic = p[gx_prog::spell::GENERIC];
    for (t, &n) in typed.iter_mut().zip(&p).take(gx_prog::spell::GENERIC) {
        *t = u8::try_from(n).map_err(|_| {
            stall(gx_state::journal::CapacityExceeded {
                what: gx_state::journal::Capacity::Pool,
                need: u32::from(n),
                free: u32::from(u8::MAX),
            })
        })?;
    }
    Ok((typed, generic))
}

impl<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource> Ctx<'_, '_, J, L, G, C> {
    /// Reads `PLAN..PLAN + 9` from frame offset `at` into a [`WidePips`].
    #[inline]
    pub(in crate::control) fn read_plan(&mut self, at: usize) -> WidePips {
        WidePips::from_slice(self.g.regions().frames.get(at + PLAN..at + PLAN + 9))
            .unwrap_or_default()
    }
    /// Writes `w` to `PLAN..PLAN + 9`, touching `PLAN + 8` only when needed.
    #[inline]
    pub(super) fn write_plan(&mut self, at: usize, w: WidePips) -> Result<(), StepError> {
        let (lo, hi) = w.to_frame_bytes();
        self.set(at + PLAN, 8, lo)?;
        if hi != 0 || self.g.regions().frames.get(at + PLAN + 8) > Some(&0) {
            self.set(at + PLAN + 8, 1, u64::from(hi))?;
        }
        Ok(())
    }
}

/// Where the frame says how mana may be spent on its total, behind the plan's pips ([`Spend`]).
const HOW: usize = PLAN + 9;

/// Where the frame of a spell or an ability says for how many generic mana of its total permanents may
/// still be tapped by a waterbend cost (CR 701.67b).
const HELP: usize = PLAN + 10;

/// [`HELP`] of a frame that has its total.
pub(in crate::control) fn help(frames: &[u8], f: FrameRef) -> u8 {
    frames.get(usize::from(f.at) + HELP).copied().unwrap_or(0)
}

/// Writes [`HELP`] of frame `f`.
pub(in crate::control) fn set_help<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    n: u8,
) -> Result<(), StepError> {
    if help(cx.g.regions().frames, f) == n {
        return Ok(());
    }
    cx.set(usize::from(f.at) + HELP, 1, u64::from(n))
}

/// Locks `t` as the total of the cast of `o` in frame `f` (CR 601.2f), and notes how the mana that
/// pays it may be spent (CR 609.4b), which is no part of the total ([`respend`]).
pub(super) fn lock<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    t: WidePips,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    cx.write_plan(at, t)?;
    if cx.env.has_casting {
        let n = super::convoke::due(cx, f, o);
        set_help(cx, f, n)?;
    }
    match top_permit::on_stack(cx, o)? {
        Spend::No => Ok(()),
        how => cx.set(at + HOW, 1, how as u64),
    }
}

/// What the `admit` of the cast in frame `f` says of mana that is spent as though it were other mana
/// (CR 609.4b): as the rules are now, since the source of one can leave to pay for the cast (CR 601.2g).
pub(in crate::control) fn spent_as<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<u128, StepError> {
    // No payment brings such a rule. Engine point (wrong): it is locked with the total.
    let noted = f.pc >= stage::MANA;
    let was = locked_as(cx.g.regions().frames, f);
    if noted && (was == 0 || spending_locked()) {
        return Ok(was);
    }
    let o = super::obj(cx, f);
    Ok(top_permit::on_stack(cx, o)?.admit())
}

/// Engine point (CR 609.4b, 601.2h, wrong): how mana may be spent is locked with the total.
pub(in crate::control) fn spending_locked() -> bool {
    gx_state::mutant::on("mana-spending-locked-with-the-total")
}

/// Notes in frame `f`, whose total is locked, how its mana may be spent once a source of such a rule has left.
#[inline]
pub(super) fn respend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = usize::from(f.at) + HOW;
    let was = cx.read(at, 1);
    if was == 0 || spending_locked() {
        return Ok(());
    }
    let o = super::obj(cx, f);
    let now = top_permit::on_stack(cx, o)? as u64;
    if now == was {
        Ok(())
    } else {
        cx.set(at, 1, now)
    }
}

/// [`spent_as`] of a frame that has its total, for a reader outside the engine too.
pub(super) fn locked_as(frames: &[u8], f: FrameRef) -> u128 {
    let how = frames.get(usize::from(f.at) + HOW);
    how.map_or(0, |&b| Spend::read(b).admit())
}

/// Stage `TOTAL` (CR 601.2f): the locked total with the commander tax and
/// X as generic, into the frame's plan.
pub(super) fn total<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    if super::origin::harmonize::asks(cx, f)? {
        return Ok(super::ask(cx.read(at + super::SEAT, 1) as u8));
    }
    let Some(t) = locked(cx, f, o, spell, &[0; 8])? else {
        // CR 118.6, 734.1: attempting to pay an unpayable cost is illegal.
        return super::abandon(cx, f);
    };
    super::flex::lock_life(cx, f, o)?;
    let t = as_reduction(cx, f, t)?;
    lock(cx, f, o, t)?;
    // 601.2g, 601.2h: mana abilities come before any part of the total is
    // paid; the parts that are no mana are paid at `COSTS`, after the mana
    // (`costs::after_pay`).
    // The wrong engine (scoped point `TapCostBeforeMana`) taps first.
    if super::costs::tap_before_mana() && super::costs::first(cx, f, o)? {
        return Ok(Flow::Continue);
    }
    let next = if t == WidePips::default() && no_mana(cx, f, o, spell) {
        stage::PAY
    } else {
        stage::MANA
    };
    cx.set_pc(f.at, next)?;
    super::origin::harmonize::pay(cx, f)?;
    Ok(Flow::Continue)
}

/// Whether a total of nothing has no mana payment in it (CR 601.2g): the cast
/// pays no mana cost, or a cost with no mana in its place (CR 118.9). A printed
/// `{0}`, or a mana cost reduced to nothing, is a payment of `{0}` (CR 118.5,
/// 601.2f), and the caster has the chance to use mana abilities.
#[cold]
#[inline(never)]
fn no_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
) -> bool {
    // The wrong engine (scoped point `WindowWithNoManaInTheCost`) asks anyway.
    if gx_state::mutant::on("window-with-no-mana-in-the-cost") {
        return false;
    }
    cx.read(f.at as usize + FLAGS, 1) as u8 & flag::FREE != 0
        || (spell.cost != [0; 8] && super::origin::base(cx, f, o, spell) == Some([0; 8]))
}

/// The locked total `t`, unchanged. The wrong engines (points
/// `convoke-as-reduction` and `delve-as-reduction`) read convoke, improvise
/// or delve as a reduction of the total's generic part while it is locked,
/// not a payment made after it (CR 702.51b, 702.126b, 702.66b).
#[inline]
fn as_reduction<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    mut t: WidePips,
) -> Result<WidePips, StepError> {
    if (gx_state::mutant::on("convoke-as-reduction") && super::convoke::tap_pays(cx, f)?)
        || (gx_state::mutant::on("delve-as-reduction")
            && super::delve::delve_face(cx, f)?.is_some())
    {
        t.generic = 0;
    }
    Ok(t)
}

/// The total stage `TOTAL` locks for the cast in frame `f` (CR 601.2f), with
/// `more` joined to the reductions: what a target not yet chosen would add
/// (CR 601.2c, `target_pay`). `None` when the cost is unpayable (CR 118.6).
pub(super) fn locked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
    more_red: &Pips,
) -> Result<Option<WidePips>, StepError> {
    let splice = super::splice::pips(cx.g, cx.env.derive.prog, o);
    locked_with(cx, f, o, spell, more_red, (0, splice))
}

/// [`locked`] assuming `extra_targets` additional targets beyond those already
/// written (`per_target::capped`, CR 601.2c, 601.2f).
pub(super) fn locked_extra<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
    more_red: &Pips,
    extra_targets: usize,
) -> Result<Option<WidePips>, StepError> {
    let splice = super::splice::pips(cx.g, cx.env.derive.prog, o);
    locked_with(cx, f, o, spell, more_red, (extra_targets, splice))
}

/// [`locked`] with explicit extra target count and splice pips (CR 702.47a,
/// 601.2c, 601.2f).
pub(super) fn locked_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
    more_red: &Pips,
    (extra_targets, extra_addl): (usize, Pips),
) -> Result<Option<WidePips>, StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    // 118.9: cast without paying its mana cost; additional costs stay.
    let free = fl & flag::FREE != 0;
    // 601.2f, 118.7: increases and reductions from the battlefield, for
    // the spell's characteristics on the stack, locked with the total.
    let (inc, mut red, mut only) = costmods::at_total(cx, f, o)?;
    let mut skipped = false;
    let mut base = if free {
        [0; 8]
    } else {
        let Some(mut b) = super::origin::base(cx, f, o, spell) else {
            return Ok(None);
        };
        compulsory(cx, o, spell, &mut b);
        super::flex::apply_chosen(cx, f, o, &mut b);
        if super::flex::reductions_skipped(cx, f, o) {
            red = [0; 8];
            only = [0; 8];
            skipped = true;
        }
        b
    };
    if !skipped {
        for (r, p) in red.iter_mut().zip(more_red) {
            *r = r.saturating_add(*p);
        }
    }
    // 601.2f: the total is the mana cost plus additional costs and
    // increases, minus reductions; X counts in it as generic (107.3) and the
    // commander tax is an additional cost (903.8) that stays when the spell
    // is cast without paying its mana cost (118.9). Both join the base
    // before `cost::total`, so a reduction can reduce them. The plan holds
    // a byte per colour: a generic total past it is a counted capacity
    // stall, never a cut to the low byte (F30).
    // CR 601.2f, 601.3c: a flash-for surcharge is an additional cost, so it
    // stays when the mana cost is not paid (118.9).
    super::flash_for::add(cx.g, cx.env.derive.prog, o.slot, fl, &mut base);
    // CR 107.3a, 118.9: each `{X}` in the cost counts once per symbol; an
    // alternative cost without one is paid with no mana for X.
    let no_x = super::origin::pays_no_x(cx, f, o.slot, fl);
    let x = if no_x && !gx_state::mutant::on("alt-x-charges-mana") {
        0
    } else {
        cx.read(at + X_AT, 2) * u64::from(spell.x)
    };
    // CR 118.9d: an X of an additional cost is paid whatever is paid in place of the mana cost.
    let more_x = super::x_leg::mana(cx.g, cx.env.derive.prog, o.slot);
    let x = x + cx.read(at + X_AT, 2) * u64::from(more_x);
    let tax = u64::from(announce::command_tax(cx, f, o));
    // 601.2c, 601.2f, 118.9d: per-target additional cost joins the additional
    // costs so it stays when cast without paying the mana cost.
    let per = cx
        .env
        .has_casting
        .then(|| super::per_target::surcharge_with(cx.g, cx.env.derive.prog, o, fl, extra_targets))
        .flatten();
    let (per, per_generic) = per.map_or(Ok((None, 0)), |p| {
        narrowed(p).map(|(typed, generic)| (Some(typed), generic))
    })?;
    let sum = u64::from(base[gx_prog::spell::GENERIC]) + x + tax + u64::from(per_generic);
    let wide = WidePips::with_generic(base, u16::try_from(sum).map_err(|_| pool_stall(sum))?);
    let addl = cx.read(at + ADDL_AT, 2) as u16;
    // 702.120a: a surcharge for each chosen mode past the first joins the
    // additional costs (a spell that is not modal pays one test).
    let more = modes::surcharge(cx.g, cx.env.derive.prog, spell, o);
    if addl == 0 && more.is_none() && per.is_none() && extra_addl == [0; 8] {
        cost::total_wide(&wide, &[spell.additional], &inc, (&only, &red))
    } else {
        let prog = cx.env.derive.prog;
        let kicks = kick::sum(cx.g, prog, o.slot, addl);
        let more = more.unwrap_or([0; 8]);
        let per = per.unwrap_or([0; 8]);
        // CR 601.2b, 118.8: the mana a required cost's choice took.
        let chosen = super::required_cost::pips(cx.g, prog, o.slot, addl);
        cost::total_wide(
            &wide,
            &[spell.additional, kicks, more, chosen, per, extra_addl],
            &inc,
            (&only, &red),
        )
    }
    .map(Some)
    .ok_or_else(|| pool_stall(u64::from(u16::MAX) + 1))
}

/// The base `b` of spell `o`, unchanged. The wrong engine (point
/// `alt-cost-compulsory`) pays a card's alternative cost wherever it is cast,
/// its hand included (CR 118.9b): `b` is the cost its flashback record names.
#[inline(always)]
fn compulsory<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    spell: &Spell<'_>,
    b: &mut Pips,
) {
    if !gx_state::mutant::on("alt-cost-compulsory") {
        return;
    }
    let prog = cx.env.derive.prog;
    let Some((card, face)) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| (s.card, s.face))
    else {
        return;
    };
    if let Some(c) = gx_view::chars::casting_active(prog, card, face).find(|c| c.flashback()) {
        *b = c.cost(spell.cost);
    }
}

/// `t` with `n` more generic (the commander tax, CR 903.8, 601.2f).
pub(super) fn with_generic(mut t: Pips, n: u8) -> Pips {
    if let Some(g) = t.get_mut(gx_prog::spell::GENERIC) {
        *g = g.saturating_add(n);
    }
    t
}
