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
use crate::replace::{self as repl, Chosen, DECLINE, ReplError, Rows};

/// Upper bound on distinct shield entries in a store (eight-seat shield pool).
const MAX_SHIELDS: usize = gx_state::store::n8::S / 16;

/// Whether any prevention shield row is currently allocated in `g`.
fn any_shield<G: gx_view::derive::Source + ?Sized>(g: &G) -> bool {
    let f = g.facts();
    !crate::control::step::none_used(f.shields_free, f.shields.len())
}

pub(super) fn cand_of<G: EmitStore>(g: &mut G, f: FrameRef) -> Bits {
    let r = g.regions();
    let o = Off::at(r.slots.len());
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

/// The legal list in canonical (strictly ascending) order:
/// 1. `CHOOSE | i` for each candidate that applies without an amount split,
/// 2. `CHOOSE | (DECLINE | i)` for each optional candidate or contested shield
///    (CR 614.1, 615.7),
/// 3. `CHOOSE | (i | a << 16)` for `a in 1..=m` for each contested finite
///    shield whose cap `m = min(left, row_amount)` fits in `1..=255` (CR 615.7;
///    above 255 no amount codes are listed and the shield applies greedily).
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _kind: DecisionKind,
    sink: &mut Sink,
) {
    let cand = cand_of(cx.g, f);
    if !any_shield(&*cx.g) {
        enumerate_plain(cx, cand, sink);
        return;
    }
    enumerate_shielded(cx, f, cand, sink);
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
    cand: Bits,
    sink: &mut Sink,
) {
    if !push_all_apply(cand, sink) {
        return;
    }
    // A view that cannot be pulled offers no declines; `answer` meets the
    // same error, so nothing is lost by leaving them out here.
    if repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .is_err()
    {
        return;
    }
    let Ok(idx) = repl_index::read(&*cx.d) else {
        return;
    };
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if idx.entry(i).flags() & flags::OPTIONAL != 0
            && !sink.push(code(class::CHOOSE, u32::from(DECLINE | i as u16)))
        {
            return;
        }
    }
}

/// Shield-aware listing: contested finite shields with `1 <= m <= 255` omit
/// the plain apply code and list `DECLINE | i` followed by `i | a << 16` for
/// `a in 1..=m` so the whole list stays strictly ascending.
#[cold]
fn enumerate_shielded<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    cand: Bits,
    sink: &mut Sink,
) {
    if repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .is_err()
    {
        push_all_apply(cand, sink);
        return;
    }
    let Ok(mut rows) = repl::take_rows(&mut cx.env.derive.work) else {
        push_all_apply(cand, sink);
        return;
    };
    enumerate_shielded_with(cx, f, cand, &mut rows, sink);
    cx.env.derive.work.put_repl(rows.into_buf());
}

fn enumerate_shielded_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    cand: Bits,
    rows: &mut Rows<'_>,
    sink: &mut Sink,
) {
    let at = load(cx, f, rows).map_or(usize::MAX, |(_, c)| c);
    let dv: &G::Derived = &*cx.d;
    let Ok(idx) = repl_index::read(dv) else {
        return;
    };
    let ch = dv.view();
    let mut declines = repl_index::EMPTY;
    let mut splits = [(0u16, 0u8); MAX_SHIELDS];
    let mut n_splits = 0usize;
    let mut max_amount = 0u8;
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let (split, decline) = classify_candidate(&mut *cx.g, &idx, &ch, rows, at, i);
        if decline {
            repl_index::insert(&mut declines, i);
        }
        if let Some(cap) = split {
            if let Some(slot) = splits.get_mut(n_splits) {
                *slot = (i as u16, cap);
                n_splits += 1;
                max_amount = max_amount.max(cap);
            }
        } else if !sink.push(code(class::CHOOSE, i as u32)) {
            return;
        }
    }
    if !push_declines(declines, sink) {
        return;
    }
    push_split_amounts(splits.get(..n_splits).unwrap_or(&[]), max_amount, sink);
}

fn classify_candidate<G: EmitStore + gx_view::derive::Source + ?Sized>(
    g: &mut G,
    idx: &repl_index::ReplIndex<'_>,
    ch: &gx_view::derive::View<'_>,
    rows: &Rows<'_>,
    at: usize,
    i: usize,
) -> (Option<u8>, bool) {
    let e = idx.entry(i);
    let is_shield = e.shield != repl_index::NIL && at < rows.n;
    let split = if is_shield {
        repl::shield_split_max(g, idx, ch, rows, at, i)
    } else {
        None
    };
    let decline = e.flags() & flags::OPTIONAL != 0
        || (is_shield && (split.is_some() || repl::shield_contested(g, idx, ch, rows, at, i)));
    (split, decline)
}

fn push_split_amounts(splits: &[(u16, u8)], max_amount: u8, sink: &mut Sink) {
    for a in 1..=max_amount {
        for &(i, cap) in splits {
            if a <= cap && !sink.push(code(class::CHOOSE, u32::from(i) | u32::from(a) << 16)) {
                return;
            }
        }
    }
}

/// Checks `chosen` (an entry, or [`DECLINE`] with one, plus optional split
/// amount) against the frame's candidates before anything is written: the
/// entry must be a candidate, only an optional entry or contested shield can
/// be declined, and an amount is accepted iff the entry is a splittable
/// contested finite shield with `amount in 1..=m` (07 "Replace frame step",
/// CR 615.7).
pub(super) fn check_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    chosen: Chosen,
) -> Result<(), act::ActError> {
    let i = usize::from(chosen.entry & !DECLINE);
    if !repl_index::has(&cand_of(cx.g, f), i) {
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
        if chosen.amount != 0 || (decline && e.flags() & flags::OPTIONAL == 0) {
            return Err(act::ActError::Replace(ReplError::NotCandidate(
                chosen.entry,
            )));
        }
        return Ok(());
    }
    check_shield_entry(cx, f, i, chosen)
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
    if chosen.entry & DECLINE != 0 {
        let e = idx.entry(i);
        if e.flags() & flags::OPTIONAL == 0
            && !repl::shield_contested(&mut *cx.g, &idx, &ch, rows, at, i)
        {
            return Err(act::ActError::Replace(ReplError::NotCandidate(
                chosen.entry,
            )));
        }
        return Ok(());
    }
    let ok = match repl::shield_split_max(&mut *cx.g, &idx, &ch, rows, at, i) {
        Some(m) => chosen.amount != 0 && chosen.amount <= m,
        None => chosen.amount == 0,
    };
    if !ok {
        return Err(act::ActError::Replace(ReplError::NotCandidate(
            chosen.entry,
        )));
    }
    Ok(())
}
