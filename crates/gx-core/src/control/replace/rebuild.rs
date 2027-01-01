//! The `Replace` frame after a departure (13 "Leave", CR 800.4a, 616.1,
//! 614.5): the rows that cannot happen any more drop, the rest keep their
//! applied sets, moved to the new entry numbers (07 "Entry numbering"), and
//! phase 1 runs again from the cursor. Run on a departure only.

use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::repl_index::{self, Bits};

use super::super::{Ctx, FrameKind, FrameRef, GameStore, StepError, replace_run};
use super::entry::turns;
use super::{Frame, Off, RUN_LEN, RUN_SET, carry_on, load, stall, step_error};
use crate::replace::{self as repl, MAX_ROWS, Rows};

mod keyed;

pub(crate) use keyed::Waiting;
use keyed::collect_entries;
pub(super) use keyed::{Entries, build_translation, collect, match_live, remap_set};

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
    let k = rows.n;
    let (runs, m, p) = super::decode::tail(frame, o, k)?;
    if staging_len < p {
        return Err(stall(p, staging_len));
    }
    if p != 0 {
        super::decode::name_patches(frame, (runs + m * replace_run(o.s), p), rows)?;
    }
    let (mut union, mut next) = (repl_index::EMPTY, cursor + 1);
    for j in 0..m {
        let at = runs + j * replace_run(o.s);
        let first = usize::from(frame.u16_at(at)?);
        let len = usize::from(frame.u16_at(at + RUN_LEN)?);
        if first < next || len == 0 || first + len > k {
            return Err(StepError::BadFrame(frame.at()));
        }
        let set = frame.run_set(at + RUN_SET, o.sets)?;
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
    let o = Off::at(G::SLOTS);
    let frame = Frame::new(r.frames, f)?;
    let k = usize::from(frame.u16_at(o.count())?);
    let cursor = usize::from(frame.u16_at(o.cursor())?);
    super::decode::load_rows(&frame, &o, k, rows)?;
    let applied = frame.set(o.applied(), o.sets)?;
    let row = super::decode::asked_row(f, rows, cursor)?;
    super::decode::set_asked(f, rows, row, applied)?;
    let mut applied_union = load_runs_before(&frame, &o, rows, row, cx.env.staging.len())?;
    for (u, a) in applied_union.iter_mut().zip(applied.iter()) {
        *u |= *a;
    }
    rows.result = frame.u8_at(o.result())?;
    Ok(applied_union)
}

/// The open `Replace` frame's keyed applied entries and live-operand mask,
/// read before a departure so [`rebuilt`] translates every applied set to the
/// post-departure entry numbers (07 "Entry numbering", CR 614.5). Each key
/// holds what the entry is (source ObjRef, shield row, routine, kind,
/// qualifier, class and flags) and its place among equal entries of its source
/// ([`keyed::PlaceTracker`]). `Scratch`'s replacement buffer is returned before the
/// departure batch runs (the departure batch may take phase 1 itself).
pub(in crate::control) struct Keys {
    /// Where the frame is: [`super::super::leave`] finds it again after the departure.
    pub(in crate::control) at: u16,
    pub(super) entries: Entries,
    pub(super) applied_union: Bits,
    /// Bit `i`: row `i` of the frame had every operand live before the
    /// departure (`act::entering::resolves`, [`Regions::operands_resolve`]
    /// but for rows naming the object a move makes), so a row that does not
    /// now lost one in it; a row that did not was read through last-known
    /// information and stays.
    held: [u64; HELD_WORDS],
    /// Bit `i`: row `i` is the reveal a land's own text asks for (CR 614.12a, 701.20a). It goes with the
    /// land's move and with its question, and they with it.
    shown: [u64; HELD_WORDS],
    /// Bit `i`: row `i` is a card revealed for amplify (CR 702.38a). It goes with the move of its creature,
    /// which comes after it.
    amplified: [u64; HELD_WORDS],
    /// Bit `i`: row `i` is a creature sacrificed for devour (CR 702.82a). It goes with the move of its
    /// creature, which comes after it.
    devoured: [u64; HELD_WORDS],
    /// Whether the open question is about how the token created at the cursor enters: its entry is
    /// staged ([`Rows::entered`]).
    entering: bool,
}

/// Whether row `at` is the reveal of the land that the move right before it makes, past the question
/// that may still stand between them and the records of a copy (`act::entering::own` and
/// `act::entering::copying` stage them in this order). The land may be another card that enters as a
/// copy of it (CR 707.2, 614.12). A card revealed for amplify stands before the move of its own creature.
fn shown_for_land<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    rows: &[Event],
    at: usize,
) -> bool {
    let is = |i: usize, k: EventKind| rows.get(i).is_some_and(|r| r.event_kind() == Some(k));
    if !is(at, EventKind::Reveal) {
        return false;
    }
    let mv = (0..at)
        .rev()
        .find(|&i| !is(i, EventKind::CeAdd))
        .filter(|&m| is(m, EventKind::ZoneMove))
        .and_then(|m| rows.get(m));
    mv.and_then(|mv| entry_of(g, prog, rows, mv))
        .is_some_and(|e| e.price.part.kind == gx_prog::part::REVEAL)
}

/// What the permanent that `mv` of `rows` makes does as it enters: its own text, or the text of what it
/// enters as a copy of (CR 707.2, 614.12).
fn entry_of<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    rows: &[Event],
    mv: &Event,
) -> Option<gx_prog::enter::Entry> {
    use crate::act::entering::copying;
    let made = |id| {
        let is = |r: &&Event| r.event_kind() == Some(EventKind::PatchAdd) && r.c() == id;
        rows.iter().find(is).copied()
    };
    match copying::staged_copy(rows, mv) {
        Some(v) => Some(copying::copied_entry(
            (prog, g.regions().patches),
            copying::on_store(v, made),
        )),
        None if mv.cause == gx_state::zone::Cause::Create as u8 => {
            crate::act::entering::own::create_entry((prog, g.regions().patches), rows, mv)
        }
        None => crate::act::entering::chapter::move_face(g, prog, mv)
            .map(|(card, face)| prog.entry(card, face)),
    }
}

/// Whether row `at` is a card revealed for the creature that the next move makes (CR 702.38a): the picks stand right
/// before it (`replace::entry::devour`).
fn amplifies<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    rows: &[Event],
    at: usize,
) -> bool {
    let is = |i: usize, k: EventKind| rows.get(i).is_some_and(|r| r.event_kind() == Some(k));
    is(at, EventKind::Reveal)
        && next_move(rows, at)
            .filter(|&m| (at..m).all(|i| is(i, EventKind::Reveal)))
            .and_then(|m| rows.get(m))
            .and_then(|mv| entry_of(g, prog, rows, mv))
            .is_some_and(|e| e.amplify != 0)
}

/// The row of the move onto the battlefield (zone `bf`) of the permanent that the creature sacrificed at row
/// `at` was devoured for (CR 702.82a): the picks stand before that move, and its mark holds their number
/// (`replace::entry::devour`). What a replacement adds, as a token for a creature exiled instead, can stand
/// between the picks and the move, and between the move and its mark (`replace::rider::join`).
fn devourer(rows: &[Event], at: usize, bf: u8) -> Option<usize> {
    let slot = |r: &Event| gx_state::store::ObjRef::from_u32(r.a).slot;
    let moves = |r: &Event| r.event_kind() == Some(EventKind::ZoneMove);
    let pick = |r: &Event| r.cause == gx_state::zone::Cause::Sacrifice as u8;
    let made = |r: &Event| r.cause == gx_state::zone::Cause::Create as u8;
    let taken = |r: &&Event| {
        crate::act::entering::chosen::link_of(r) == Some(crate::chosen::DEVOUR_LINK)
            && !crate::act::entering::chosen::pending(r)
    };
    if !rows.get(at).is_some_and(|r| moves(r) && pick(r)) {
        return None;
    }
    let mut picks = 0;
    for (i, r) in rows.iter().enumerate().skip(at).filter(|(_, r)| moves(r)) {
        if pick(r) {
            picks += 1;
            continue;
        }
        if gx_state::zone::unpack_dest(r.c()).0 != bf {
            return None;
        }
        let mark = rows
            .iter()
            .skip(i + 1)
            .filter(taken)
            .find(|m| slot(m) == slot(r));
        match mark {
            Some(m) => return (picks <= m.b >> 16).then_some(i),
            None if made(r) => {}
            None => return None,
        }
    }
    None
}

/// The first move at or after row `at`.
fn next_move(rows: &[Event], at: usize) -> Option<usize> {
    (at..rows.len()).find(|&i| {
        rows.get(i)
            .is_some_and(|r| r.event_kind() == Some(EventKind::ZoneMove))
    })
}

/// Returns the `Replace` frame governed by top frame `f`: `f` itself when `f`
/// is a `Replace` frame, or the `Replace` frame directly below `f` when
/// `f` is an entry-choice `Choose` (CR 800.4a, 614.12).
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
        // The sets of a draw that waits for its routine are read by its own names ([`super::ran`]).
        return Some(f).filter(|f| !matches!(f.pc, super::RUN | super::RAN));
    }
    if f.kind == FrameKind::Choose && super::choose::is_entry_choice(cx, f) {
        let below = cx.frame(f.below).filter(|g| {
            g.kind == FrameKind::Replace
                && matches!(g.pc, super::ENTRY | super::AHEAD | super::CHOOSE)
        })?;
        // A question that no mark of the batch waits for is about something else, as a card drawn and
        // revealed for its miracle (CR 702.94a): the batch goes on once it is answered.
        return super::entry::pending_mark(cx, below).map(|_| below);
    }
    None
}

impl Keys {
    /// Keys the top frame's applied sets and live-operand mask when it is a
    /// `Replace` frame whose choice is pending (or an entry-choice `Choose`
    /// atop `Replace(ENTRY)`), else `None` without touching `Scratch`. On a
    /// departure only.
    ///
    /// The choice may not be posed yet: a departure right before this one built
    /// the frame again, and its choice is posed only when the game goes on
    /// ([`rebuilt`]). A `Replace` frame on top is keyed then too.
    pub(in crate::control) fn before<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> Result<Option<Self>, StepError> {
        let posed = cx.decision()?.map(|d| d.frame);
        let Some(top) = cx.top().filter(|t| match posed {
            Some(at) => t.at == at,
            // Engine point (CR 800.4a): wrong, a second leaver's rows stay when no choice is posed.
            None => {
                t.kind == FrameKind::Replace
                    && !gx_state::mutant::on("second-leaver-keeps-its-rows")
            }
        }) else {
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
    let mut shown = [0u64; HELD_WORDS];
    let mut amplified = [0u64; HELD_WORDS];
    let mut devoured = [0u64; HELD_WORDS];
    let bf = gx_state::zone::battlefield(super::entry::zone_seats(cx));
    for i in 0..rows.n {
        if shown_for_land(cx.g, cx.env.derive.prog, rows.rows(), i)
            && let Some(w) = shown.get_mut(i / 64)
        {
            *w |= 1 << (i % 64);
        }
        if amplifies(cx.g, cx.env.derive.prog, rows.rows(), i)
            && let Some(w) = amplified.get_mut(i / 64)
        {
            *w |= 1 << (i % 64);
        }
        if devourer(rows.rows(), i, bf).is_some()
            && let Some(w) = devoured.get_mut(i / 64)
        {
            *w |= 1 << (i % 64);
        }
        // An `Attach` or `AddCounters` naming the object a move makes
        // reads that move (`act::entering::resolves`, CR 608.3c, 614.1c).
        if crate::act::entering::resolves(cx.g, rows.rows(), i)
            && let Some(w) = held.get_mut(i / 64)
        {
            *w |= 1 << (i % 64);
        }
    }
    let entries = collect_entries((&*cx.g, &mut *cx.d, &mut cx.env.derive), &applied_union)
        .map_err(super::super::derive_error)?;
    let entering = asks_entry(cx, f, rows)?;
    Ok(Keys {
        at: f.at,
        entries,
        applied_union,
        held,
        shown,
        amplified,
        devoured,
        entering,
    })
}

/// Whether question `f` is about how a created token enters, not about its creation (CR 616.1g).
fn asks_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &Rows<'_>,
) -> Result<bool, StepError> {
    let o = Off::at(G::SLOTS);
    let (cursor, cand) = {
        let frame = Frame::new(cx.g.regions().frames, f)?;
        (frame.u16_at(o.cursor())?, frame.set(o.cand(), o.sets)?)
    };
    if f.pc == super::AHEAD {
        return Ok(!turns::is_turn(usize::from(cursor)));
    }
    let at = rows.rows().get(usize::from(cursor));
    if f.pc != super::CHOOSE || !at.is_some_and(crate::act::entering::late::is_create) {
        return Ok(false);
    }
    let env = &mut *cx.env;
    let idx = repl_index::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
        .map_err(|e| step_error(crate::act::ActError::Replace(e.into()), f))?;
    Ok(!repl::creation::on_creation(&idx, &cand))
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
        // The records of damage to a seat are no staged rows (`act::toxic::seat_records`).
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
/// 800.4a): what it affects ceased to exist, it happens to a seat that
/// left, or it would put an object onto the battlefield under one (800.4b). A seat's turn and steps go on without it (800.4j), so those rows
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
                || crate::act::entering::enters_for_left(g, ev)
        }
        repl::Affected::Seat(s) => {
            left(s)
                && !matches!(
                    ev.event_kind(),
                    Some(EventKind::TurnBegin | EventKind::StepBegin)
                )
        }
        repl::Affected::Created(s) => left(s),
        repl::Affected::Nothing => {
            names_left(g, rows.rows(), at)
                || crate::act::joins::idle(g.regions().n, rows.rows(), at)
        }
    }
}

/// Whether row `at` of `rows`, one that affects nothing, needs a card that ceased to exist: a
/// reveal, a look, a conceal or a linked record (CR 701.20a, 607.2a). Their folds read the object,
/// but `Regions::operands_resolve` lets them pass, so [`rebuilt`] would keep them. An object that the
/// nearest move of its slot before the row makes does not exist yet, and its row stays, whatever zone
/// the move goes to: a madness mark names the card in exile (CR 400.7, 702.35a).
fn names_left<G: EmitStore>(g: &mut G, rows: &[Event], at: usize) -> bool {
    use gx_state::event::EventKind as K;
    use gx_state::store::{ObjRef, resolve};
    let Some(ev) = rows.get(at).filter(|ev| {
        matches!(
            ev.event_kind(),
            Some(K::Reveal | K::LookAt | K::Conceal | K::LinkSet)
        )
    }) else {
        return false;
    };
    let o = ObjRef::from_u32(ev.a);
    if resolve(g.regions().slots, o).is_some() {
        return false;
    }
    let mv = rows
        .get(..at)
        .unwrap_or(&[])
        .iter()
        .rev()
        .find(|m| m.event_kind() == Some(K::ZoneMove) && ObjRef::from_u32(m.a).slot == o.slot);
    !mv.is_some_and(|m| crate::act::entering::made_ref_of(g, m, usize::from(o.slot)) == ev.a)
}

/// `now` when `ev` is a move, else `was`.
fn last_move(was: Option<Event>, ev: Event, now: Option<Event>) -> Option<Event> {
    if ev.event_kind() == Some(EventKind::ZoneMove) {
        now
    } else {
        was
    }
}

/// Whether `ev` is the life paid for the permanent that the dropped move `mv` made
/// (`super::entry::price`): its source is that permanent, which no longer enters (CR 800.4a).
fn paid_to_enter(mv: Option<Event>, ev: &Event) -> bool {
    use gx_state::store::ObjRef;
    let slot = |v: u32| ObjRef::from_u32(v).slot;
    ev.event_kind() == Some(EventKind::LoseLife)
        && mv.is_some_and(|mv| slot(mv.a) == slot(ev.a) && mv.a != ev.a)
        // Engine point (CR 800.4a): wrong, the life is paid for a permanent that left.
        && !gx_state::mutant::on("enter-price-paid-for-a-permanent-that-left")
}

/// Whether row `i` of `rows` (row `o` of `keys`) was a pick for a creature that can't enter any more: a card
/// revealed for amplify or a creature sacrificed for devour goes with the move of its creature, which comes
/// after it (CR 702.38a, 702.82a, 800.4a).
fn goes_with_creature<G: EmitStore>(
    g: &mut G,
    rows: &Rows<'_>,
    (i, o): (usize, usize),
    keys: &Keys,
    live: u8,
) -> bool {
    // Engine point (CR 800.4a): wrong, the card is shown though the creature left.
    if bit(&keys.amplified, o) && !gx_state::mutant::on("amplify-shows-for-a-creature-that-left") {
        return next_move(rows.rows(), i).is_some_and(|m| gone(g, rows, m, live));
    }
    // Engine point (CR 800.4a): wrong, it is sacrificed for a creature that left.
    if bit(&keys.devoured, o) && !gx_state::mutant::on("devour-sacrifices-for-a-creature-that-left")
    {
        let bf = gx_state::zone::battlefield(g.regions().n);
        return devourer(rows.rows(), i, bf).is_some_and(|m| gone(g, rows, m, live));
    }
    false
}

/// Whether row `i` of `rows` is of a copy that can't enter any more (CR 800.4a): the record that makes the
/// object a copy, once the move before it is dropped (`dropped`), or the patch with the exceptions of that copy, which
/// stands before the move (`act::entering::copying`). Both would name a patch that may have left as well.
fn copies_nothing<G: EmitStore>(
    g: &mut G,
    rows: &Rows<'_>,
    (i, dropped): (usize, bool),
    live: u8,
) -> bool {
    use crate::act::entering::copying::record_of;
    let all = rows.rows();
    let Some(ev) = all.get(i) else { return false };
    match ev.event_kind() {
        Some(EventKind::CeAdd) => dropped && record_of(ev).is_some(),
        Some(EventKind::PatchAdd) => next_move(all, i).is_some_and(|m| {
            let mine = |r: &Event| record_of(r).is_some_and(|v| v >> 24 == ev.c());
            all.get(m + 1..)
                .unwrap_or(&[])
                .iter()
                .take_while(|r| r.event_kind() != Some(EventKind::ZoneMove))
                .any(mine)
                && gone(g, rows, m, live)
        }),
        _ => false,
    }
}

/// Row `i` of `rows` (row `o` of `keys`) is about to be dropped: when it was a creature sacrificed for a
/// permanent, that permanent devoured one creature less (CR 702.82a, 800.4a).
fn not_devoured<G: EmitStore>(
    g: &mut G,
    prog: &dyn gx_view::ce::part::Program,
    rows: &mut Rows<'_>,
    (i, o): (usize, usize),
    keys: &Keys,
) {
    let bf = gx_state::zone::battlefield(g.regions().n);
    let Some((at, mv)) = bit(&keys.devoured, o)
        .then(|| devourer(rows.rows(), i, bf))
        .flatten()
        .and_then(|m| Some((m, *rows.rows().get(m)?)))
    else {
        return;
    };
    let per = entry_of(g, prog, rows.rows(), &mv).map_or(0, |e| u32::from(e.devour));
    super::entry::devour::uncount(rows, at, per);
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

/// Where a rebuilt read-ahead-stage frame goes on ([`super::entry::rebuilt_ahead`]): `cursor` is the
/// first row not final yet, for a frame that saved a place (`ahead`); `entering` is false when the
/// token asked about is gone, and when the question is not about one: phase 1 then finds who is asked next.
fn ahead_place(ahead: bool, entering: bool, cursor: usize) -> Result<usize, usize> {
    match (ahead, entering) {
        (false, _) => Ok(0),
        (true, true) => Ok(cursor + 1),
        (true, false) => Err(cursor),
    }
}

fn rebuilt_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    keys: &Keys,
    rows: &mut Rows<'_>,
) -> Result<crate::act::Acted, StepError> {
    let (batch, mut cursor) = load(cx, f, rows)?;
    // `cursor` is the first row not final yet, `here` the one the question is about.
    let mut here = super::decode::asked_row(f, rows, cursor)?;
    let ahead = f.pc == super::AHEAD && cursor > 0;
    cursor = turns::first(cursor, ahead);
    let live = cx.live_mask();
    super::super::sba::forget_left(cx, f.below)?;
    repl::milled::settle(cx.g, rows, live);
    // `i` is the row looked at, `o` its number before any drop: the row of
    // `keys`' bits.
    let (mut i, mut o) = (0, 0);
    // The move right before the row looked at, when it is gone: a land's reveal or its price goes with it.
    let mut land_gone = None;
    let mut entering = keys.entering;
    while let Some(ev) = rows.ev.get(i).filter(|_| i < rows.n).copied() {
        let mut lost = keys.held(o) && !crate::act::entering::resolves(cx.g, rows.rows(), i);
        // What was shown as a permanent enters goes with the permanent.
        lost |= keys.shown(o) && land_gone.is_some();
        lost |= paid_to_enter(land_gone, &ev);
        lost |= goes_with_creature(cx.g, rows, (i, o), keys, live);
        lost |= copies_nothing(cx.g, rows, (i, land_gone.is_some()), live);
        // The moves stand before the tokens made in place of them; damage that was replaced is no row any more.
        lost |= repl::rider::orphan(rows.rows(), i, live);
        o += 1;
        if !(lost || leaves_gone(rows, i, live) || gone(cx.g, rows, i, live)) {
            i += 1;
            land_gone = last_move(land_gone, ev, None);
            continue;
        }
        land_gone = last_move(land_gone, ev, Some(ev));
        not_devoured(cx.g, cx.env.derive.prog, rows, (i, o - 1), keys);
        let passed = i < cursor;
        if i == here {
            entering = false;
            rows.result &= !crate::replace::result::OWN_APPLIED;
        }
        rows.remove(i);
        cursor -= usize::from(passed);
        here -= usize::from(i < here);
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
            here -= usize::from(i < here);
            o += 1;
        }
        // The lifelink gain is staged after the damage rows ahead of its own,
        // not beside it (`replace::lifelink`): take this row's share off it.
        if passed && !gain_gone && ev.event_kind() == Some(EventKind::DamageDealt) {
            crate::replace::lifelink::unstage_share(rows, i, &ev);
        }
    }
    super::entry::devour::drop_empty(rows, &mut cursor);
    if f.pc == super::ENTRY {
        return rebuilt_entry(cx, f, rows, batch);
    }
    translate(cx, rows, &keys.entries, &keys.applied_union)?;
    if f.pc == super::AHEAD {
        let at = ahead_place(ahead, entering, cursor);
        return super::entry::rebuilt_ahead(cx, f, rows, (batch, at));
    }
    if entering {
        keep_entry(rows, cursor);
    }
    let env = &mut *cx.env;
    let next = repl::phase1(&mut *cx.g, &mut *cx.d, &mut env.derive, rows, cursor, None)
        .map_err(|e| step_error(e.into(), f))?;
    carry_on(cx, rows, batch, next).map_err(|e| step_error(e, f))
}

/// The entry of the token that row `cursor` creates stays as it is staged (CR 614.12).
pub(super) fn keep_entry(rows: &mut Rows<'_>, cursor: usize) {
    // Engine point (CR 614.12, wrong): the entry is staged once more after a departure.
    if !gx_state::mutant::on("rebuilt-entry-staged-again")
        && let Some(ev) = rows.rows().get(cursor)
    {
        rows.entered = crate::replace::creation::slot(ev);
    }
}

/// Finishes rebuilding a `Replace(ENTRY)` frame after a departure (CR 800.4a,
/// 614.12): phase 1 already completed before `ENTRY` was entered, so re-suspend
/// in `ENTRY` if any pending mark remains, else commit the surviving rows (or
/// `EmptyBatch` when none remain).
fn rebuilt_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
    batch: u16,
) -> Result<crate::act::Acted, StepError> {
    let n = super::entry::zone_seats(cx);
    let pending = rows.rows().iter().any(|ev| {
        crate::act::entering::chosen::pending(ev) || gx_state::event::emit::pile::order_waits(ev, n)
    });
    super::under_mark(cx, |cx| {
        cx.pop().map_err(crate::act::ActError::Frame)?;
        if pending {
            let frame =
                super::suspend_entry::<J, L, G>(cx.g, cx.d, cx.log, rows, batch, cx.env.staging)
                    .map_err(crate::act::ActError::Frame)?;
            Ok(crate::act::Acted::waits(rows, frame, batch))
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

fn bit(set: &[u64; HELD_WORDS], i: usize) -> bool {
    set.get(i / 64).is_some_and(|w| w & (1 << (i % 64)) != 0)
}

impl Keys {
    /// Whether row `i` had every operand live before the departure.
    fn held(&self, i: usize) -> bool {
        bit(&self.held, i)
    }

    /// Whether row `i` was the reveal of a land the batch puts onto the battlefield.
    fn shown(&self, i: usize) -> bool {
        bit(&self.shown, i)
    }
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
    let to = build_translation((&*cx.g, &mut *cx.d, &mut cx.env.derive), entries)
        .map_err(super::super::derive_error)?;
    for a in rows.applied.iter_mut().take(rows.n) {
        *a = remap_set(*a, &to);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
