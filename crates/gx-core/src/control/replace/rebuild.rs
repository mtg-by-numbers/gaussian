//! The `Replace` frame after a departure (13 "Leave", CR 800.4a, 616.1,
//! 614.5): the rows that cannot happen any more drop, the rest keep their
//! applied sets, moved to the new entry numbers (07 "Entry numbering"), and
//! phase 1 runs again from the cursor. Run on a departure only.

use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::repl_index::{self, Bits};

use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use super::{carry_on, load, step_error};
use crate::replace::{self as repl, MAX_ROWS, Rows};

/// Words of the per-row bit set of [`Keys`].
const HELD_WORDS: usize = MAX_ROWS.div_ceil(64);

/// The entries the open frame's applied sets name, keyed by what survives a
/// renumbering: what the entry is (source ObjRef, shield row, routine,
/// kind, qualifier, class and flags) and its place among the equal entries
/// of its source ([`key_of`]), read in the numbering before a departure (07
/// "Entry numbering"). The rebuild after the departure finds each key's new
/// number, so an entry that applied to a row never applies to it again
/// (CR 614.5). Read from the index before the departure batch, since the
/// batch renumbers it; nothing is added to the frame.
pub(in crate::control) struct Keys {
    key: [u128; repl_index::MAX_E],
    set: Bits,
    /// Bit `i`: row `i` of the frame had every operand live before the
    /// departure (`act::entering::resolves`, [`Regions::operands_resolve`]
    /// but for rows naming the object a move makes), so a row that does not
    /// now lost one in it; a row that did not was read through last-known
    /// information and stays.
    held: [u64; HELD_WORDS],
}

impl Keys {
    /// No frame open: nothing to translate.
    const NONE: Self = Self {
        key: [0; repl_index::MAX_E],
        set: repl_index::EMPTY,
        held: [0; HELD_WORDS],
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
        for i in 0..rows.n {
            // An `Attach` or `AddCounters` naming the object a move makes
            // reads that move (`act::entering::resolves`, CR 608.3c, 614.1c).
            if crate::act::entering::resolves(cx.g, rows.rows(), i)
                && let Some(w) = k.held.get_mut(i / 64)
            {
                *w |= 1 << (i % 64);
            }
        }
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

/// Entry `i`'s [`Keys`] key: what the entry is ([`ident`]) and how many
/// entries with the same identity come before it among its source's and
/// shield row's (a source's entries are consecutive, 07 "Entry numbering"),
/// so two identical definitions still pair off in order. A departure that
/// adds or removes another entry of the source (an ended effect gives back
/// its abilities, CR 800.4a; a commander's 903.9b rules entry appears or
/// goes) moves no key, so no applied bit lands on another entry (CR 614.5).
/// The bits below [`PLACE`] hold the place.
fn key_of(idx: &repl_index::ReplIndex<'_>, i: usize) -> u128 {
    let me = ident(&idx.entry(i));
    let place = (0..i)
        .rev()
        .map(|j| ident(&idx.entry(j)))
        .take_while(|o| o >> SOURCE_SHIELD == me >> SOURCE_SHIELD)
        .filter(|&o| o == me)
        .count();
    // At most `MAX_E` entries: the place fits its `PLACE` bits.
    me | place as u128
}

/// Bits of a key below its identity: the place among equal identities.
const PLACE: u32 = 16;
const _: () = assert!(repl_index::MAX_E < 1 << PLACE);

/// Bit of a key where its source and shield row start.
const SOURCE_SHIELD: u32 = 80;

/// What entry `e` is, above the [`PLACE`] bits: its source (bits 96..128)
/// and shield row (80..96), routine (64..80), event kind (56..64),
/// qualifier (48..56) and its class and flags byte (40..48; the flags carry
/// the 903.9b `RULES` marker).
fn ident(e: &gx_state::store::d07_replacement::ReplEntry) -> u128 {
    u128::from(e.source) << 96
        | u128::from(e.shield) << SOURCE_SHIELD
        | u128::from(e.routine) << 64
        | u128::from(e.kind) << 56
        | u128::from(e.qualifier) << 48
        | u128::from(e.class() | e.flags() << 3) << 40
}

/// Whether `r` is a row `advance` staged from the final `DamageDealt` row
/// `d` (CR 120.3): the damage marked on or counters put on the recipient, the
/// life lost or poison counter of a seat, the source's lifelink gain.
fn result_of(d: &Event, r: &Event) -> bool {
    use gx_state::event::{EventKind as K, SEAT_NONE};
    match r.event_kind() {
        Some(K::MarkDamage) => r.a == d.b && r.b == d.a,
        Some(K::AddCounters | K::RemoveCounters) => {
            if r.seat() == SEAT_NONE {
                r.a == d.b
            } else {
                u32::from(r.seat()) == d.b
            }
        }
        Some(K::LoseLife) => u32::from(r.seat()) == d.b && r.a == d.a,
        Some(K::GainLife) => r.a == d.a,
        _ => false,
    }
}

/// Whether row `at` of `rows` is a `SeatLeaves` with no seat left to leave
/// (CR 800.4a: a seat that left no longer leaves again). The seats of its
/// mask that have left are cleared; a row left with seats keeps them.
fn leaves_gone(rows: &mut Rows, at: usize, live: u8) -> bool {
    let Some(ev) = rows
        .ev
        .get_mut(at)
        .filter(|e| e.event_kind() == Some(EventKind::SeatLeaves))
    else {
        return false;
    };
    let kept = ev.b & u32::from(live);
    *ev = ev.with_b(kept);
    kept == 0
}

/// Whether row `at` of `rows` cannot happen after a departure (CR
/// 800.4a): what it affects ceased to exist, or it happens to a seat that
/// left. A seat's turn and steps go on without it (800.4j), so those rows
/// are kept.
fn gone<G: EmitStore>(g: &mut G, rows: &Rows, at: usize, live: u8) -> bool {
    let left = |s: u8| live & 1u8.checked_shl(u32::from(s)).unwrap_or(0) == 0;
    let Some(ev) = rows.ev.get(at) else {
        return false;
    };
    match repl::affected(ev) {
        // An `Attach` or `AddCounters` may name the object the nearest move
        // of its slot makes, which does not exist yet: `resolves` decides
        // it, through `Regions::makes` (the one definition, CR 608.3c, 614.1c).
        _ if crate::act::entering::names_made(g, rows.rows(), at) => false,
        repl::Affected::Obj(v) => {
            gx_state::store::resolve(g.regions().slots, gx_state::store::ObjRef::from_u32(v))
                .is_none()
        }
        repl::Affected::Seat(s) => {
            left(s)
                && !matches!(
                    ev.event_kind(),
                    Some(EventKind::TurnBegin | EventKind::StepBegin)
                )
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
    super::super::sba::forget_left(cx, f.below)?;
    // `i` is the row looked at, `o` its number before any drop: the row of
    // `keys`' bits.
    let (mut i, mut o) = (0, 0);
    while let Some(ev) = rows.ev.get(i).filter(|_| i < rows.n).copied() {
        let lost = keys.held(o) && !crate::act::entering::resolves(cx.g, rows.rows(), i);
        o += 1;
        if !(lost || leaves_gone(&mut rows, i, live) || gone(cx.g, &rows, i, live)) {
            i += 1;
            continue;
        }
        let passed = i < cursor;
        rows.remove(i);
        cursor -= usize::from(passed);
        // A dropped damage row takes the rows staged from it (CR 120.3,
        // 702.15b): a lifelink gain, marked damage, a life loss.
        while passed && ev.event_kind() == Some(EventKind::DamageDealt) {
            let Some(r) = rows.ev.get(i).filter(|_| i < rows.n) else {
                break;
            };
            if !result_of(&ev, r) {
                break;
            }
            rows.remove(i);
            cursor -= usize::from(i < cursor);
            o += 1;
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

impl Keys {
    /// Whether row `i` had every operand live before the departure.
    fn held(&self, i: usize) -> bool {
        self.held
            .get(i / 64)
            .is_some_and(|w| w & (1 << (i % 64)) != 0)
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
