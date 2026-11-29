//! The `Replace` frame after a departure (13 "Leave", CR 800.4a, 616.1,
//! 614.5): the rows that cannot happen any more drop, the rest keep their
//! applied sets, moved to the new entry numbers (07 "Entry numbering"), and
//! phase 1 runs again from the cursor. Run on a departure only.

use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::repl_index::{self, Bits};

use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use super::{carry_on, load, step_error};
use crate::replace::{self as repl, Rows};

/// The entries the open frame's applied sets name, keyed by what survives a
/// renumbering: (source ObjRef, shield row, place among the source's
/// entries), read in the numbering before a departure (07 "Entry
/// numbering"). The rebuild after the departure finds each key's new
/// number, so an entry that applied to a row never applies to it again
/// (CR 614.5). Read from the index before the departure batch, since the
/// batch renumbers it; nothing is added to the frame.
pub(in crate::control) struct Keys {
    key: [u64; repl_index::MAX_E],
    set: Bits,
}

impl Keys {
    /// No frame open: nothing to translate.
    pub(in crate::control) const NONE: Self = Self {
        key: [0; repl_index::MAX_E],
        set: repl_index::EMPTY,
    };

    /// The keys of the top frame's applied sets when it is a `Replace`
    /// frame whose choice is pending, else none. On a departure only.
    pub(in crate::control) fn before<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<Self, StepError> {
        let mut k = Self::NONE;
        let Some(d) = cx.decision()? else {
            return Ok(k);
        };
        let Some(f) = cx
            .top()
            .filter(|t| t.at == d.frame && t.kind == FrameKind::Replace)
        else {
            return Ok(k);
        };
        let mut rows = Rows::EMPTY;
        load(cx, f, &mut rows)?;
        let env = &mut *cx.env;
        let idx = repl_index::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
            .map_err(super::super::derive_error)?;
        for a in rows.applied.iter().take(rows.n) {
            let mut m = *a;
            while let Some(i) = repl_index::first(&m) {
                repl_index::remove(&mut m, i);
                if let Some(x) = k.key.get_mut(i) {
                    *x = key_of(&idx, i);
                    repl_index::insert(&mut k.set, i);
                }
            }
        }
        Ok(k)
    }
}

/// Entry `i`'s [`Keys`] key: its source, its shield row and how many
/// entries of that source and row come right before it (a source's entries
/// are consecutive, 07 "Entry numbering").
fn key_of(idx: &repl_index::ReplIndex<'_>, i: usize) -> u64 {
    let e = idx.entry(i);
    let same = |j: &usize| {
        let o = idx.entry(*j);
        o.source == e.source && o.shield == e.shield
    };
    let place = (0..i).rev().take_while(same).count() as u64;
    u64::from(e.source) << 32 | u64::from(e.shield) << 16 | place
}

/// Whether row `ev` cannot happen after a departure (CR 800.4a): what it
/// affects ceased to exist, or it happens to a seat that left. A seat's
/// turn and steps go on without it (800.4j), so those rows are kept.
fn gone<G: EmitStore>(g: &mut G, ev: &Event, live: u8) -> bool {
    use gx_state::event::EventKind as K;
    let left = |s: u8| live & 1u8.checked_shl(u32::from(s)).unwrap_or(0) == 0;
    match repl::affected(ev) {
        repl::Affected::Obj(v) => {
            gx_state::store::resolve(g.regions().slots, gx_state::store::ObjRef::from_u32(v))
                .is_none()
        }
        repl::Affected::Seat(s) => {
            left(s) && !matches!(ev.event_kind(), Some(K::TurnBegin | K::StepBegin))
        }
        repl::Affected::Created(s) => left(s),
        repl::Affected::Nothing => false,
    }
}

/// CR 800.4a, 616.1, 614.5: the open frame `f` (the top frame) after seats
/// left the game, whoever was choosing. Each row that cannot happen any more
/// ([`gone`]) is dropped; every other row is kept, its applied set moved to
/// the new entry numbers by `keys` (the leavers' objects left the index, 07
/// "Entry numbering"). Phase 1 then runs again from the cursor: its
/// candidates and decider are found again from the store, so a live
/// decider is asked again in the new numbers, a row whose controller left
/// goes to its controller now, and the next choice is posed or the batch
/// finishes.
pub(in crate::control) fn rebuilt<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    keys: &Keys,
) -> Result<(), StepError> {
    let mut rows = Rows::EMPTY;
    let (batch, mut cursor) = load(cx, f, &mut rows)?;
    let live = cx.live_mask();
    let mut i = 0;
    while let Some(ev) = rows.ev.get(i).filter(|_| i < rows.n).copied() {
        if gone(cx.g, &ev, live) {
            rows.remove(i);
            cursor -= usize::from(i < cursor);
        } else {
            i += 1;
        }
    }
    translate(cx, &mut rows, keys)?;
    let run = |cx: &mut Ctx<'_, '_, J, L, G, C>, rows: &mut Rows| {
        let env = &mut *cx.env;
        let next = repl::phase1(&mut *cx.g, &mut *cx.d, &mut env.derive, rows, cursor, None)?;
        carry_on(cx, rows, batch, next)
    };
    match run(cx, &mut rows) {
        Ok(acted) => super::super::sba::resumed(cx, acted),
        Err(e) => Err(step_error(e, f)),
    }
}

/// Moves every row's applied set from the numbers `keys` was read in to the
/// index's numbers now; an entry whose key is gone (its source left) drops.
fn translate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &mut Rows,
    keys: &Keys,
) -> Result<(), StepError> {
    let mut to = [u16::MAX; repl_index::MAX_E];
    if !repl_index::is_empty(&keys.set) {
        let env = &mut *cx.env;
        let idx = repl_index::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
            .map_err(super::super::derive_error)?;
        let mut live = idx.live();
        while let Some(j) = repl_index::first(&live) {
            repl_index::remove(&mut live, j);
            let key = key_of(&idx, j);
            let mut m = keys.set;
            while let Some(i) = repl_index::first(&m) {
                repl_index::remove(&mut m, i);
                if keys.key.get(i) == Some(&key)
                    && let Some(t) = to.get_mut(i)
                {
                    *t = j as u16;
                }
            }
        }
    }
    for a in rows.applied.iter_mut().take(rows.n) {
        let mut m = *a;
        *a = repl_index::EMPTY;
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            if let Some(&j) = to.get(i).filter(|&&j| j != u16::MAX) {
                repl_index::insert(a, usize::from(j));
            }
        }
    }
    Ok(())
}
