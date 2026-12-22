//! Legal-list enumeration and candidate validation for the `Replace` frame
//! (CR 614.1, 615.7, 616.1; 07 "Replace frame step", "Shields").

use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer as _;
use gx_view::repl_index::{self, Bits, flags};

use super::super::{Ctx, DecisionKind, FrameRef, GameStore, StepError};
use super::{Off, load};
use crate::act;
use crate::legal::{Sink, class, code};
use crate::replace::{self as repl, Chosen, DECLINE, Reads, ReplError, Rows};
use gx_view::repl_index::chance;

/// Upper bound on distinct shield entries in a store (eight-seat shield pool).
const MAX_SHIELDS: usize = gx_state::store::n8::S / 16;

/// Whether any prevention shield row is currently allocated in `g`.
fn any_shield<G: gx_view::derive::Source + ?Sized>(g: &G) -> bool {
    let f = g.facts();
    !crate::control::step::none_used(f.shields_free, f.shields.len())
}

pub(super) fn cand_of<G: EmitStore>(g: &mut G, f: FrameRef) -> Bits {
    let r = g.regions();
    let o = Off::at(G::SLOTS);
    let at = f.at as usize + o.cand();
    r.frames
        .get(at..at + o.sets)
        .map_or(repl_index::EMPTY, repl_index::from_bytes)
}

/// The candidates the open frame `f` offers (the entries of its legal list,
/// ascending; optional ones and contested shields can also be declined, see
/// [`enumerate`]).
pub fn choices<G: EmitStore>(g: &mut G, f: FrameRef) -> Bits {
    cand_of(g, f)
}

/// Whether the open `Replace` frame `f` also offers [`repl::OWN_ENTRY`] (CR 614.1c, 616.1e).
pub fn has_own_cand<G: EmitStore>(g: &mut G, f: FrameRef) -> bool {
    let at = f.at as usize + Off::at(G::SLOTS).chosen();
    g.regions()
        .frames
        .get(at)
        .is_some_and(|&b| b & super::OWN_CAND as u8 != 0)
}

/// The legal list in canonical (strictly ascending) order:
/// 1. `CHOOSE | i` for each candidate that applies without an amount split,
/// 2. `CHOOSE | (DECLINE | i)` for each optional candidate or contested shield
///    whose remaining amount can still be absorbed by later rows (CR 614.1, 615.7),
/// 3. `CHOOSE | (i | a << 16)` for `a in min_a..=max_a` for each contested finite
///    shield whose cap `max_a = min(left, row_amount)` fits in `1..=255` (CR 615.7;
///    above 255 no amount codes are listed and the shield applies greedily).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let cand = cand_of(cx.g, f);
    if !any_shield(&*cx.g) {
        return enumerate_plain(cx, f, cand, sink);
    }
    enumerate_shielded(cx, f, cand, sink)
}

fn push_all_apply(cand: Bits, sink: &mut Sink) -> bool {
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if !sink.push(code(class::CHOOSE, i as u32)) {
            return false;
        }
    }
    true
}

pub(super) fn is_chance<G: EmitStore>(g: &mut G, f: FrameRef) -> bool {
    super::decode::cursor_event(g, f)
        .is_some_and(|e| e.kind == gx_state::event::EventKind::Chance as u8)
}

fn push_declines(declines: Bits, sink: &mut Sink) -> bool {
    let mut d = declines;
    while let Some(i) = repl_index::first(&d) {
        repl_index::remove(&mut d, i);
        if !sink.push(code(class::CHOOSE, u32::from(DECLINE | i as u16))) {
            return false;
        }
    }
    true
}

/// Fast path when no prevention shield exists in the game: apply codes then
/// optional declines, with no frame row decode.
fn enumerate_plain<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    cand: Bits,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let ch = cx.env.derive.prog.has_chance_rows() && is_chance(cx.g, f);
    if !ch && !push_all_apply(cand, sink) {
        return Ok(());
    }
    if !ch && has_own_cand(cx.g, f) && !sink.push(code(class::CHOOSE, u32::from(repl::OWN_ENTRY))) {
        return Ok(());
    }
    // A view-pool stall reaches `step`/`apply` counted, never a truncated list (D5).
    repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .map_err(crate::control::derive_error)?;
    if ch {
        let seat = cx.read(f.at as usize + Off::at(G::SLOTS).decider(), 1) as u8;
        if !repl::chance::enumerate_apply(cx, seat, cand, sink)? {
            return Ok(());
        }
    }
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = repl_index::read(&*cx.d)
            .map_err(crate::control::derive_error)?
            .entry(i);
        if (e.flags() & flags::OPTIONAL != 0 || against_protection(cx, f, &e)?)
            && !sink.push(code(class::CHOOSE, u32::from(DECLINE | i as u16)))
        {
            return Ok(());
        }
    }
    Ok(())
}

/// Whether static prevention `e` of the open frame `f` is ordered against the
/// protection of the permanent its row damages (CR 616.1, 702.16e): it can
/// then be declined, which is protection first. A shield is the shielded
/// listing's ([`classify_candidate`]).
#[cold]
#[inline(never)]
fn against_protection<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: &gx_state::store::d07_replacement::ReplEntry,
) -> Result<bool, StepError> {
    if e.shield != repl_index::NIL || !repl::protection::matters(e) {
        return Ok(false);
    }
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| super::step_error(act::ActError::Replace(e), f))?;
    let out = load(cx, f, &mut rows).map(|(_, at)| {
        let dv: &G::Derived = &*cx.d;
        repl::protection::contests(&mut *cx.g, cx.env.derive.prog, &dv.view(), rows.rows(), at)
    });
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

/// Shield-aware listing: contested finite shields with `1 <= max_a <= 255` omit
/// the plain apply code, list `DECLINE | i` only when later rows can absorb the
/// remaining shield, and list `i | a << 16` for `a in min_a..=max_a` so the
/// whole list stays strictly ascending.
#[cold]
fn enumerate_shielded<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    cand: Bits,
    sink: &mut Sink,
) -> Result<(), StepError> {
    repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .map_err(crate::control::derive_error)?;
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| super::step_error(act::ActError::Replace(e), f))?;
    let out = enumerate_shielded_with(cx, f, cand, &mut rows, sink);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

fn enumerate_shielded_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    cand: Bits,
    rows: &mut Rows<'_>,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + Off::at(G::SLOTS).decider(), 1) as u8;
    if !repl::chance::list_mana(cx, seat, cand, sink)? {
        return Ok(());
    }
    let at = load(cx, f, rows).map_or(usize::MAX, |(_, c)| c);
    let dv: &G::Derived = &*cx.d;
    let idx = repl_index::read(dv).map_err(crate::control::derive_error)?;
    let ch = dv.view();
    let mut declines = repl_index::EMPTY;
    let mut splits = [(0u16, 0u8, 0u8); MAX_SHIELDS];
    let mut n_splits = 0usize;
    let mut max_amount = 0u8;
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let (split, decline) =
            classify_candidate(&mut *cx.g, cx.env.derive.prog, &idx, &ch, rows, at, i);
        if decline {
            repl_index::insert(&mut declines, i);
        }
        if let Some((min_a, max_a)) = split {
            if let Some(slot) = splits.get_mut(n_splits) {
                *slot = (i as u16, min_a, max_a);
                n_splits += 1;
                max_amount = max_amount.max(max_a);
            }
        } else if repl::chance::mana_pays(cx.g, seat, chance::mana_cost(&idx.entry(i)))
            && !sink.push(code(class::CHOOSE, i as u32))
        {
            return Ok(());
        }
    }
    if has_own_cand(cx.g, f) && !sink.push(code(class::CHOOSE, u32::from(repl::OWN_ENTRY))) {
        return Ok(());
    }
    if !push_declines(declines, sink) {
        return Ok(());
    }
    push_split_amounts(splits.get(..n_splits).unwrap_or(&[]), max_amount, sink);
    Ok(())
}

fn classify_candidate<G: EmitStore + gx_view::derive::Source + ?Sized>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    idx: &repl_index::ReplIndex<'_>,
    ch: &gx_view::derive::View<'_>,
    rows: &Rows<'_>,
    at: usize,
    i: usize,
) -> (Option<(u8, u8)>, bool) {
    let e = idx.entry(i);
    let is_shield = e.shield != repl_index::NIL && at < rows.n;
    // CR 616.1, 702.16e: protection prevents the row, so another prevention of
    // it is applied or declined (protection first), never split.
    if repl::protection::matters(&e) && repl::protection::contests(g, prog, ch, rows.rows(), at) {
        return (None, true);
    }
    let sc = is_shield
        .then(|| repl::shield_choice(&mut Reads { g, prog }, idx, ch, rows, at, i))
        .flatten();
    let split = sc.and_then(|s| s.split);
    let decline = e.flags() & flags::OPTIONAL != 0 || sc.is_some_and(|s| s.can_decline);
    (split, decline)
}

fn push_split_amounts(splits: &[(u16, u8, u8)], max_amount: u8, sink: &mut Sink) {
    for a in 1..=max_amount {
        for &(i, min_a, max_a) in splits {
            if a >= min_a
                && a <= max_a
                && !sink.push(code(class::CHOOSE, u32::from(i) | u32::from(a) << 16))
            {
                return;
            }
        }
    }
}

/// Checks `chosen` (an entry, or [`DECLINE`] with one, plus optional split
/// amount) against the frame's candidates before anything is written: the
/// entry must be a candidate, only an optional entry or declinable contested
/// shield can be declined, and an amount is accepted iff the entry is a
/// splittable contested finite shield with `amount in min_a..=max_a`
/// (07 "Replace frame step", CR 615.7).
#[cold]
#[inline(never)]
fn check_own_entry<G: EmitStore>(
    g: &mut G,
    f: FrameRef,
    chosen: Chosen,
) -> Result<(), act::ActError> {
    if !has_own_cand(g, f) {
        return Err(act::ActError::Frame(StepError::OutOfRange));
    }
    (chosen.amount == 0)
        .then_some(())
        .ok_or(act::ActError::Replace(ReplError::NotCandidate(
            chosen.entry,
        )))
}

pub(super) fn check_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    chosen: Chosen,
) -> Result<(), act::ActError> {
    let i = usize::from(chosen.entry & !DECLINE);
    if !repl_index::has(&cand_of(cx.g, f), i) {
        if chosen.entry == repl::OWN_ENTRY {
            return check_own_entry(cx.g, f, chosen);
        }
        return Err(act::ActError::Frame(StepError::OutOfRange));
    }
    let decline = chosen.entry & DECLINE != 0;
    if decline && chosen.amount != 0 {
        return Err(act::ActError::Replace(ReplError::NotCandidate(
            chosen.entry,
        )));
    }
    if !any_shield(&*cx.g) {
        if chosen.amount != 0 {
            return Err(act::ActError::Replace(ReplError::NotCandidate(
                chosen.entry,
            )));
        }
        if !decline {
            return Ok(());
        }
    }
    repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .map_err(|e| act::ActError::Replace(ReplError::Derive(e)))?;
    let e = repl_index::read(&*cx.d)
        .map_err(|e| act::ActError::Replace(ReplError::Derive(e)))?
        .entry(i);
    if e.shield == repl_index::NIL {
        let refused = decline
            && e.flags() & flags::OPTIONAL == 0
            && !against_protection(cx, f, &e).map_err(act::ActError::Frame)?;
        if chosen.amount != 0 || refused {
            return Err(act::ActError::Replace(ReplError::NotCandidate(
                chosen.entry,
            )));
        }
        return Ok(());
    }
    check_shield_entry(cx, f, i, chosen)
}

/// The generic mana a paid die modifier costs (CR 706.2a) and whether the frame holds a chance
/// event; refuses an entry whose cost the decider cannot pay. `(0, false)` for any other frame.
pub(super) fn chance_cost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    chosen: Chosen,
) -> Result<(u16, bool), act::ActError> {
    if !is_chance(cx.g, f) {
        return Ok((0, false));
    }
    let derive = |e| act::ActError::Replace(ReplError::Derive(e));
    repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .map_err(derive)?;
    let e = repl_index::read(&*cx.d)
        .map_err(derive)?
        .entry(usize::from(chosen.entry & !DECLINE));
    let cost = chance::mana_cost(&e) * u16::from(chosen.entry & DECLINE == 0);
    let seat = cx.read(f.at as usize + Off::at(G::SLOTS).decider(), 1) as u8;
    if !repl::chance::mana_pays(cx.g, seat, cost) {
        return Err(act::ActError::Replace(ReplError::NotCandidate(
            chosen.entry,
        )));
    }
    Ok((cost, true))
}

#[cold]
fn check_shield_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    i: usize,
    chosen: Chosen,
) -> Result<(), act::ActError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work)?;
    let out = check_shield_with(cx, f, i, chosen, &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

fn check_shield_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    i: usize,
    chosen: Chosen,
    rows: &mut Rows<'_>,
) -> Result<(), act::ActError> {
    let (_, at) = load(cx, f, rows).map_err(act::ActError::Frame)?;
    let dv: &G::Derived = &*cx.d;
    let idx = repl_index::read(dv).map_err(|e| act::ActError::Replace(ReplError::Derive(e)))?;
    let ch = dv.view();
    if !repl::shield_answer_ok(
        &mut Reads {
            g: &mut *cx.g,
            prog: cx.env.derive.prog,
        },
        &idx,
        &ch,
        rows,
        at,
        i,
        chosen,
    ) {
        return Err(act::ActError::Replace(ReplError::NotCandidate(
            chosen.entry,
        )));
    }
    Ok(())
}
