//! The `Replace` frame after a departure (13 "Leave", CR 800.4a, 616.1,
//! 614.5): the rows that cannot happen any more drop, the rest keep their
//! applied sets, moved to the new entry numbers (07 "Entry numbering"), and
//! phase 1 runs again from the cursor. Run on a departure only.

use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d07_replacement::ReplEntry;
use gx_view::repl_index::{self, Bits};

use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError, replace_size};
use super::{Frame, MAX_PAY, MAX_RUNS, Off, RUN_LEN, RUN_SET, carry_on, load, stall, step_error};
use crate::replace::{self as repl, MAX_ROWS, Rows};

/// Words of the per-row bit set of [`Keys`].
const HELD_WORDS: usize = MAX_ROWS.div_ceil(64);

/// Reads the open frame's runs into `rows` and unions their applied sets
/// without writing `Scratch`'s payload staging (loaded later by [`rebuilt`]).
fn load_runs_before(
    frame: &Frame<'_>,
    o: &Off,
    rows: &mut Rows<'_>,
    cursor: usize,
    staging_len: usize,
) -> Result<Bits, StepError> {
    let m = usize::from(frame.u8_at(o.runs())?);
    let p = usize::from(frame.u16_at(o.pay())?);
    let k = rows.n;
    if frame.len() != replace_size(o.s, k, m, p) || m > MAX_RUNS || p > MAX_PAY {
        return Err(StepError::BadFrame(frame.at()));
    }
    if staging_len < p {
        return Err(stall(p, staging_len));
    }
    let (mut union, mut next) = (repl_index::EMPTY, cursor + 1);
    for j in 0..m {
        let at = o.run(k, j);
        let first = usize::from(frame.u16_at(at)?);
        let len = usize::from(frame.u16_at(at + RUN_LEN)?);
        if first < next || len == 0 || first + len > k {
            return Err(StepError::BadFrame(frame.at()));
        }
        let set = frame.set(at + RUN_SET, o.sets)?;
        for (u, s) in union.iter_mut().zip(set.iter()) {
            *u |= *s;
        }
        for i in first..first + len {
            rows.set_applied(i, set)
                .map_err(|_| StepError::BadFrame(frame.at()))?;
        }
        next = first + len;
    }
    Ok(union)
}

/// Decodes the open `Replace` frame before a departure, collecting the union of
/// its cursor and run applied sets without writing `Scratch`'s payload staging.
fn load_before<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
) -> Result<Bits, StepError> {
    let r = cx.g.regions();
    let o = Off::at(r.slots.len());
    let frame = Frame::new(r.frames, f)?;
    let k = usize::from(frame.u16_at(o.count())?);
    let cursor = usize::from(frame.u16_at(o.cursor())?);
    if cursor >= k {
        return Err(StepError::BadFrame(f.at));
    }
    for b in frame.rows(o.rows(), k)? {
        rows.push(Event::from_bytes(b))
            .map_err(|_| StepError::BadFrame(f.at))?;
    }
    let applied = frame.set(o.applied(), o.sets)?;
    rows.set_applied(cursor, applied)
        .map_err(|_| StepError::BadFrame(f.at))?;
    let mut applied_union = load_runs_before(&frame, &o, rows, cursor, cx.env.staging.len())?;
    for (u, a) in applied_union.iter_mut().zip(applied.iter()) {
        *u |= *a;
    }
    rows.result = frame.u8_at(o.result())?;
    Ok(applied_union)
}

/// Keyed applied entries of the open `Replace` frame, in ascending old-index
/// order (and therefore monotonic in [`group_of`]).
pub(super) struct Entries {
    old: [u16; repl_index::MAX_E],
    key: [u128; repl_index::MAX_E],
    len: usize,
}

impl Entries {
    const EMPTY: Self = Self {
        old: [0; repl_index::MAX_E],
        key: [0; repl_index::MAX_E],
        len: 0,
    };

    fn push(&mut self, old: u16, key: u128) {
        if let (Some(o), Some(k)) = (self.old.get_mut(self.len), self.key.get_mut(self.len)) {
            *o = old;
            *k = key;
            self.len += 1;
        }
    }
}

/// The open `Replace` frame's keyed applied entries and live-operand mask,
/// read before a departure so [`rebuilt`] translates every applied set to the
/// post-departure entry numbers (07 "Entry numbering", CR 614.5). Each key
/// holds what the entry is (source ObjRef, shield row, routine, kind,
/// qualifier, class and flags) and its place among equal entries of its source
/// ([`PlaceTracker`]). `Scratch`'s replacement buffer is returned before the
/// departure batch runs (the departure batch may take phase 1 itself).
pub(in crate::control) struct Keys {
    pub(super) entries: Entries,
    pub(super) applied_union: Bits,
    /// Bit `i`: row `i` of the frame had every operand live before the
    /// departure (`act::entering::resolves`, [`Regions::operands_resolve`]
    /// but for rows naming the object a move makes), so a row that does not
    /// now lost one in it; a row that did not was read through last-known
    /// information and stays.
    held: [u64; HELD_WORDS],
}

/// Returns the `Replace` frame governed by top frame `f`: `f` itself when `f`
/// is a `Replace` frame, or the `Replace(ENTRY)` frame directly below `f` when
/// `f` is an entry-choice `Choose` (`TYPE` or `COLOUR`; CR 800.4a, 614.12).
pub(in crate::control) fn entry_replace_frame<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<FrameRef> {
    if f.kind == FrameKind::Replace {
        return Some(f);
    }
    if f.kind == FrameKind::Choose && super::choose::is_entry_choice(cx, f) {
        return cx.frame(f.below).filter(|g| {
            g.kind == FrameKind::Replace && matches!(g.pc, super::ENTRY | super::AHEAD)
        });
    }
    None
}

impl Keys {
    /// Keys the top frame's applied sets and live-operand mask when it is a
    /// `Replace` frame whose choice is pending (or an entry-choice `Choose`
    /// atop `Replace(ENTRY)`), else `None` without touching `Scratch`. On a
    /// departure only.
    pub(in crate::control) fn before<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<Option<Self>, StepError> {
        let Some(d) = cx.decision()? else {
            return Ok(None);
        };
        let Some(top) = cx.top().filter(|t| t.at == d.frame) else {
            return Ok(None);
        };
        let Some(f) = entry_replace_frame(cx, top) else {
            return Ok(None);
        };
        Self::for_frame(cx, f).map(Some)
    }

    /// Keys `Replace` frame `f`'s applied sets and live-operand mask right
    /// before a batch commits (a departure, or a `Replace` frame sitting above
    /// `f`).
    pub(super) fn for_frame<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        f: FrameRef,
    ) -> Result<Self, StepError> {
        let mut rows = repl::take_rows(&mut cx.env.derive.work)
            .map_err(|e| step_error(crate::act::ActError::Replace(e), f))?;
        let out = before_with(cx, f, &mut rows);
        cx.env.derive.work.put_repl(rows.into_buf());
        out
    }
}

fn before_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
) -> Result<Keys, StepError> {
    let applied_union = load_before(cx, f, rows)?;
    let mut held = [0u64; HELD_WORDS];
    for i in 0..rows.n {
        // An `Attach` or `AddCounters` naming the object a move makes
        // reads that move (`act::entering::resolves`, CR 608.3c, 614.1c).
        if crate::act::entering::resolves(cx.g, rows.rows(), i)
            && let Some(w) = held.get_mut(i / 64)
        {
            *w |= 1 << (i % 64);
        }
    }
    let entries = collect_entries(cx, &applied_union)?;
    Ok(Keys {
        entries,
        applied_union,
        held,
    })
}

/// Keys every live entry named in `applied_union` in ascending entry order,
/// using [`PlaceTracker`] so no backwards scan is needed.
fn collect_entries<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    applied_union: &Bits,
) -> Result<Entries, StepError> {
    let mut entries = Entries::EMPTY;
    if repl_index::is_empty(applied_union) {
        return Ok(entries);
    }
    let env = &mut *cx.env;
    let idx = repl_index::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
        .map_err(super::super::derive_error)?;
    let live_all = idx.live();
    let mut want = *applied_union;
    for (w, l) in want.iter_mut().zip(live_all.iter()) {
        *w &= *l;
    }
    if repl_index::is_empty(&want) {
        return Ok(entries);
    }
    let mut tracker = PlaceTracker::new();
    let mut m = live_all;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = idx.entry(i);
        let key = tracker.next_entry(&idx, i, &e, &live_all);
        if repl_index::has(&want, i) {
            repl_index::remove(&mut want, i);
            entries.push(i as u16, key);
            if repl_index::is_empty(&want) {
                break;
            }
        }
    }
    Ok(entries)
}

/// Incremental `place` counter for an ascending walk over `repl_index`
/// entries: tracks the current `(source, shield)` run and resets whenever
/// `(source, shield)` changes (07 "Entry numbering": a source's entries are
/// consecutive). Equal identities of one source pair off in order; a departure
/// that adds or removes another entry of the source moves no key (CR 614.5).
struct PlaceTracker {
    run_ss: Option<u64>,
    run_start: usize,
    last_id: u128,
    streak: u16,
    uniform: bool,
}

impl PlaceTracker {
    const fn new() -> Self {
        Self {
            run_ss: None,
            run_start: 0,
            last_id: 0,
            streak: 0,
            uniform: true,
        }
    }

    /// Key of live entry `j` (`e == idx.entry(j)`), given every earlier live
    /// entry of the same `(source, shield)` was already passed in ascending
    /// order.
    fn next_entry(
        &mut self,
        idx: &repl_index::ReplIndex<'_>,
        j: usize,
        e: &ReplEntry,
        live: &Bits,
    ) -> u128 {
        self.next_with(j, e, |r| repl_index::has(live, r).then(|| idx.entry(r)))
    }

    fn next_with(
        &mut self,
        j: usize,
        e: &ReplEntry,
        mut entry_at: impl FnMut(usize) -> Option<ReplEntry>,
    ) -> u128 {
        let me = ident(e);
        let ss = (me >> SOURCE_SHIELD) as u64;
        let place = if self.run_ss != Some(ss) {
            self.run_ss = Some(ss);
            self.run_start = j;
            self.last_id = me;
            self.streak = 1;
            self.uniform = true;
            0
        } else if self.uniform && me == self.last_id {
            let p = self.streak;
            self.streak = self.streak.saturating_add(1);
            p
        } else if self.uniform {
            self.uniform = false;
            self.last_id = me;
            0
        } else {
            (self.run_start..j)
                .filter(|&r| entry_at(r).is_some_and(|o| ident(&o) == me))
                .count() as u16
        };
        // At most `MAX_E` entries: the place fits its `PLACE` bits.
        me | u128::from(place)
    }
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
fn ident(e: &ReplEntry) -> u128 {
    u128::from(e.source) << 96
        | u128::from(e.shield) << SOURCE_SHIELD
        | u128::from(e.routine) << 64
        | u128::from(e.kind) << 56
        | u128::from(e.qualifier) << 48
        | u128::from(e.class() | e.flags() << 3) << 40
}

/// Monotonic group coordinate of a `repl_index` entry (07 "Entry numbering"):
/// slot entries (`0`, ascending slot) precede shield entries (`1`, ascending
/// shield row).
fn group_of(source: u32, shield: u16) -> (u8, u16) {
    if shield == repl_index::NIL {
        (0, ObjRef::from_u32(source).slot)
    } else {
        (1, shield)
    }
}

/// [`group_of`] decoded from a packed entry key.
fn group_of_key(key: u128) -> (u8, u16) {
    group_of((key >> 96) as u32, (key >> SOURCE_SHIELD) as u16)
}

/// Whether `r` is a row `advance` staged from the final `DamageDealt` row
/// `d` (CR 120.3): the damage marked on or counters put on the recipient, the
/// life lost or poison counter of a seat, the source's lifelink gain.
fn result_of(d: &Event, r: &Event) -> bool {
    use gx_state::event::EventKind as K;
    match r.event_kind() {
        Some(K::MarkDamage) => r.a == d.b && r.b == d.a,
        Some(K::AddCounters | K::RemoveCounters) => {
            if r.a != 0 {
                r.a == d.b
            } else {
                u32::from(r.seat()) == d.b
            }
        }
        Some(K::LoseLife) => u32::from(r.seat()) == d.b && r.a == d.a,
        Some(K::GainLife) => r.a == d.a,
        // The combat-damage seat record (D-M1S-1): one per source, so it is
        // that source's row's result. A dropped damage row takes it: the
        // record would name a source or a recipient that no longer deals.
        Some(K::LinkSet) => r.b as u16 == crate::marks::link::DAMAGE_SEAT && r.a == d.a,
        _ => false,
    }
}

/// Whether row `at` of `rows` is a `SeatLeaves` with no seat left to leave
/// (CR 800.4a: a seat that left no longer leaves again). The seats of its
/// mask that have left are cleared; a row left with seats keeps them.
fn leaves_gone(rows: &mut Rows<'_>, at: usize, live: u8) -> bool {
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
fn gone<G: EmitStore>(g: &mut G, rows: &Rows<'_>, at: usize, live: u8) -> bool {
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
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(crate::act::ActError::Replace(e), f))?;
    let out = rebuilt_with(cx, f, keys, &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    match out {
        Ok(acted) => super::super::sba::resumed(cx, acted),
        Err(e) => Err(e),
    }
}

fn rebuilt_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    keys: &Keys,
    rows: &mut Rows<'_>,
) -> Result<crate::act::Acted, StepError> {
    let (batch, mut cursor) = load(cx, f, rows)?;
    let live = cx.live_mask();
    super::super::sba::forget_left(cx, f.below)?;
    // `i` is the row looked at, `o` its number before any drop: the row of
    // `keys`' bits.
    let (mut i, mut o) = (0, 0);
    while let Some(ev) = rows.ev.get(i).filter(|_| i < rows.n).copied() {
        let lost = keys.held(o) && !crate::act::entering::resolves(cx.g, rows.rows(), i);
        o += 1;
        if !(lost || leaves_gone(rows, i, live) || gone(cx.g, rows, i, live)) {
            i += 1;
            continue;
        }
        let passed = i < cursor;
        rows.remove(i);
        cursor -= usize::from(passed);
        // A dropped damage row takes the rows staged from it (CR 120.3,
        // 702.15b): a lifelink gain, marked damage, a life loss.
        let mut gain_gone = false;
        while passed && ev.event_kind() == Some(EventKind::DamageDealt) {
            let Some(r) = rows.ev.get(i).filter(|_| i < rows.n) else {
                break;
            };
            if !result_of(&ev, r) {
                break;
            }
            gain_gone |= r.event_kind() == Some(EventKind::GainLife);
            rows.remove(i);
            cursor -= usize::from(i < cursor);
            o += 1;
        }
        // The lifelink gain is staged after the damage rows ahead of its own,
        // not beside it (`replace::lifelink`): take this row's share off it.
        if passed && !gain_gone && ev.event_kind() == Some(EventKind::DamageDealt) {
            crate::replace::lifelink::unstage_share(rows, i, &ev);
        }
    }
    if f.pc == super::ENTRY {
        return rebuilt_entry(cx, f, rows, batch);
    }
    if f.pc == super::AHEAD {
        return super::entry::rebuilt_ahead(cx, f, rows, batch);
    }
    translate(cx, rows, &keys.entries, &keys.applied_union)?;
    let env = &mut *cx.env;
    let next = repl::phase1(&mut *cx.g, &mut *cx.d, &mut env.derive, rows, cursor, None)
        .map_err(|e| step_error(e.into(), f))?;
    carry_on(cx, rows, batch, next).map_err(|e| step_error(e, f))
}

/// Finishes rebuilding a `Replace(ENTRY)` frame after a departure (CR 800.4a,
/// 614.12): phase 1 already completed before `ENTRY` was entered, so re-suspend
/// in `ENTRY` if any pending mark remains, else commit the surviving rows (or
/// `EmptyBatch` when none remain).
fn rebuilt_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &Rows<'_>,
    batch: u16,
) -> Result<crate::act::Acted, StepError> {
    let pending = rows
        .rows()
        .iter()
        .any(crate::act::entering::chosen::pending);
    super::under_mark(cx, |cx| {
        cx.pop().map_err(crate::act::ActError::Frame)?;
        if pending {
            let frame =
                super::suspend_entry::<J, L, G>(cx.g, cx.d, cx.log, rows, batch, cx.env.staging)
                    .map_err(crate::act::ActError::Frame)?;
            Ok(crate::act::Acted::Suspended { frame, batch })
        } else {
            let env = &mut *cx.env;
            crate::act::commit_done::<J, L, G>(
                cx.g,
                cx.d,
                cx.log,
                &mut env.derive,
                rows,
                batch,
                (
                    &*env.staging,
                    Some(&crate::act::shuffle::Via::new(&mut *env.chance)),
                ),
            )
        }
    })
    .map_err(|e| step_error(e, f))
}

impl Keys {
    /// Whether row `i` had every operand live before the departure.
    fn held(&self, i: usize) -> bool {
        self.held
            .get(i / 64)
            .is_some_and(|w| w & (1 << (i % 64)) != 0)
    }
}

/// Records `to[old] = j` if `key` appears among `entries[k..]` in group `g`.
fn match_in_group(
    entries: &Entries,
    k: usize,
    g: (u8, u16),
    key: u128,
    j: usize,
    to: &mut [u16; repl_index::MAX_E],
) {
    for (&old, &ek) in entries
        .old
        .iter()
        .zip(entries.key.iter())
        .take(entries.len)
        .skip(k)
    {
        if group_of_key(ek) != g {
            break;
        }
        if ek == key {
            if let Some(t) = to.get_mut(usize::from(old)) {
                *t = j as u16;
            }
            break;
        }
    }
}

/// One merge walk over the post-departure live entries and the pre-departure
/// keyed entries (both ascending in [`group_of`] order), computing `place`
/// incrementally with [`PlaceTracker`].
fn match_live(
    idx: &repl_index::ReplIndex<'_>,
    entries: &Entries,
    to: &mut [u16; repl_index::MAX_E],
) {
    let live_all = idx.live();
    let mut live = live_all;
    let mut tracker = PlaceTracker::new();
    let mut k = 0;
    while let Some(j) = repl_index::first(&live) {
        repl_index::remove(&mut live, j);
        let e = idx.entry(j);
        let g = group_of(e.source, e.shield);
        while k < entries.len && entries.key.get(k).is_some_and(|&key| group_of_key(key) < g) {
            k += 1;
        }
        let Some(&first_key) = entries.key.get(k).filter(|_| k < entries.len) else {
            break;
        };
        if group_of_key(first_key) > g {
            continue;
        }
        let key = tracker.next_entry(idx, j, &e, &live_all);
        match_in_group(entries, k, g, key, j, to);
    }
}

/// Builds the old-to-new `repl_index` entry translation table for `entries`
/// against the index as it stands now (`u16::MAX` means the source left).
pub(super) fn build_translation<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    entries: &Entries,
) -> Result<[u16; repl_index::MAX_E], StepError> {
    let mut to = [u16::MAX; repl_index::MAX_E];
    if entries.len > 0 {
        let env = &mut *cx.env;
        let idx = repl_index::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
            .map_err(super::super::derive_error)?;
        match_live(&idx, entries, &mut to);
    }
    Ok(to)
}

/// Remaps one applied set through `to`; entries mapped to `u16::MAX` drop.
pub(super) fn remap_set(set: Bits, to: &[u16; repl_index::MAX_E]) -> Bits {
    let mut m = set;
    let mut out = repl_index::EMPTY;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if let Some(&j) = to.get(i).filter(|&&j| j != u16::MAX) {
            repl_index::insert(&mut out, usize::from(j));
        }
    }
    out
}

/// Moves every row's applied set from the numbers `entries` was read in to
/// the index's numbers now; an entry whose key is gone (its source left) drops.
fn translate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    rows: &mut Rows<'_>,
    entries: &Entries,
    applied_union: &Bits,
) -> Result<(), StepError> {
    if repl_index::is_empty(applied_union) {
        return Ok(());
    }
    let to = build_translation(cx, entries)?;
    for a in rows.applied.iter_mut().take(rows.n) {
        *a = remap_set(*a, &to);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(slot: u16, inc: u16, shield: u16, routine: u16) -> ReplEntry {
        ReplEntry {
            source: ObjRef {
                slot,
                incarnation: inc,
            }
            .to_u32(),
            routine,
            affected_filter: 0,
            source_filter: 0,
            kind: 1,
            qualifier: 0,
            bits_class: 0,
            reserve: 0,
            shield,
        }
    }

    #[test]
    fn place_tracker_matches_duplicates_and_resets_across_sources() {
        let list = [
            mk(3, 2, repl_index::NIL, 10),
            mk(3, 2, repl_index::NIL, 20),
            mk(3, 2, repl_index::NIL, 10),
            mk(3, 2, repl_index::NIL, 20),
            mk(5, 1, repl_index::NIL, 10),
            mk(5, 1, repl_index::NIL, 10),
            mk(1, 1, 0, 99),
            mk(1, 1, 1, 99),
        ];
        let mut t = PlaceTracker::new();
        let places: [u16; 8] = core::array::from_fn(|j| {
            let k = t.next_with(j, &list[j], |r| list.get(r).copied());
            (k & 0xFFFF) as u16
        });
        assert_eq!(places, [0, 0, 1, 1, 0, 1, 0, 0]);
        assert!(group_of_key(ident(&list[0])) < group_of_key(ident(&list[4])));
        assert!(group_of_key(ident(&list[4])) < group_of_key(ident(&list[6])));
        assert!(group_of_key(ident(&list[6])) < group_of_key(ident(&list[7])));
    }

    #[test]
    fn leaves_gone_handles_single_seat_and_legacy_multi_seat_rows() {
        use gx_state::event::emit::leave_cause;

        let mut ev = [Event::ZERO; 3];
        let mut applied = [repl_index::EMPTY; 3];
        let mut rows = Rows::over(gx_view::derive::ReplBuf {
            ev: &mut ev,
            applied: &mut applied,
        });
        rows.ev[0] = Event::new(EventKind::SeatLeaves, 0)
            .with_b(1 << 2)
            .with_cause(leave_cause::LOSE);
        rows.ev[1] = Event::new(EventKind::SeatLeaves, 0)
            .with_b(1 << 3)
            .with_cause(leave_cause::LOSE);
        rows.ev[2] = Event::new(EventKind::SeatLeaves, 0)
            .with_b((1 << 2) | (1 << 3))
            .with_cause(leave_cause::LOSE);
        rows.n = 3;

        // Seat 3 has departed; seats 0, 1, 2 remain live.
        let live = 0b0111;
        assert!(!leaves_gone(&mut rows, 0, live), "live seat row kept");
        assert_eq!(rows.ev[0].b, 1 << 2);
        assert_eq!(rows.ev[0].cause, leave_cause::LOSE);
        assert!(leaves_gone(&mut rows, 1, live), "departed seat row dropped");
        assert_eq!(rows.ev[1].b, 0);
        assert!(
            !leaves_gone(&mut rows, 2, live),
            "legacy multi-seat row keeps remaining live seat"
        );
        assert_eq!(rows.ev[2].b, 1 << 2);
    }
}
