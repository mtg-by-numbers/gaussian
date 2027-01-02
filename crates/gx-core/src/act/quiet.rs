//! Empty-batch and quiet-batch commit paths of `gx-core::act` (D4).

use gx_state::event::emit::{kind_of, pile, seen};
use gx_state::event::{EmitStore, Event, EventKind as K, commit_guard, emit, guard, undo_guard};
use gx_state::free_scan::first_set_from;
use gx_state::journal::{FullLog, Journal, MarkOps};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, ZoneKind};

use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::shuffle::{self, Pay};
use super::tally::{self, Pre};
use super::{ActError, draw_nth, hand_known, take_batch};
use crate::replace::ReplError;

/// A batch with no row left. One that took its id (a `Replace` batch whose
/// every row was dropped after its choice, CR 614.6, 616.1) names it in an
/// `EmptyBatch` row, so replay takes the ids live play took (#486).
pub(super) fn empty_batch<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    batch: u16,
) -> Result<(), ActError> {
    let ev = Event::new(K::EmptyBatch, batch);
    let taken = g.regions().header.batch_next != batch;
    let r = taken.then(|| emit::<J, L, G>(g, d, log, &ev, &[]));
    r.transpose()
        .map(|_| ())
        .map_err(|err| ActError::Emit { row: 0, err })
}

/// Phase 3 alone, for a batch `listen::unheard` cleared. With no mark open one
/// row is emitted before its batch id is taken: `emit` changes nothing on
/// an error, and taking the id journals nothing and cannot fail, so the
/// pair is all or nothing with no guard. Otherwise the batch runs under the
/// guard as `commit` runs it, and so does a batch that writes a move tally
/// ([`tally::write`], after its rows). Rows, ids and journal bytes are those
/// of `commit` (no phase-2 or phase-4 match, so no `TriggerPend`).
// The one path of most batches: out of line it costs a call and its arguments a batch.
#[inline(always)]
pub(super) fn quiet<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    rows: &[Event],
    batch: u16,
    (pay, pre): (Pay<'_>, Option<&Pre<'_>>),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if let [ev] = rows
        && pre.is_none()
        && ev.kind != K::DamageDealt as u8
        && !super::counters_put::asked(pcx.prog, ev)
        && !g.regions().mb.is_open()
    {
        let mut row = Event { batch, ..*ev };
        if kind_of(row.kind) == Some(K::Draw) {
            row.a = draw_nth(g, row.seat(), 0, &[]);
        }
        emit::<J, L, G>(g, d, log, &row, pay.words)
            .map_err(|err| ActError::Emit { row: 0, err })?;
        return take_batch(g, batch);
    }
    let m = guard::<J, L, G>(g, log).map_err(|e| ActError::Batch(e.into()))?;
    let res =
        emit_rows::<J, L, G>(g, d, log, pcx.prog, (rows, batch, pay), None).and_then(
            |()| match pre {
                Some(pre) => tally::write::<J, L, G>((g, d, log, pcx), rows, batch, pre),
                None => Ok(()),
            },
        );
    if let Err(err) = res {
        undo_guard::<J, L, G>(g, d, log, m).map_err(ActError::Batch)?;
        return Err(err);
    }
    commit_guard::<J, L, G>(g, log, m)
        .map_err(|e| ActError::Batch(gx_state::event::EmitError::Mark(e)))
}

/// Writes what `row` leaves on an object for the rest of the turn, right behind it: the players a
/// source damaged (CR 120.3a) and who put counters on an object (CR 122.6).
fn turn_marks<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    prog: &dyn Program,
    (row, i): (&Event, usize),
    pay: Pay<'_>,
) -> Result<(), ActError> {
    let mut put = |g: &mut G, rec: &Event| {
        emit::<J, L, G>(g, d, log, rec, pay.words)
            .map(|_| ())
            .map_err(|err| ActError::Emit { row: i as u16, err })
    };
    if row.kind == K::DamageDealt as u8 {
        for rec in super::toxic::seat_records(g, prog, row) {
            let Some(rec) = rec else { continue };
            put(g, &rec)?;
        }
    }
    match super::counters_put::record(g, prog, row) {
        Some(rec) => put(g, &rec),
        None => Ok(()),
    }
}

/// `b` of row `i`, which may put a card into a library: with who knows it there ([`seen`]). Another row of
/// the batch that puts one at the same place hides which of them lies where from all but their owner
/// (CR 401.4); a token does not, as it is gone before anyone looks (111.7). [`quiet`] writes a lone row
/// without asking this: `listen::unheard` never lets a `ZoneMove` through there.
#[cold]
#[inline(never)]
fn into_library<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], i: usize, row: &Event) -> u32 {
    let joins = |r: &Event| r.kind == K::ZoneMove as u8 && r.cause != Cause::Create as u8;
    let to = zone::unpack_dest(row.c()).0;
    let r = g.regions();
    // CR 731.3a: the move of a permanent of several cards holds the order its owner said instead, and the fold
    // says who knows them (`pile::Tucked`).
    let several = |ev: &Event| {
        let sl = r.slots.get(usize::from(ObjRef::from_u32(ev.a).slot));
        sl.is_some_and(|s| s.pile != 0)
    };
    if !joins(row) || zone::kind(to, r.n) != ZoneKind::Library || several(row) {
        return row.b;
    }
    // Engine point `token-hides-the-card-beside-it` (CR 401.4, 111.7): wrong, a token takes a place too.
    let token = |ev: &Event| {
        let sl = r.slots.get(usize::from(ObjRef::from_u32(ev.a).slot));
        sl.is_some_and(|s| s.status & zone::status::TOKEN != 0)
            && !gx_state::mutant::on("token-hides-the-card-beside-it")
    };
    let mut others = rows.iter().enumerate().filter(|&(j, _)| j != i);
    // Engine point `cards-put-together-seen-by-all` (CR 401.4): wrong, everyone sees the order.
    let beside = !gx_state::mutant::on("cards-put-together-seen-by-all")
        && others.any(|(_, o)| joins(o) && o.c() == row.c() && !token(o));
    seen::of(&r, row, beside)
}

/// Before row `i` is written: who will know the card it moves ([`into_library`]), and what is to be done after
/// it for a card that leaves a hand unseen ([`hand_known`]). `exile`: the exile zone, where a card may lie face down.
#[inline(always)]
fn whereabouts<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    i: usize,
    row: &mut Event,
    exile: u8,
) -> Option<hand_known::After> {
    // Library numbers are multiples of 3; the battlefield's is one too, so `into_library` looks again.
    let to = row.c() as u8;
    let moves = row.kind == K::ZoneMove as u8 && (to.is_multiple_of(3) || to == exile);
    if moves || hand_known::cast_face_down(row) {
        hides(g, rows, i, row, moves && to != exile)
    } else {
        None
    }
}

/// [`whereabouts`] for a row that may put a card out of sight.
#[cold]
#[inline(never)]
fn hides<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    i: usize,
    row: &mut Event,
    library: bool,
) -> Option<hand_known::After> {
    let leaves = hand_known::leaves(g, rows, i, row);
    if library {
        // CR 402.3: the only card of a hand is no question, whether it was shown or not.
        if leaves.as_ref().is_some_and(|l| l.alone) {
            row.b |= seen::SHOWN;
        }
        row.b = into_library(g, rows, i, row);
    }
    let l = leaves?;
    match l.down {
        _ if !l.alone => Some(hand_known::After::Forget(l.seat)),
        Some(at) if l.knew != 0 => Some(hand_known::After::Remember(at, l.knew)),
        _ => None,
    }
}

pub(super) fn emit_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn Program,
    (rows, batch, pay): (&[Event], u16, Pay<'_>),
    mut extras: Option<(&mut crate::trigger::Matches<'_>, usize)>,
) -> Result<(), ActError> {
    take_batch(g, batch)?;
    let mut shuffled = 0u16;
    // Shuffles waiting for the last row that names a card of their library:
    // (marker row, row to follow, 0). A fifth is settled where its marker stands.
    // With seats in the third, what `hand_known::remember` tells them after the second.
    let mut due = [(0usize, 0usize, 0u8); 4];
    let mut waiting = 0;
    let exile = zone::exile(g.regions().n);
    let mut has_piles = {
        let (_, (piles, piles_free)) = g.regions_piles();
        gx_state::event::emit::pile::any(piles, piles_free)
    };
    let mut deferred = DeferredPiles::of(has_piles, rows);
    for (i, ev) in rows.iter().enumerate() {
        if let Some(m) = shuffle::read(ev) {
            let at = shuffle::last_naming(g, rows, (i, m.0));
            if at > i && gx_state::mutant::on("zonerepl-shuffle-lost-after-move") {
                continue;
            }
            if at > i
                && let Some(slot) = due.get_mut(waiting)
            {
                *slot = (i, at, 0);
                waiting += 1;
                continue;
            }
            shuffle::settle::<J, L, G>(
                (g, d, log),
                (rows, i, batch),
                m,
                (&mut shuffled, pay.shuf),
            )?;
            continue;
        }
        // The current top is the k-th card phase 2 named (`resolved`):
        // the batch's earlier draws took the k cards above it.
        let mut row = Event { batch, ..*ev };
        if kind_of(row.kind) == Some(K::Draw) {
            row.a = draw_nth(g, row.seat(), 0, &[]);
        }
        let hides = whereabouts(g, rows, i, &mut row, exile);
        emit_in_turn::<J, L, G>(
            &mut deferred,
            (g, d, log),
            (&row, i, batch),
            (rows, pay.words),
            &mut has_piles,
            extras.as_mut().map(|(m, base)| (&mut **m, *base)),
        )?;
        match hides {
            None => {}
            Some(hand_known::After::Forget(seat)) => {
                hand_known::forget::<J, L, G>((g, d, log), seat, batch)?;
            }
            Some(hand_known::After::Remember(at, seats)) => {
                if let Some(slot) = due.get_mut(waiting) {
                    *slot = (i, at, seats);
                    waiting += 1;
                }
            }
        }
        turn_marks::<J, L, G>((g, d, log), prog, (&row, i), pay)?;
        for &(at, _, seats) in due.iter().take(waiting).filter(|w| w.1 == i) {
            if seats != 0 {
                hand_known::remember::<J, L, G>((g, d, log), &row, seats, batch)?;
            } else if let Some(m) = rows.get(at).and_then(shuffle::read) {
                shuffle::settle::<J, L, G>(
                    (g, d, log),
                    (rows, at, batch),
                    m,
                    (&mut shuffled, pay.shuf),
                )?;
            }
        }
    }
    Ok(())
}

/// The combat check's rows, emitted and observed (phase 4) until `chars`
/// leaves none, inside the batch's guard.
pub(super) fn leave_combat<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    (batch, pay): (u16, Pay<'_>),
    matches: &mut crate::trigger::Matches,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    loop {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let mut out = [Event::ZERO; 16];
        let k = crate::control::combat::removals(g, &d.view(), &mut out);
        let Some(gone) = out.get(..k).filter(|x| !x.is_empty()) else {
            return Ok(());
        };
        emit_rows::<J, L, G>(g, d, log, pcx.prog, (gone, batch, pay), None)?;
        crate::trigger::after_write::<J, L, G>(
            g,
            d,
            log,
            pcx,
            (gone, crate::act::lki::LeftRows::default()),
            batch,
            matches,
        )
        .map_err(ActError::Trigger)?;
    }
}

/// CR 509.3e: the count rows of the attackers that lost a blocker in this
/// batch (it left the battlefield, phased out, or stopped being a creature),
/// emitted and observed (phase 4) like the combat check's rows.
pub(super) fn blockers_fell<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    (rows, batch, pay): (&[Event], u16, Pay<'_>),
    (before, matches): (
        &crate::control::combat::count::Counts,
        &mut crate::trigger::Matches,
    ),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 509.3e): a departed blocker stages no count row.
    if gx_state::mutant::on("departed-blocker-count-unstaged") {
        return Ok(());
    }
    let mut out = [Event::ZERO; crate::control::combat::count::CAP];
    let seat = crate::control::step::active(g);
    let k = before.changes(g, rows, seat, &mut out);
    let Some(fell) = out.get(..k).filter(|x| !x.is_empty()) else {
        return Ok(());
    };
    emit_rows::<J, L, G>(g, d, log, pcx.prog, (fell, batch, pay), None)?;
    crate::trigger::after_write::<J, L, G>(
        g,
        d,
        log,
        pcx,
        (fell, crate::act::lki::LeftRows::default()),
        batch,
        matches,
    )
    .map_err(ActError::Trigger)
}

/// A merged permanent leaving allocates the lowest free slots for its under-cards; defer any such
/// leave ahead of a `Cause::Create` until after the last creation so its pre-allocated slot is
/// taken first (CR 702.82a, 731.3).
struct DeferredPiles {
    last_create: usize,
    rows: [Option<(usize, Event)>; 8],
    n: usize,
}

/// Emits one row, through the deferred leaves when there may be any: one test in a game without piles.
#[inline(always)]
fn emit_in_turn<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    deferred: &mut Option<DeferredPiles>,
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    at: (&Event, usize, u16),
    all: (&[Event], &[u16]),
    has_piles: &mut bool,
    extras: Option<(&mut crate::trigger::Matches<'_>, usize)>,
) -> Result<(), ActError> {
    match deferred {
        None => emit_one::<J, L, G>((g, d, log), at, all, has_piles, extras),
        Some(w) => w.emit_or_defer::<J, L, G>((g, d, log), at, all, has_piles, extras),
    }
}

impl DeferredPiles {
    /// `None` in a game without piles, and as [`DeferredPiles::new`].
    #[inline(always)]
    fn of(has_piles: bool, rows: &[Event]) -> Option<Self> {
        if has_piles { Self::new(rows) } else { None }
    }

    /// `None` when `rows` creates nothing.
    #[cold]
    #[inline(never)]
    fn new(rows: &[Event]) -> Option<Self> {
        let last_create = rows
            .iter()
            .rposition(|r| r.kind == K::ZoneMove as u8 && r.cause == Cause::Create as u8)?;
        Some(Self {
            last_create,
            rows: [None; 8],
            n: 0,
        })
    }

    #[cold]
    #[inline(never)]
    fn emit_or_defer<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
        &mut self,
        (g, d, log): (&mut G, &mut G::Derived, &mut L),
        (row, i, batch): (&Event, usize, u16),
        (rows, words): (&[Event], &[u16]),
        has_piles: &mut bool,
        mut extras: Option<(&mut crate::trigger::Matches<'_>, usize)>,
    ) -> Result<(), ActError> {
        if *has_piles
            && i < self.last_create
            && is_pile_leave(g, row)
            && let Some(slot) = self.rows.get_mut(self.n)
        {
            *slot = Some((i, *row));
            self.n += 1;
        } else {
            emit_one::<J, L, G>(
                (g, d, log),
                (row, i, batch),
                (rows, words),
                has_piles,
                extras.as_mut().map(|(m, base)| (&mut **m, *base)),
            )?;
        }
        if self.last_create == i {
            for (di, drow) in self.rows.iter().take(self.n).flatten() {
                emit_one::<J, L, G>(
                    (g, d, log),
                    (drow, *di, batch),
                    (rows, words),
                    has_piles,
                    extras.as_mut().map(|(m, base)| (&mut **m, *base)),
                )?;
            }
            self.n = 0;
        }
        Ok(())
    }
}

/// Emits one batch row, routing the leave of a melded or merged permanent through [`emit_pile_leave`] only when
/// at least one pile is live in the store (`has_piles`).
#[inline(always)]
fn emit_one<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    (row, i, batch): (&Event, usize, u16),
    (rows, words): (&[Event], &[u16]),
    has_piles: &mut bool,
    extras: Option<(&mut crate::trigger::Matches<'_>, usize)>,
) -> Result<(), ActError> {
    if *has_piles && is_pile_leave(g, row) {
        emit_pile_leave::<J, L, G>((g, d, log), (row, i, batch), (rows, words), extras)?;
    } else {
        emit::<J, L, G>(g, d, log, row, words)
            .map_err(|err| ActError::Emit { row: i as u16, err })?;
    }
    if !*has_piles && row.kind == K::SetFace as u8 {
        *has_piles = true;
    }
    Ok(())
}

/// Whether `ev` moves a permanent of several cards off the battlefield (`Slot::pile != 0`).
#[cold]
#[inline(never)]
fn is_pile_leave<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    if ev.kind != K::ZoneMove as u8 || ev.cause == Cause::Create as u8 {
        return false;
    }
    let si = ObjRef::from_u32(ev.a).slot as usize;
    let (r, (piles, piles_free)) = g.regions_piles();
    let Some(pid) = r.slots.get(si).and_then(|s| s.pile.checked_sub(1)) else {
        return false;
    };
    let idx = usize::from(pid);
    !zone::bit(piles_free, idx) && piles.get(idx).is_some_and(|p| p.len > 1)
}

/// Emits a `ZoneMove` of a melded or merged permanent, then records a `marks::link::PILE_FIRST`
/// link row on each of its cards but the first that reached a public zone, so `FOLLOW` can find them all
/// (CR 713.8c, 731.3c) with zero cost on every other permanent. The fold gives those cards the lowest
/// free slots in order (`gx_state::event::emit::pile`). The counters that the batch's later rows put on the
/// first card, where the move puts it, are put on the others too: what is done to the object that such a
/// permanent becomes is done to all.
#[cold]
#[inline(never)]
fn emit_pile_leave<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    (row, i, batch): (&Event, usize, u16),
    (rows, words): (&[Event], &[u16]),
    extras: Option<(&mut crate::trigger::Matches<'_>, usize)>,
) -> Result<(), ActError> {
    let refused = |err| ActError::Emit { row: i as u16, err };
    let mut others = [None; pile::MAX_EXTRA];
    let (r, (piles, _)) = g.regions_piles();
    let more = (r.slots.get(usize::from(ObjRef::from_u32(row.a).slot)))
        .and_then(|s| piles.get(usize::from(s.pile.checked_sub(1)?)))
        .map_or(0, |p| usize::from(p.len.saturating_sub(1)));
    let mut from = 0;
    for o in others.iter_mut().take(more) {
        *o = first_set_from(r.free, from, r.slots.len());
        from = o.map_or(r.slots.len(), |s| s + 1);
    }
    let first = emit::<J, L, G>(g, d, log, row, words).map_err(refused)?;
    if first == ObjRef::NONE {
        return Ok(());
    }
    // CR 731.3, 713.8: record the extra component slots for phase-4 trigger observation
    // (including hidden destinations such as hand or library).
    if let Some((matches, base)) = extras {
        let r = g.regions();
        let mut live = [0u16; pile::MAX_EXTRA];
        let mut n = 0usize;
        for idx in others.into_iter().flatten() {
            if !zone::bit(r.free, idx)
                && r.slots.get(idx).is_some_and(|sl| sl.zone != zone::NONE)
                && let Some(dst) = live.get_mut(n)
            {
                *dst = idx as u16;
                n += 1;
            }
        }
        matches.record_pile_extras(base + i, live.get(..n).unwrap_or(&[]));
    }
    // Engine point (CR 713.8c, 731.3c): wrong, the other cards of the permanent lose track of
    // the first when they reach a public zone.
    if gx_state::mutant::on("pile-cards-lose-each-other") {
        return Ok(());
    }
    let first_tag = crate::marks::link::tag(first.to_u32());
    let link_word = u32::from(crate::marks::link::PILE_FIRST) | (u32::from(first_tag) << 16);
    let there = |r: &&Event| r.event_kind() == Some(K::AddCounters) && r.a == first.to_u32();
    for idx in others.into_iter().flatten() {
        let r = g.regions();
        let public = (r.slots.get(idx))
            .filter(|sl| !zone::bit(r.free, idx) && zone::kind(sl.zone, r.n).is_public());
        let Some(sl) = public else {
            continue;
        };
        let other = ObjRef {
            slot: idx as u16,
            incarnation: sl.incarnation,
        }
        .to_u32();
        let link = Event::new(K::LinkSet, batch)
            .with_a(other)
            .with_b(link_word);
        emit::<J, L, G>(g, d, log, &link, &[]).map_err(refused)?;
        // Engine point (CR 713.8c): wrong, the counters are the first card's alone.
        if gx_state::mutant::on("pile-counters-on-one-card") {
            continue;
        }
        for r in rows.iter().skip(i + 1).filter(there) {
            let both = Event { batch, ..*r }.with_a(other);
            emit::<J, L, G>(g, d, log, &both, &[]).map_err(refused)?;
        }
    }
    Ok(())
}
