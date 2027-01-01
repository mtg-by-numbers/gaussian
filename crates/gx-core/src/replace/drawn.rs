//! `gx-core::replace::drawn`: a draw that becomes a win, or more draws with a loss
//! of life (CR 104.2b, 121.6, 614.11; `gx_view::repl_index::drawn`), and what the
//! draws staged before a draw have done to a hand and a library.
//!
//! Draws that take the place of one draw are made one after another (CR 121.2), so
//! an effect that asks how many cards are in a hand or a library asks it anew for
//! each: [`counted`].

use super::{Event, K, Phase1, ReplError, Rows, owner_of, result, slot_of};
use gx_prog::repl::qual;
use gx_prog::spell::{Cond, cond};
use gx_state::event::EmitStore;
use gx_state::event::emit::act_kind;
use gx_state::zone::{self, ZoneKind};
use gx_view::ce::part::Program;
use gx_view::ce::part::zone_bit;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{self, Bits, ReplIndex, drawn};

/// The rows a candidate for `ev` at `cursor` is asked with: every row of the batch,
/// and for a draw those before it alone, which are done first (CR 121.2).
#[inline(always)]
pub(super) fn staged<'r>(rows: &'r Rows<'_>, cursor: usize, ev: &Event) -> &'r [Event] {
    let all = rows.rows();
    if ev.kind == K::Draw as u8 {
        return all.get(..cursor).unwrap_or(all);
    }
    all
}

/// Whether row `cursor` is a later draw of several that took the place of one: the rows before it
/// are carried out before it is looked at (CR 121.2, 121.6b), so that a player who is asked has seen
/// them, and what may take its place is what they left: a card with dredge that the first draw's
/// dredge milled, and the library under it. Rows that are done at one time with it, or that still
/// wait on an answer of their own, stay one batch.
#[inline(always)]
pub(crate) fn waits(rows: &Rows<'_>, cursor: usize) -> bool {
    cursor > 0
        && rows
            .rows()
            .get(cursor)
            .is_some_and(|e| e.kind == K::Draw as u8 || in_its_place(e) || is_about_to(e))
        && apart(rows, cursor)
}

/// Whether row `cursor` was a draw and is a routine of the effect that replaced it, still to be run
/// (`gx_prog::repl::body::act::RUN`; CR 614.6, 614.11).
#[inline(always)]
pub(crate) fn runs(rows: &[Event], cursor: usize) -> bool {
    rows.get(cursor).is_some_and(is_routine)
}

/// Whether row `cursor` is a routine in place of the draw that was there. One after damage may stand there
/// too, when that damage is gone and the row is the next one: it waits behind the others ([`behind`]).
#[inline(always)]
pub(super) fn in_place(rows: &[Event], cursor: usize) -> bool {
    rows.get(cursor).is_some_and(in_its_place)
}

/// Whether `e` is a routine that stands where one draw stood, or all the draws of one instruction.
#[inline(always)]
fn in_its_place(e: &Event) -> bool {
    is_routine(e) && (amount(e) == 0 || e.c() == WHOLE)
}

/// The third operand of a routine in place of all the draws of one instruction: no object has this number.
pub(crate) const WHOLE: u32 = u32::MAX;

/// The row of `seat` about to draw `n` cards, one instruction (CR 121.2a).
pub(crate) fn about_to_draw(seat: u8, n: u32) -> Event {
    let what = u32::from(qual::DRAWS) | n.min(u32::from(u16::MAX)) << 8;
    Event::new(K::Act, 0)
        .with_cause(act_kind::ABOUT_TO)
        .with_c(what)
        .with_seat(seat)
}

/// Whether `ev` is a player about to draw, by one instruction.
#[inline(always)]
pub(super) fn is_about_to_draw(ev: &Event) -> bool {
    is_about_to(ev) && ev.c() & 0xFF == u32::from(qual::DRAWS)
}

/// The draws that an effect made at row `at` of the draw that was there, in a batch of `had` rows, are one
/// instruction: where some effect is on such a one, they become one row that is about to draw them all, which it
/// meets before any of them is looked at (CR 121.2a, 616.1f, 616.1g).
#[inline(always)]
pub(super) fn again<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ic: (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (at, was, had): (usize, &Event, usize),
) {
    if was.kind == K::Draw as u8 && ic.0.kinds() & K::Act.mask() != 0 {
        regroup(g, prog, ic, rows, (at, was, had));
    }
}

/// The rest of [`again`].
#[cold]
#[inline(never)]
fn regroup<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (at, was, had): (usize, &Event, usize),
) {
    // Engine point (CR 121.2a, 616.1f, wrong): only what a spell or ability says is an instruction.
    let Some(more) = (rows.n.checked_sub(had))
        .filter(|_| !gx_state::mutant::on("doubled-draw-is-no-instruction"))
    else {
        return;
    };
    let made = rows.ev.get(at..=at + more).unwrap_or(&[]);
    let is_draw = |e: &&Event| e.kind == K::Draw as u8;
    let Some((k, first)) = made.iter().enumerate().find(|(_, e)| is_draw(e)) else {
        return;
    };
    let (at, first) = (at + k, *first);
    let same = |e: &&Event| is_draw(e) && e.seat() == first.seat();
    let n = made.iter().skip(k).take_while(same).count();
    if n == 1 && first.seat() == was.seat() && more == 0 {
        return;
    }
    let row = about_to_draw(first.seat(), n as u32);
    let row = Event {
        batch: first.batch,
        ..row
    };
    let had = rows.applied_of(at);
    let stopped = super::probe(g, prog, idx, ch, &first, &had, &[]);
    // CR 614.17c: nothing else happens in place of a draw that can't happen.
    if !repl_index::is_empty(&stopped) && super::narrow(idx, &stopped).1
        || repl_index::is_empty(&super::probe(g, prog, idx, ch, &row, &had, &[]))
    {
        return;
    }
    for _ in 1..n {
        rows.remove(at + 1);
    }
    if let Some(e) = rows.ev.get_mut(at) {
        *e = row;
    }
}

/// Row `at`, a player about to draw, that no effect is on after all: its draws take its place, looked at one by
/// one (CR 121.2). Whether it was such a row.
#[inline(always)]
pub(super) fn expands(rows: &mut Rows<'_>, at: usize, ev: &Event) -> Result<bool, ReplError> {
    if !is_about_to_draw(ev) {
        return Ok(false);
    }
    let one = Event::draw(ev.batch, ev.seat(), 0);
    *rows.ev.get_mut(at).ok_or(ReplError::Staging)? = one;
    for _ in 1..ev.c() >> 8 {
        rows.insert_child(at, one)?;
    }
    Ok(true)
}

/// Whether `ev` is a routine, run in place of a draw or after damage.
#[inline(always)]
fn is_routine(ev: &Event) -> bool {
    ev.kind == K::Act as u8 && ev.cause == act_kind::DRAW_ROUTINE
}

/// The low half of `b` of a row that stands for a routine is the routine; the high half of one that is
/// followed after damage is the amount of that damage, from 1 on, which a draw does not have.
const AMOUNT: u32 = 16;

/// The row of routine `what` of `source` that `you` follow after `n` damage of `batch` (CR 615.5).
pub(super) fn after_damage(batch: u16, (source, what): (u32, u16), n: u32, you: u8) -> Event {
    let row = Event::new(K::Act, batch)
        .with_cause(act_kind::DRAW_ROUTINE)
        .with_a(source)
        .with_b(u32::from(what))
        .with_seat(you);
    grown(&row, n)
}

/// `row`, a routine after damage, with `n` more damage.
pub(super) fn grown(row: &Event, n: u32) -> Event {
    let n = amount(row).saturating_add(n).min(u32::from(u16::MAX));
    row.with_b(u32::from(routine(row)) | n << AMOUNT)
}

/// The routine that `row` stands for.
#[allow(clippy::cast_possible_truncation, reason = "the low half")]
pub(crate) const fn routine(row: &Event) -> u16 {
    row.b as u16
}

/// The amount of the damage that the routine `row` follows; 0 for one in place of a draw.
pub(crate) const fn amount(row: &Event) -> u32 {
    row.b >> AMOUNT
}

/// The object whose event never happened as the routine `row` is run in its place, or what a routine after
/// damage is about; 0 for none.
pub(crate) const fn replaced(row: &Event) -> u32 {
    row.c()
}

/// Whether `r` stands for the routine of `row` after damage: one effect of one player.
pub(super) fn one_text(r: &Event, row: &Event) -> bool {
    is_routine(r)
        && amount(r) != 0
        && (r.a, routine(r), r.seat()) == (row.a, routine(row), row.seat())
}

/// Where the routines after damage begin in the batch `rows`, whose rows are final: they are put behind
/// every other row, for that damage and all that goes with it is dealt first (CR 615.5).
#[inline(always)]
pub(crate) fn behind(rows: &mut Rows<'_>) -> Option<usize> {
    if rows.result & result::MODIFIED == 0 {
        return None;
    }
    last(rows)
}

/// Where the batch `rows` that phase 1 left at `next` is cut: the rows before are written, then those from
/// there on are done one by one.
pub(crate) fn cut(rows: &mut Rows<'_>, next: Phase1) -> Option<usize> {
    match next {
        Phase1::Choose { cursor, .. } if waits(rows, cursor) => Some(cursor),
        Phase1::Done => behind(rows),
        _ => None,
    }
}

#[cold]
#[inline(never)]
fn last(rows: &mut Rows<'_>) -> Option<usize> {
    let text = |r: &Event| is_routine(r) && amount(r) != 0;
    let first = rows.rows().iter().position(text)?;
    let mut texts = 0;
    for i in first..rows.n {
        if rows.ev.get(i).is_some_and(text) {
            texts += 1;
        } else {
            rows.ev.get_mut(i - texts..=i)?.rotate_right(1);
            rows.applied.get_mut(i - texts..=i)?.rotate_right(1);
        }
    }
    Some(rows.n - texts)
}

/// Engine point (CR 614.6, wrong): the rows that stand for a routine and for what was applied to its draw
/// are written with the draws behind them.
pub(crate) fn written() -> bool {
    gx_state::mutant::on("draw-routine-rows-written")
}

/// The `decider` of a stop of phase 1 at a routine, where nobody decides: no seat has this number.
pub(crate) const ROUTINE: u8 = u8::MAX;

/// Phase 1 stops at row `cursor`, a routine: the batch waits until it is done.
pub(crate) const fn stop(cursor: usize) -> Phase1 {
    Phase1::Choose {
        cursor,
        cand: repl_index::EMPTY,
        own_cand: false,
        decider: ROUTINE,
    }
}

/// Whether `ev` is a keyword action that is about to be done (CR 614.1a), or one whose place a text took.
#[inline(always)]
pub(crate) fn is_about_to(ev: &Event) -> bool {
    ev.kind == K::Act as u8 && ev.cause == act_kind::ABOUT_TO
}

/// Adds to row `cursor`, the event `ev`, when it is a draw, damage or a keyword action with candidates `cand`,
/// what was applied to the event in whose place, or as a part of which, the routine runs that makes it (CR
/// 614.5, 616.1f). Whether that takes a candidate away.
#[inline(always)]
pub(super) fn inherits<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    rows: &mut Rows<'_>,
    (cursor, ev, cand): (usize, &Event, &Bits),
) -> bool {
    (ev.kind == K::Draw as u8 || ev.kind == K::DamageDealt as u8 || is_about_to(ev))
        && crate::control::replace::resolves(g)
        && inherited(g, idx, rows, (cursor, cand))
}

/// The rest of [`inherits`].
#[cold]
#[inline(never)]
fn inherited<G: EmitStore + ?Sized>(
    g: &mut G,
    idx: &ReplIndex<'_>,
    rows: &mut Rows<'_>,
    (cursor, cand): (usize, &Bits),
) -> bool {
    let had = crate::control::replace::already(g, idx);
    let mut any = false;
    if let Some(a) = rows.applied.get_mut(cursor) {
        for ((a, h), c) in a.iter_mut().zip(&had).zip(cand) {
            *a |= *h;
            any |= h & c != 0;
        }
    }
    any
}

/// Engine point (CR 614.11a, wrong): every draw is asked as the first one.
fn asked_as_first() -> bool {
    gx_state::mutant::on("later-draw-asked-as-first")
}

/// Engine point (CR 121.2, 702.94a, wrong): a card with miracle is asked for after every draw.
pub(crate) fn asked_after_every() -> bool {
    gx_state::mutant::on("miracle-asked-after-every-draw")
}

/// Engine point (CR 121.6c, wrong): the card a replaced draw drew is kept for the text after it.
#[inline(always)]
pub(crate) fn keeps_its_card() -> bool {
    gx_state::mutant::on("replaced-draw-keeps-its-card")
}

/// The rest of [`waits`]: only draws and their loss of life are left, and the rows before are final.
#[cold]
#[inline(never)]
fn apart(rows: &Rows<'_>, cursor: usize) -> bool {
    let (Some(done), Some(left)) = (rows.rows().get(..cursor), rows.rows().get(cursor..)) else {
        return false;
    };
    let open = result::OWN_DEFERRED | result::HAS_PATCH | result::LATE;
    // Engine point (CR 121.2): wrong, every draw is looked at before the first is made.
    !gx_state::mutant::on("later-draw-looked-at-first")
        // So do the ones that ask every draw as the first (CR 614.11a), and a card with miracle
        // after all of them (CR 702.94a).
        && !asked_as_first()
        && !asked_after_every()
        && rows.result & open == 0
        && (left.iter()).all(|e| matches!(e.event_kind(), Some(K::Draw | K::LoseLife)) || is_routine(e))
        && !done
            .iter()
            .any(|e| e.kind == K::DamageDealt as u8 || crate::act::entering::chosen::pending(e))
}

/// Whether the draw `ev` is not the first of its player in that player's own draw step (CR 504.1).
/// The draws before it are done and counted, for a later draw [`waits`] for them (CR 121.2). A draw
/// that was replaced is no draw (CR 614.6), so the next one is the first.
#[cold]
#[inline(never)]
pub(super) fn later<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    crate::control::step::draws::in_own_step(g, ev.seat()).is_none_or(|done| done != 0)
}

/// Whether the player of the draw `ev` has drawn a card this turn, or `ev` stands for a choice to draw
/// more than one, which nobody who can't draw them all is offered (CR 121.2b).
#[cold]
#[inline(never)]
pub(super) fn after_one<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    // Engine point (CR 121.2b, wrong): the choice to draw two cards is offered for the first.
    let many = ev.c() != 0 && !gx_state::mutant::on("draw-limit-offers-several");
    // Engine point (CR 121.2b, wrong): only the draws of a player's own draw step count.
    if gx_state::mutant::on("draw-limit-of-the-step") {
        return many || later(g, ev);
    }
    many || crate::control::step::draws::drawn(g, ev.seat().into()) != 0
}

/// Applies argument `arg` of a `GAIN_INSTEAD` to the draw `ev` at row `at`.
pub(super) fn apply(rows: &mut Rows<'_>, at: usize, ev: &Event, arg: u16) -> Option<u8> {
    if arg == drawn::WIN {
        // CR 104.2b: the winner mask is that player alone.
        let won = 1u32.checked_shl(ev.seat().into())?;
        *rows.ev.get_mut(at)? = Event::new(K::GameOver, ev.batch).with_b(won);
        // Engine point (CR 101.2, 121.2): wrong, a win that may still be forbidden
        // ends the draws after it.
        if gx_state::mutant::on("forbidden-win-ends-the-draws") {
            ends(rows, at);
        }
        return Some(result::INSTEAD);
    }
    let (cards, life) = drawn::and_lose(arg)?;
    let lose = Event::lose_life(ev.batch, ev.seat(), u32::from(life), 0);
    rows.insert_child(at, lose).ok()?;
    for _ in 1..cards {
        rows.insert_child(at, *ev).ok()?;
    }
    Some(result::INSTEAD)
}

/// Final row `at` ends the game: the rows after it, which would be done one after
/// another (CR 121.2), never happen (CR 104.1), whoever they are about. A win that an
/// effect forbids is gone before it is final, and the rows after it go on (CR 101.2).
#[cold]
#[inline(never)]
pub(super) fn ends(rows: &mut Rows<'_>, at: usize) {
    rows.n = rows.n.min(at + 1);
}

/// `c`, asked for a draw with the rows `before` it staged and not done yet: a count
/// of the cards in `you`'s hand or library is compared as those rows leave it (CR
/// 121.2, 614.11a). Any other condition is unchanged.
#[cold]
#[inline(never)]
pub(super) fn counted<G: EmitStore + ?Sized>(
    g: &mut G,
    c: &Cond,
    you: u8,
    before: &[Event],
) -> Cond {
    let of = if c.kind != cond::COUNT {
        return *c;
    } else if c.filter.only_zone(zone_bit::HAND) {
        ZoneKind::Hand
    } else if c.filter.only_zone(zone_bit::LIBRARY) {
        ZoneKind::Library
    } else {
        return *c;
    };
    if asked_as_first() {
        return *c;
    }
    let n = g.regions().n;
    let (mut left, mut hand) = (library(g, you), 0i16);
    let all = left;
    for r in before {
        match r.event_kind() {
            Some(K::Draw) if r.seat() == you && left > 0 => {
                left -= 1;
                hand += 1;
            }
            Some(K::ZoneMove) if owner_of(g, r.a) == Some(you) => {
                let from = slot_of(g, r.a)
                    .and_then(|si| g.regions().slots.get(si).map(|s| zone::kind(s.zone, n)));
                let to = zone::kind(zone::unpack_dest(r.c()).0, n);
                left += i16::from(to == ZoneKind::Library);
                left -= i16::from(from == Some(ZoneKind::Library));
                hand += i16::from(to == ZoneKind::Hand);
                hand -= i16::from(from == Some(ZoneKind::Hand));
            }
            _ => {}
        }
    }
    let more = if of == ZoneKind::Hand {
        hand
    } else {
        left - all
    };
    Cond {
        value: c.value.saturating_sub(more),
        ..*c
    }
}

/// The cards in `you`'s library.
fn library<G: EmitStore + ?Sized>(g: &mut G, you: u8) -> i16 {
    let r = g.regions();
    let lib = zone::library(usize::from(you));
    i16::try_from(zone::cards_in(r.order, r.zones, r.index, r.slots, lib, r.n)).unwrap_or(i16::MAX)
}
