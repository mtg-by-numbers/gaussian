//! `gx-core::control::replace::entry`: the `Replace` frame's entry stage
//! (CR 614.1c, 614.12, 607.2, 607.2f, 205.3m, 105.1, 701.27i, 800.4a).
//!
//! Holds the batch after phase 1, asking each pending mark row in turn via a
//! `Choose` frame above `Replace`, then commits phases 2 to 4 in one batch.
//! A departed chooser (CR 800.4a) or empty offer drops the mark row.

use gx_state::event::Event;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer as _;

use super::{
    Ctx, Flow, FrameRef, GameStore, Off, StepError, act, choose, load, packed, step_error,
    under_mark,
};
use crate::act::entering::chapter::READ_AHEAD_LINK;
use crate::legal::operand::{OBJECT_BASE, Ref};
use crate::replace::{self as repl, Rows};

mod attacks;
pub(in crate::control) use attacks::subject;
mod becomes;
mod copy;
pub(super) mod counters;
pub(super) mod devour;
mod placing;
pub(super) mod price;
pub(super) mod tribute;
pub(crate) mod tucked;
mod turn;
pub(super) mod turns;
use copy::{copied_value, copy_none, copy_staged};
pub(in crate::control) use copy::{copy_choice, copy_options};

/// The number of seats that the zone numbers of a batch go by: the layout's, which a game of fewer players does not
/// fill ([`Ctx::layout_seats`]; CR 400.1). For three players on four seats the battlefield would else be read as the
/// command zone.
pub(super) fn zone_seats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> usize {
    // Engine point (CR 400.1): wrong, they go by the number of players.
    if gx_state::mutant::on("batch-zones-go-by-the-players") {
        return cx.seats();
    }
    cx.layout_seats()
}

/// Reads staged event row `i` from `Replace` frame `f`.
fn frame_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: &Off,
    i: usize,
) -> Event {
    if packed::is(f) {
        return packed::row(cx.g, f, o, i);
    }
    plain_row(cx, f, o, i)
}

/// [`frame_row`] of a frame that is not packed.
#[inline(always)]
fn plain_row<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: &Off,
    i: usize,
) -> Event {
    let at = f.at as usize + o.rows() + 16 * i;
    let (lo, hi) = (cx.read(at, 8), cx.read(at + 8, 8));
    let row = (u128::from(hi) << 64 | u128::from(lo)).to_le_bytes();
    Event::from_bytes(&row)
}

/// The link of `ev` when it is a mark row of a batch that waits for its answer; `ahead`: at the `AHEAD` stage.
#[inline(always)]
pub(super) fn asks(ev: &Event, ahead: bool) -> Option<u16> {
    if !ahead && crate::act::entering::aura::object_pending(ev) {
        return Some(crate::act::entering::aura::HOST_TAG);
    }
    crate::act::entering::chosen::link_of(ev).filter(|_| {
        crate::act::entering::chosen::pending(ev)
            && (!ahead || crate::act::entering::chosen::is_ahead(ev))
    })
}

/// The staged mark row of `f` still waiting for its controller's answer: its row
/// index and link (CR 614.1c, 614.12). A frame at the `AHEAD` stage asks the early marks of one player
/// ([`turns`]), in turn order with the others ([`turn_first`]).
pub(super) fn pending_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(usize, u16)> {
    let o = Off::at(G::SLOTS);
    let k = cx.read(f.at as usize + o.count(), 2) as usize;
    let step = cx.read(f.at as usize + o.step(), 1) as u16;
    let ahead = step == super::AHEAD;
    if step == super::CHOOSE {
        // CR 616.1e: only the choice of the object the row at the cursor makes.
        let cursor = cx.read(f.at as usize + o.cursor(), 2) as usize;
        let mv = frame_row(cx, f, &o, cursor);
        return (cursor + 1..k).find_map(|i| {
            let ev = frame_row(cx, f, &o, i);
            let link = crate::act::entering::chosen::link_of(&ev)?;
            crate::act::entering::chosen::own_asked(&mv, &ev).then_some((i, link))
        });
    }
    // The order of cards that go into a library waits until every replacement has applied (CR 401.4, 616.1).
    let late = |ev: &Event| ahead && crate::act::placed::is(ev);
    let n = zone_seats(cx);
    let any = first_mark(cx, f, (&o, k), |ev| {
        let order = gx_state::event::emit::pile::order_waits(ev, n);
        let mark = asks(ev, false).filter(|_| !late(ev));
        mark.or(order.then_some(tucked::TAG))
    })?;
    if !ahead {
        return Some(any);
    }
    let cursor = cx.read(f.at as usize + o.cursor(), 2) as usize;
    let row = |g: &mut G, i: usize| packed::any_row(g, f, &o, i);
    // A creature type is the last early choice of its player (`retype::asked_early`): no rule puts it before
    // the others, only before the counters.
    let first = [false, true].into_iter().find_map(|types| {
        let early =
            |ev: &Event| asks(ev, true).filter(|&l| types || l != crate::chosen::CHOSEN_TYPE_LINK);
        first_mark(cx, f, (&o, k), early).filter(|m| turns::belongs(cx.g, (cursor, m.0, k), row))
    });
    let Some(first) = first else {
        return turns::earlier(cx.g, (cursor, any.0), row).then_some(any);
    };
    if any.0 < first.0 && turn_first(mark_seat(cx, f, any.0), mark_seat(cx, f, first.0)) {
        return Some(any);
    }
    Some(first)
}

/// The first row of `f` (`k` rows) that `find` answers for with [`asks`], and its link.
fn first_mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, k): (&Off, usize),
    find: impl Fn(&Event) -> Option<u16>,
) -> Option<(usize, u16)> {
    if packed::is(f) {
        return packed::first(cx.g, f, o, find);
    }
    (0..k).find_map(|i| find(&plain_row(cx, f, o, i)).map(|link| (i, link)))
}

/// Whether the first waiting mark, answered by `any`, is asked before the first early one, answered by
/// `early`, which stands behind it: when another player answers it. That player comes first in turn order,
/// as the rows of the batch do (CR 101.4; `replace::apnap`), so every mark of a player before `early` is
/// asked before theirs. Among the marks of one player the early ones come first.
pub(super) fn turn_first(any: Option<u8>, early: Option<u8>) -> bool {
    any != early && !turns::out_of_turn()
}

/// The seat that chooses for staged mark `row` of `f`: the entering
/// permanent's controller-to-be (CR 614.1c, 614.12, 110.2a, 707.2).
fn mark_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Option<u8> {
    let o = Off::at(G::SLOTS);
    let mark = frame_row(cx, f, &o, row);
    if crate::act::placed::is(&mark) {
        return Some(mark.seat());
    }
    let me = mark.a;
    let slot = gx_state::store::ObjRef::from_u32(me).slot;
    for i in (0..row).rev() {
        let m = frame_row(cx, f, &o, i);
        if m.event_kind() == Some(gx_state::event::EventKind::ZoneMove)
            && gx_state::store::ObjRef::from_u32(m.a).slot == slot
        {
            // CR 303.4f: the player the Aura enters under, when the move names one.
            if m.seat() != gx_state::event::SEAT_NONE
                && crate::act::entering::aura::host_pending(&frame_row(cx, f, &o, row))
            {
                return Some(m.seat());
            }
            return crate::act::entering::chosen::chooser_in(cx.g, &[m], 1, me);
        }
        if crate::act::entering::turn::is_turn(&m) && m.a == me {
            return turn::seat(cx, f, usize::from(slot), me);
        }
    }
    crate::act::entering::chosen::chooser_in(cx.g, &[], 0, me)
}

/// The number of chapters the read-ahead choice staged in `f` offers: the final
/// chapter number of the entering Saga's face (CR 702.155b), `None` when the first
/// mark still waiting is no read-ahead choice. The mark row names the object the
/// move makes, and the move before it names the card and face.
pub(in crate::control) fn ahead_chapters<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u8> {
    let (row, link) = pending_mark(cx, f)?;
    if link != READ_AHEAD_LINK {
        return None;
    }
    let (card, face) = copy::entering_face(cx, f, row)?;
    let prog = cx.env.derive.prog;
    Some(prog.final_chapter(card, face))
}

/// The link of the entry choice open in `f` ([`crate::chosen`]), `None` when no mark waits
/// (CR 614.1c). Read-only: nothing in the engine calls it.
#[cold]
#[inline(never)]
pub(in crate::control) fn asked_link<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u16> {
    Some(pending_mark(cx, f)?.1)
}

/// What the choice of kind `k` ([`gx_prog::chosen`]) staged in `f` may not offer
/// (CR 614.1c): the entering face's [`gx_prog::enter::Entry::except`] less 1, a
/// colour's index ("a colour other than black", CR 105.1); of a player choice any
/// value is the chooser ("an opponent", CR 102.3). `None` when the first mark still
/// waiting is of another kind or excludes nothing.
pub(in crate::control) fn entry_except<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    k: u8,
) -> Option<u8> {
    let (row, link) = pending_mark(cx, f)?;
    // CR 102.3, 616.1b: "an opponent of your choice" may control it, never the chooser.
    if link == crate::chosen::ENTERS_UNDER_LINK {
        let any = gx_state::mutant::on("enters-under-anyone");
        return (k == gx_prog::chosen::kind::PLAYER && !any).then_some(0);
    }
    if gx_prog::chosen::of_link(link) != Some(k) {
        return None;
    }
    let e = copy::entering_entry(cx, f, row)?;
    let ex = if e.choose[1] == k
        && e.choose[0] != k
        && !gx_state::mutant::on("second-enter-except-ignored")
    {
        e.except_also
    } else {
        e.except
    };
    ex.checked_sub(1)
}

/// The `Choose` kind a mark link asks for.
fn mark_kind(link: u16) -> u8 {
    // CR 303.4f: a host choice is posed in the type kind's frame, which reads
    // its host list from this frame (`choose::chosen`).
    if link == crate::act::entering::aura::HOST_TAG || link == crate::chosen::ENTRY_COPY_LINK {
        return choose::kind::TYPE;
    }
    if link == crate::chosen::ENTERS_UNDER_LINK {
        return choose::kind::PLAYER;
    }
    // Any other mark that is no kept value (read ahead, riot, a price) lists
    // options as a word choice does.
    gx_prog::chosen::of_link(link)
        .and_then(gx_prog::chosen::row)
        .map_or(choose::kind::WORD, |r| choose::frame_kind(r.ask))
}

/// The `Replace` frame's entry stage (CR 614.1c, 614.12, 607.2): asks the
/// controller-to-be of the first staged move whose entry chooses; a chooser who
/// left (CR 800.4a), or a program with nothing to offer, drops that mark row and the
/// permanent enters with no choice; with no mark left, phases 2 to 4 commit the batch.
pub(super) fn entry_run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let Some((row, link)) = pending_mark(cx, f) else {
        return entry_commit(cx, f);
    };
    if packed::is(f) && !packed::holds(cx.g, f, row) {
        return packed::again(cx, f, false).map(|()| Flow::Continue);
    }
    if link == tucked::TAG {
        return tucked::run(cx, f, row);
    }
    let seats = cx.seats();
    let live = cx.live_mask();
    let seat = mark_seat(cx, f, row).filter(|&s| choose::has(live, s) && usize::from(s) < seats);
    if crate::act::entering::picks::is_pick(link) {
        return devour::run(cx, f, (row, link, seat));
    }
    if link == crate::act::entering::aura::HOST_TAG
        && (attacks::alone(cx, f, row)? || placing::settled(cx, f, row)?)
    {
        return Ok(Flow::Continue);
    }
    if let Some(flow) = special_run(cx, f, (row, link, seat))? {
        return Ok(flow);
    }
    if seat.is_some() && bars_counter(cx, f, (row, link))? {
        return uncounted(cx, f, (row, link)).map(|()| Flow::Continue);
    }
    let askable = seat.is_some()
        && if link == crate::act::entering::aura::HOST_TAG {
            // CR 303.4f: no legal object left to choose: the Aura enters
            // unattached and the state-based check puts it into its owner's
            // graveyard (704.5m).
            seat.is_some_and(|s| hosts(cx, f, (row, s), |_| false).is_some_and(|n| n > 0))
        } else if link == crate::chosen::ENTRY_COPY_LINK {
            seat.is_some_and(|s| copy_options(cx, f, (row, s), |_| false).is_some_and(|n| n > 0))
        } else {
            // One that is no kept value (riot, unleash, a price, read ahead) always has an answer.
            gx_prog::chosen::of_link(link).is_none_or(|k| {
                let rule = entry_except(cx, f, k);
                match k {
                    gx_prog::chosen::kind::NAME => {
                        choose::name::any(cx.env.derive.prog, rule.unwrap_or(0))
                    }
                    _ => choose::any_candidate(cx.env.derive.prog, k, rule),
                }
            })
        };
    let Some(seat) = seat.filter(|_| askable) else {
        if link == crate::chosen::ENTRY_COPY_LINK {
            return copy_none(cx, f, row).map(|()| Flow::Continue);
        }
        if link == crate::chosen::ENTERS_UNDER_LINK {
            return under_none(cx, f, row).map(|()| Flow::Continue);
        }
        return entry_drop(cx, f, row);
    };
    let spec = choose::Spec {
        kind: mark_kind(link),
        seat,
        min: 1,
        max: 1,
        apnap: false,
        dest: f.at,
        reg: 0,
    };
    packed::ask(cx, f, &spec)?;
    Ok(Flow::Continue)
}

/// Handles tribute, entry price, and coin-flip form marks before posing a choice.
fn special_run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, link, seat): (usize, u16, Option<u8>),
) -> Result<Option<Flow>, StepError> {
    if link == crate::chosen::TRIBUTE_LINK {
        return tribute::run(cx, f, (row, seat)).map(Some);
    }
    if link == crate::chosen::ENTER_PRICE_LINK {
        return price::run(cx, f, (row, seat));
    }
    becomes::coin_run(cx, f, (row, link, seat))
}

/// Whether the choice `link` of staged mark `row` of `f` offers a +1/+1 counter that can't be put on the entering
/// permanent (CR 614.17b), so that there is no choice: riot gives haste, unleash nothing, and tribute isn't paid by the
/// opponent chosen for it.
fn bars_counter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, link): (usize, u16),
) -> Result<bool, StepError> {
    use crate::chosen::{RIOT_LINK, TRIBUTE_LINK, UNLEASH_LINK};
    if !matches!(link, RIOT_LINK | UNLEASH_LINK | TRIBUTE_LINK)
        || !cx.env.derive.prog.has_cant_move()
        // Engine point (CR 614.17b): wrong, a counter that can't be put is offered as it enters.
        || gx_state::mutant::on("barred-entry-counter-offered")
    {
        return Ok(false);
    }
    let bad = |e: repl::ReplError| step_error(e.into(), f);
    let mut rows = repl::take_rows(&mut cx.env.derive.work).map_err(bad)?;
    let out = load(cx, f, &mut rows).and_then(|_| {
        let staged = rows.rows();
        let me = staged.get(row).map_or(0, |m| m.a);
        let plus = u32::from(gx_view::sba_cand::counter::PLUS_ONE);
        let put = staged.iter().skip(row + 1).find(|e| {
            e.event_kind() == Some(gx_state::event::EventKind::AddCounters)
                && e.a == me
                && e.c() & 0xff == plus
        });
        put.map_or(Ok(false), |ev| {
            repl::barred(cx.g, cx.d, &mut cx.env.derive, (ev, staged)).map_err(bad)
        })
    });
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

/// Settles staged mark `row` of `f` as its choice `link` goes without the counter ([`bars_counter`]).
fn uncounted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, link): (usize, u16),
) -> Result<(), StepError> {
    let value = match link {
        crate::chosen::RIOT_LINK => crate::chosen::RIOT_HASTE,
        _ => crate::chosen::UNLEASH_DECLINED,
    };
    let at = packed::spot(cx.g, f, &Off::at(G::SLOTS), row)? + 8;
    answer_counter(cx, f, row, at, link, value)
}

/// Commits phases 2 to 4 on an entry-stage frame whose marks are all answered, or goes on with
/// phase 1 where it stopped for them.
fn entry_commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let buried = super::buried::before(cx, f)?;
    let o = Off::at(G::SLOTS);
    let step = cx.read(f.at as usize + o.step(), 1) as u16;
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(crate::act::ActError::Replace(e), f))?;
    let out = match step {
        super::AHEAD => ahead_finish(cx, f, &mut rows),
        super::CHOOSE => own_finish(cx, f, &mut rows),
        _ => entry_finish(cx, f, &mut rows),
    };
    cx.env.derive.work.put_repl(rows.into_buf());
    match out {
        Ok(acted) => {
            crate::control::sba::resumed(cx, acted)?;
            if let (act::Acted::Done { .. }, Some(b)) = (acted, buried) {
                super::buried::after(cx, b)?;
            }
            Ok(Flow::Continue)
        }
        Err(e) => Err(e),
    }
}

/// Runs phase 1 on the batch of a read-ahead-stage frame whose choices are
/// all answered, from the place it stopped at, then goes on as any phase 1 does: the next replacement
/// choice, the entry stage for the marks left, or phases 2 to 4.
fn ahead_finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
) -> Result<act::Acted, StepError> {
    let (batch, cursor) = load(cx, f, rows)?;
    if rows
        .rows()
        .iter()
        .filter_map(crate::act::entering::chosen::link_of)
        .any(crate::act::entering::chosen::is_first)
    {
        return copy_staged(cx, f, rows, (batch, cursor));
    }
    let from = go_on(f, rows, cursor)?;
    let next = repl::phase1(&mut *cx.g, &mut *cx.d, &mut cx.env.derive, rows, from, None)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    super::carry_on(cx, rows, batch, next).map_err(|e| step_error(e, f))
}

/// Goes on with phase 1 at the row whose object's own choice was just answered (CR 616.1f): the
/// effects that still apply to it, then the rows after it.
fn own_finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
) -> Result<act::Acted, StepError> {
    super::check_numbering(cx).map_err(|e| step_error(e, f))?;
    let (batch, at) = load(cx, f, rows)?;
    // Engine point (CR 614.5, wrong): the effects this entering has met are forgotten.
    if gx_state::mutant::on("own-entry-choice-forgets-applied")
        && let Some(a) = rows.applied.get_mut(at)
    {
        *a = gx_view::repl_index::EMPTY;
    }
    // A created token's entry is staged (CR 616.1g).
    super::rebuild::keep_entry(rows, at);
    let next = repl::phase1(&mut *cx.g, &mut *cx.d, &mut cx.env.derive, rows, at, None)
        .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    super::carry_on(cx, rows, batch, next).map_err(|e| step_error(e, f))
}

/// The row phase 1 goes on from on `rows` of read-ahead-stage frame `f` with `cursor`: the first one
/// not final yet. At the first row of a player nothing is settled; the token asked about is past its
/// creation ([`Rows::entered`], CR 616.1g).
fn go_on(f: FrameRef, rows: &mut Rows<'_>, cursor: usize) -> Result<usize, StepError> {
    let from = turns::place(cursor).saturating_sub(1);
    if turns::is_turn(cursor) {
        return Ok(from);
    }
    let row = super::decode::asked_row(f, rows, cursor)?;
    if let Some(ev) = rows.rows().get(row) {
        rows.entered = repl::creation::slot(ev);
    }
    Ok(from)
}

/// Pops the entry-stage frame and commits its final batch (phases 2 to 4).
fn entry_finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
) -> Result<act::Acted, StepError> {
    let (batch, _cursor) = load(cx, f, rows)?;
    under_mark(cx, |cx| {
        cx.pop().map_err(act::ActError::Frame)?;
        let env = &mut *cx.env;
        let done = act::commit_done::<J, L, G>(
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
        )?;
        if cfg!(debug_assertions) {
            crate::act::entering::copying::wrong_records::<J, L, G>(
                cx.g,
                cx.d,
                cx.log,
                &mut env.derive,
                rows,
            )?;
        }
        Ok(done)
    })
    .map_err(|e| step_error(e, f))
}

/// Drops staged mark `row` of the entry-stage frame `f` and puts the batch back in
/// its entry stage (CR 800.4a: no choice is made, the permanent still enters). The
/// frame is popped and pushed again: a row cannot be removed in place.
#[cold]
#[inline(never)]
fn entry_drop<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Result<Flow, StepError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(crate::act::ActError::Replace(e), f))?;
    let out = entry_drop_with(cx, f, row, &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out.map(|()| Flow::Continue)
}

fn entry_drop_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let (batch, cursor) = load(cx, f, rows)?;
    let k = rows.n;
    rows.remove(row);
    let cursor = turns::moved(f.pc, cursor, (row, k), rows);
    put_back(cx, f, rows, (batch, cursor), false)
}

/// Pops `f` and suspends its batch again, now `rows`, at the same stage and row: with `pack` packed, as
/// the plain frame left no room for its question.
pub(super) fn put_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &Rows<'_>,
    (batch, cursor): (u16, usize),
    pack: bool,
) -> Result<(), StepError> {
    let o = Off::at(G::SLOTS);
    let step = cx.read(f.at as usize + o.step(), 1) as u16;
    put_back_at(cx, f, rows, (step, batch, cursor), pack)
}

/// [`put_back`] at stage `step`.
fn put_back_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &Rows<'_>,
    (step, batch, cursor): (u16, u16, usize),
    pack: bool,
) -> Result<(), StepError> {
    under_mark(cx, |cx| {
        cx.pop().map_err(act::ActError::Frame)?;
        let to = super::Open {
            batch,
            cursor,
            cand: gx_view::repl_index::EMPTY,
            own_cand: false,
            decider: 0,
        };
        let pay = &*cx.env.staging;
        super::suspend_step::<J, L, G>((step, pack), cx.g, cx.d, cx.log, rows, &to, pay)
            .map_err(act::ActError::Frame)?;
        Ok(())
    })
    .map_err(|e| step_error(e, f))
}

/// The player choice `link` of staged mark `row` of `f` is answered with seat `value`: when the entry looks at
/// that opponent's hand, the one who chose looks now, before the next choice is asked (CR 701.20e, 614.12a).
fn look_at_chosen_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    link: u16,
    value: u16,
) -> Result<(), StepError> {
    // Engine point `entry-look-skipped`: the next choice is made without the look (wrong, CR 701.20e).
    if link != crate::chosen::CHOSEN_PLAYER_LINK
        || gx_state::mutant::on("entry-look-skipped")
        || !copy::entering_entry(cx, f, row)
            .is_some_and(|e| e.flags & gx_prog::enter::flags::LOOK_AT_HAND != 0)
        || usize::from(value) >= cx.seats()
    {
        return Ok(());
    }
    let Some(viewer) = mark_seat(cx, f, row) else {
        return Ok(());
    };
    let owner = value as u8;
    choose::library::look_at_zone(
        cx,
        viewer,
        (owner, gx_state::zone::hand(usize::from(owner))),
        usize::MAX,
    )?;
    Ok(())
}

/// Answers the entry choice the `Choose` frame above `f` posed: writes `value` into
/// the first staged mark row still waiting (CR 614.1c, 614.12), or drops that row
/// when no choice was made (the chooser left, CR 800.4a).
pub(in crate::control) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    value: Option<u16>,
) -> Result<(), StepError> {
    let Some((row, link)) = pending_mark(cx, f) else {
        return Ok(());
    };
    if link == crate::chosen::TRIBUTE_LINK {
        return tribute::answer(cx, f, row, value);
    }
    if link == tucked::TAG {
        return tucked::answer(cx, f, row, value);
    }
    let Some(value) = value else {
        if link == crate::chosen::ENTRY_COPY_LINK {
            return copy_none(cx, f, row);
        }
        if link == crate::chosen::ENTERS_UNDER_LINK {
            return under_none(cx, f, row);
        }
        entry_drop(cx, f, row)?;
        return Ok(());
    };
    let o = Off::at(G::SLOTS);
    let at = packed::spot(cx.g, f, &o, row)? + 8;
    if link == crate::act::entering::aura::HOST_TAG {
        let mark = frame_row(cx, f, &o, row);
        if crate::act::joins::asked(&mark) {
            return attacks::answer(cx, f, row, u32::from(value));
        }
        if crate::act::placed::is(&mark) {
            return placing::answer(cx, f, row, u32::from(value));
        }
        return answer_host(cx, f, (row, at), value);
    }
    if link == crate::chosen::ENTER_PRICE_LINK {
        let seat = mark_seat(cx, f, row).ok_or(StepError::BadFrame(f.at))?;
        let pays = value != crate::chosen::ENTER_PRICE_DECLINE;
        return price::settle(cx, f, row, (seat, pays.then_some(&[])));
    }
    if link == crate::chosen::COUNTER_CHOICE_LINK {
        return counters::settle(cx, f, row, value);
    }
    if link == crate::chosen::CHOSEN_SIZE_LINK
        && let Some(template) = copy::entering_entry(cx, f, row)
            .and_then(|e| e.becomes.get(usize::from(value)).copied())
            .filter(|&t| t != 0)
    {
        return becomes::settle(cx, f, row, value, template);
    }
    if link == crate::chosen::RIOT_LINK || link == crate::chosen::UNLEASH_LINK {
        return answer_counter(cx, f, row, at, link, value);
    }
    if link != READ_AHEAD_LINK {
        cx.set(at, 4, u64::from(link) | u64::from(value) << 16)?;
        look_at_chosen_hand(cx, f, row, link, value)?;
        if matches!(
            link,
            crate::chosen::CHOSEN_TYPE_LINK | crate::chosen::CHOSEN_PLAYER_LINK
        ) {
            return regather(cx, f, (row, value));
        }
        return price::pay_life(cx, f, (row, link), value);
    }
    // CR 702.155b: the answer's index i is chapter i + 1 (never 0), and the
    // Saga enters with that many lore counters.
    let n = value.saturating_add(1);
    // Engine point (CR 715.3b): the Saga enters with one lore counter, whatever
    // chapter was chosen.
    let n = if gx_state::mutant::on("read-ahead-enters-with-one") {
        1
    } else {
        n
    };
    cx.set(at, 4, u64::from(link) | u64::from(n) << 16)?;
    raise_lore(cx, f, row, n)
}

/// Settles the host mark at `row` of `f`, its operand at `at`, by target operand `value`: the row names the
/// player, or the permanent live (CR 303.4f).
fn answer_host<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, at): (usize, usize),
    value: u16,
) -> Result<(), StepError> {
    let slot = match crate::legal::operand::target(u32::from(value)) {
        Ref::Seat(s) => {
            let host = gx_state::event::emit::player_host(s).to_u32();
            return cx.set(at, 4, u64::from(host));
        }
        Ref::Object(slot) => slot,
    };
    let r = cx.g.regions();
    let inc = r.slots.get(usize::from(slot)).map(|s| s.incarnation);
    let Some(incarnation) = inc else {
        entry_drop(cx, f, row)?;
        return Ok(());
    };
    let host = gx_state::store::ObjRef { slot, incarnation };
    cx.set(at, 4, u64::from(host.to_u32()))
}

/// Answers the pending "enters under" mark `row` of `f` for a chooser who left the game, or who has no
/// opponent: it enters under the player it would have (CR 616.1b), so not at all when that player left
/// (CR 800.4a, 800.4b).
#[cold]
#[inline(never)]
fn under_none<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
) -> Result<(), StepError> {
    let seat = mark_seat(cx, f, row).unwrap_or(0);
    let at = packed::spot(cx.g, f, &Off::at(G::SLOTS), row)? + 8;
    let link = u64::from(crate::chosen::ENTERS_UNDER_LINK);
    cx.set(at, 4, link | u64::from(seat) << 16)
}

/// Gathers the entry grants again for the object whose type or player mark `row` was just
/// answered with `ty` (CR 614.12, 616.1f): a type it takes as it enters can
/// switch on a grant it did not meet before, and its counters may be counted by the choice. The batch goes back into its
/// stage when a row was added; no question is asked again.
fn regather<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, ty): (usize, u16),
) -> Result<(), StepError> {
    let early = act::entering::chosen::is_ahead(&frame_row(cx, f, &Off::at(G::SLOTS), row));
    if !early && !cx.env.derive.prog.has_entry_grants() {
        return Ok(());
    }
    let mut rows = repl::take_rows(&mut cx.env.derive.work)
        .map_err(|e| step_error(crate::act::ActError::Replace(e), f))?;
    let out = regather_with(cx, f, (row, ty), &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    out
}

fn regather_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, ty): (usize, u16),
    rows: &mut Rows<'_>,
) -> Result<(), StepError> {
    let (batch, cursor) = load(cx, f, rows)?;
    let retyped = crate::act::entering::retype::after_choice(
        &mut *cx.g,
        &mut *cx.d,
        &mut cx.env.derive,
        rows,
        (row, ty),
    )
    .map_err(|e| step_error(act::ActError::Replace(e), f))?;
    if retyped {
        put_back(cx, f, rows, (batch, cursor), false)
    } else {
        Ok(())
    }
}

/// Raises the lore `AddCounters` row after staged mark `row` of `f` (the
/// amount-1 row `act::entering::chapter` staged for the same object, merged
/// with any granted lore counters) to `n` lore counters (CR 702.155b, 715.3b):
/// its amount grows by `n - 1`.
fn raise_lore<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    n: u16,
) -> Result<(), StepError> {
    let o = Off::at(G::SLOTS);
    let k = cx.read(f.at as usize + o.count(), 2) as usize;
    let me = frame_row(cx, f, &o, row).a;
    let lore = u32::from(gx_view::sba_cand::counter::LORE);
    for i in row + 1..k {
        let ev = frame_row(cx, f, &o, i);
        if ev.event_kind() == Some(gx_state::event::EventKind::AddCounters)
            && ev.a == me
            && ev.c() & 0xff == lore
        {
            let amount = (ev.c() >> 8)
                .saturating_add(u32::from(n).saturating_sub(1))
                .min(0xFFFF);
            // Bytes 12 to 15 of the row: its `c` and its flag and seat byte.
            let b = ev.with_c(lore | amount << 8).to_bytes();
            let word = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
            let at = packed::spot(cx.g, f, &o, i)? + 12;
            return cx.set(at, 4, u64::from(word));
        }
    }
    Ok(())
}

/// Records a riot or unleash answer; a declined one drops the +1/+1 counter.
fn answer_counter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    at: usize,
    link: u16,
    value: u16,
) -> Result<(), StepError> {
    let stored = kept_value(cx, f, row, link, value);
    cx.set(at, 4, u64::from(link) | u64::from(stored) << 16)?;
    if link == crate::chosen::RIOT_LINK {
        // CR 702.136a: "If you don't, it gains haste": no additional counter.
        if value == crate::chosen::RIOT_HASTE && !gx_state::mutant::on("riot-haste-keeps-counter") {
            return set_plus_one(cx, f, (row, 0));
        }
    } else if (value == crate::chosen::UNLEASH_DECLINED
        && !gx_state::mutant::on("unleash-decline-keeps-counter"))
        // Engine point (CR 702.98a): the creature that took unleash enters with
        // no counter either.
        || (value != crate::chosen::UNLEASH_DECLINED
            && gx_state::mutant::on("unleash-accept-adds-none"))
    {
        // CR 702.98a: "You may have this permanent enter with an additional
        // +1/+1 counter": declining adds none.
        return set_plus_one(cx, f, (row, 0));
    }
    Ok(())
}

/// The value the mark of row `row` keeps (CR 702.136b): one mark holds the answers of every
/// instance of the object, so an answer never undoes another's: a riot answer of haste is kept
/// once given.
fn kept_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    row: usize,
    link: u16,
    value: u16,
) -> u16 {
    if link != crate::chosen::RIOT_LINK {
        return value;
    }
    let o = Off::at(G::SLOTS);
    let k = cx.read(f.at as usize + o.count(), 2) as usize;
    let this = frame_row(cx, f, &o, row);
    let mut out = value;
    for i in (0..k).filter(|&i| i != row) {
        let ev = frame_row(cx, f, &o, i);
        if ev.a != this.a || crate::act::entering::chosen::link_of(&ev) != Some(link) {
            continue;
        }
        if (ev.b >> 16) as u16 == crate::chosen::RIOT_HASTE {
            out = crate::chosen::RIOT_HASTE;
        }
    }
    out
}

/// Sets the +1/+1 `AddCounters` row after mark `row` of `f` (the amount-1 row
/// `act::entering::own` staged, merged with its other +1/+1 counters) to `earned`
/// in place of that one counter: 0 when riot chose haste or unleash declined
/// (CR 702.136a, 702.98a), N for tribute's payer (CR 702.104a); none left drops it.
fn set_plus_one<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, earned): (usize, u32),
) -> Result<(), StepError> {
    let o = Off::at(G::SLOTS);
    let k = cx.read(f.at as usize + o.count(), 2) as usize;
    let me = frame_row(cx, f, &o, row).a;
    let plus = u32::from(gx_view::sba_cand::counter::PLUS_ONE);
    for i in row + 1..k {
        let ev = frame_row(cx, f, &o, i);
        if ev.event_kind() == Some(gx_state::event::EventKind::AddCounters)
            && ev.a == me
            && ev.c() & 0xff == plus
        {
            let amount = ((ev.c() >> 8).saturating_sub(1) + earned).min(0xFFFF);
            if amount == 0 {
                return entry_drop(cx, f, i).map(|_| ());
            }
            // Bytes 12 to 15 of the row: its `c` and its flag and seat byte.
            let b = ev.with_c(plus | amount << 8).to_bytes();
            let word = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
            let at = packed::spot(cx.g, f, &o, i)? + 12;
            return cx.set(at, 4, u64::from(word));
        }
    }
    Ok(())
}

/// Finishes rebuilding a `Replace(AHEAD)` frame after a departure (CR 800.4a,
/// 702.155b): re-suspend in `AHEAD` while an early mark of its player remains, else run phase 1 on the
/// surviving rows from the place it stopped at. `cursor` is the frame's, or `Err` of the row to go on
/// from when the token asked about is gone.
pub(super) fn rebuilt_ahead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
    (batch, cursor): (u16, Result<usize, usize>),
) -> Result<crate::act::Acted, StepError> {
    let pending = cursor.is_ok_and(|at| turns::open(cx.g, rows.rows(), at).is_some());
    let next = if pending {
        None
    } else {
        let from = match cursor {
            Ok(cursor) => go_on(f, rows, cursor)?,
            Err(row) => row,
        };
        let env = &mut *cx.env;
        Some(
            repl::phase1(&mut *cx.g, &mut *cx.d, &mut env.derive, rows, from, None)
                .map_err(|e| step_error(e.into(), f))?,
        )
    };
    match next {
        Some(next) => super::carry_on(cx, rows, batch, next).map_err(|e| step_error(e, f)),
        None => under_mark(cx, |cx| {
            cx.pop().map_err(crate::act::ActError::Frame)?;
            let at = (batch, cursor.unwrap_or(0));
            let frame =
                super::suspend_ahead::<J, L, G>(cx.g, cx.d, cx.log, rows, at, cx.env.staging)
                    .map_err(crate::act::ActError::Frame)?;
            Ok(crate::act::Acted::waits(rows, frame, batch))
        })
        .map_err(|e| step_error(e, f)),
    }
}

/// The host choice the entry-stage frame `f` asks now (CR 303.4f), or the choice of what an entering creature
/// attacks (CR 508.4; [`attacks`]): the row of its first pending mark when that is such a row, and the seat that
/// chooses; `None` for any other mark.
pub(in crate::control) fn host_choice<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<(usize, u8)> {
    let (row, link) = pending_mark(cx, f)?;
    if link != crate::act::entering::aura::HOST_TAG {
        return None;
    }
    Some((row, mark_seat(cx, f, row)?))
}

/// Runs `each` on everything the entering creature of the pending row `row` may attack ([`attacks::list`]), on
/// every card that waits with it for a place in a library ([`placing::list`]), or on
/// every legal host of the Aura whose pending host row is
/// staged at `row` of `f`, for `seat`, the player it enters under (CR 303.4f),
/// as a target operand (`legal::operand::target`): players in seat order, then
/// permanents in battlefield order, until `each` answers false; returns how many it saw,
/// or `None` when the Aura or its view is gone. The Aura is the object the row
/// names, its controller set to `seat`; any controller's permanent may be
/// chosen.
pub(in crate::control) fn hosts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, seat): (usize, u8),
    mut each: impl FnMut(u32) -> bool,
) -> Option<usize> {
    let o = Off::at(G::SLOTS);
    let live = cx.live_mask();
    let ev = frame_row(cx, f, &o, row);
    if crate::act::joins::asked(&ev) {
        return attacks::list(cx, each);
    }
    if crate::act::placed::is(&ev) {
        return Some(placing::list(cx, f, row, each));
    }
    let own = ev.a;
    let si = usize::from(gx_state::store::ObjRef::from_u32(own).slot);
    // An object that enters as a copy is the copied card's Aura (CR 707.5).
    let copied = copied_value(cx, f, row);
    let made = copy::created_entry(cx, f, row, si);
    cx.pull(gx_view::derive::ViewId::Chars).ok()?;
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    let mut e = made.or_else(|| gx_view::chars::get(&v, si))?;
    e.set_controller(seat);
    if let Some(c) = copied {
        e = crate::act::entering::aura::copy_entry(prog, c, seat);
    }
    // CR 303.4f, 702.16c: a player with protection from the Aura is no legal host.
    let barred = crate::control::player_rules::protected_seats(prog, cx.g, &v, &(e, own));
    let live = live & !barred;
    let r = cx.g.regions();
    let patches = &*r.patches;
    let bf = gx_state::zone::battlefield(r.n);
    let mut n = 0;
    for s in 0..r.n as u8 {
        if crate::act::entering::aura::seat_fits(prog, live, &e, s) {
            n += 1;
            if !each(u32::from(s)) {
                return Some(n);
            }
        }
    }
    for &h in gx_state::zone::segment(r.order, r.zones, r.index, bf) {
        if crate::act::entering::aura::fits(&r, (&v, patches), prog, (si, &e), usize::from(h)) {
            n += 1;
            if !each(OBJECT_BASE + u32::from(h)) {
                break;
            }
        }
    }
    Some(n)
}
