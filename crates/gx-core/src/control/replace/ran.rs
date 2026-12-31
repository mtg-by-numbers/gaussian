//! `gx-core::control::replace::ran`: a routine of the card that is run in place of a draw (CR 121.6, 614.6,
//! 614.11), or right after damage that was replaced or prevented (CR 615.5): it may ask, look at cards and read what it did.
//!
//! Phase 1 stops at the draw, now an `Act` row ([`crate::replace::drawn::runs`]) that names the permanent and
//! the routine. The batch waits in a `Replace` frame at stage [`RUN`]. Its handler, [`begin`], puts an ability
//! with that routine on the stack for the player who would draw and a `Resolve` frame above, and turns the
//! frame to [`RAN`]. When the routine is done ([`ended`]) the ability ceases to exist and only its frame goes:
//! a replacement effect uses no stack, so nobody gets priority, no state-based action is checked and no
//! trigger is put on the stack before the effect that was drawing is done too (CR 117.5, 603.3, 704.3).
//! [`go_on`] then drops the row and phase 1 looks at the rows behind it, the draws still to be made (CR
//! 121.2, 614.11a).
//!
//! An effect that lasts for a number of draws ("the next time you would draw a card") was used on this draw
//! before its routine runs: [`put_up`] writes the uses that wait behind the row, and [`go_on`] drops them. Who
//! leaves the game while the routine asks takes their effects along (CR 800.4a), and no use is left to write.
//!
//! Applied sets hold numbers of index entries, and the routine moves cards, which numbers them anew. So the
//! rows right behind the `Act` row say what each applied effect is ([`name`]), in the order of the numbers;
//! the row's flags count them. [`crate::replace::drawn`] reads them for a draw the routine makes itself, which
//! is the replaced draw changed (CR 614.5).
//!
//! Design: [07-replacement.md](../../../../../docs/hld/07-replacement.md) ("Draw").

use gx_state::event::emit::act_kind;
use gx_state::event::{EmitStore, Event, EventKind as K, push_ability};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::Cause;
use gx_view::derive::Buffer;
use gx_view::repl_index::{self, Bits, ReplIndex};

use super::super::{Ctx, Flow, FrameKind, FrameRef, GameStore, StepError, frame_at, priority};
use super::rebuild::{Entries, collect, match_live, remap_set};
use super::{Off, RAN, act, carry_on, load, step_error, under_mark};
use crate::replace::{self as repl, ReplError, Rows, drawn};

/// The union of the applied sets of the rows of `rows` from `cursor` on.
fn union(rows: &Rows<'_>, cursor: usize) -> Bits {
    let mut all = repl_index::EMPTY;
    for i in cursor..rows.n {
        for (u, w) in all.iter_mut().zip(rows.applied_of(i)) {
            *u |= w;
        }
    }
    all
}

/// Writes behind the row `cursor`, a routine to run, what each effect is that was applied to it or to a row
/// after it (CR 614.5). Stops at a routine whose batch has rows before it that aren't written yet, for they
/// come first (CR 121.2); at a batch that has no room for the names; and at the 17th equal effect of one
/// source.
#[cold]
#[inline(never)]
pub(super) fn name<D: Buffer + ?Sized>(
    d: &D,
    rows: &mut Rows<'_>,
    cursor: usize,
) -> Result<(), act::ActError> {
    if cursor != 0 {
        return Err(act::ActError::Frame(StepError::Unbuilt(FrameKind::Replace)));
    }
    let idx = repl_index::read(d).map_err(ReplError::Derive)?;
    let entries = collect(&idx, &union(rows, cursor));
    write(rows, cursor, &entries)
}

/// The rows of [`name`] for `entries`.
fn write(rows: &mut Rows<'_>, cursor: usize, entries: &Entries) -> Result<(), act::ActError> {
    let batch = rows.ev.get(cursor).ok_or(ReplError::Staging)?.batch;
    let n = entries.len();
    for i in (0..n).rev() {
        let Some(row) = named(entries.key(i), batch) else {
            return Err(act::ActError::Frame(StepError::Unbuilt(FrameKind::Replace)));
        };
        rows.insert_plain(cursor, row)?;
    }
    let ev = rows.ev.get_mut(cursor).ok_or(ReplError::Staging)?;
    *ev = ev.with_flags(n as u8);
    Ok(())
}

/// The row that says that the effect with key `key` was applied: `a` its source, `b` its shield row and
/// routine, `c` its kind, qualifier and class, the flags its place among equals; `None` for the 17th.
fn named(key: u128, batch: u16) -> Option<Event> {
    let place = u8::try_from(key & 0xFFFF).ok().filter(|&p| p < 16)?;
    Some(
        Event::new(K::Act, batch)
            .with_cause(act_kind::DRAW_ROUTINE)
            .with_a((key >> 96) as u32)
            .with_b((key >> 64) as u32)
            .with_c((key >> 40) as u32 & 0xFF_FFFF)
            .with_flags(place),
    )
}

/// The key a row of [`named`] says.
fn key(ev: &Event) -> u128 {
    u128::from(ev.a) << 96
        | u128::from(ev.b) << 64
        | u128::from(ev.c()) << 40
        | u128::from(ev.flags())
}

/// The effects named behind the `Act` row `at`, numbered as they are in `all`, ascending.
fn entries(rows: &[Event], at: usize, all: &Bits) -> Entries {
    let (mut out, mut left) = (Entries::EMPTY, *all);
    let n = rows.get(at).map_or(0, |e| usize::from(e.flags()));
    for ev in rows.iter().skip(at + 1).take(n) {
        let Some(old) = repl_index::first(&left) else {
            break;
        };
        repl_index::remove(&mut left, old);
        out.push(old as u16, key(ev));
    }
    out
}

/// The frame of the draw that waits for the routine that runs now, when the innermost `Resolve` frame is a
/// routine's.
fn waiting<G: EmitStore + ?Sized>(g: &mut G) -> Option<FrameRef> {
    let r = g.regions();
    let at = |x| frame_at(r.frames, r.control.used, x);
    let mut f = at(r.control.top).filter(|_| r.control.depth != 0)?;
    while f.kind != FrameKind::Resolve {
        f = at(f.below)?;
    }
    at(f.below).filter(|f| f.kind == FrameKind::Replace && f.pc == RAN)
}

/// The permanent whose routine runs now in place of a draw: its controller causes what the routine does, and
/// not the player who would draw, whose ability it is while it runs (CR 109.5, 614.6).
pub(crate) fn cause<G: EmitStore + ?Sized>(g: &mut G) -> Option<u32> {
    let f = waiting(g)?;
    super::cursor_event(g, f).map(|ev| ev.a)
}

/// The amount of the damage after which the routine runs that resolves now (CR 615.5); 0 for anything else.
#[cold]
#[inline(never)]
pub(crate) fn amount<G: EmitStore + ?Sized>(g: &mut G) -> u32 {
    waiting(g)
        .and_then(|f| super::cursor_event(g, f))
        .map_or(0, |ev| drawn::amount(&ev))
}

/// The object whose event never happened as the routine runs that resolves now (CR 614.6), or the object or
/// player that a routine after damage is about (CR 615.5).
#[cold]
#[inline(never)]
pub(crate) fn replaced<G: EmitStore + ?Sized>(g: &mut G) -> Option<u32> {
    let ev = waiting(g).and_then(|f| super::cursor_event(g, f))?;
    // Behind damage it may be a player, of whom the first is 0.
    Some(drawn::replaced(&ev)).filter(|&o| o != drawn::WHOLE && (o != 0 || drawn::amount(&ev) != 0))
}

/// Whether the top frame is a `Resolve` or a `Replace` frame, of more than one: a routine's draw is made from there. The
/// test of every draw that an effect could replace, before [`already`] looks for the routine.
#[inline(always)]
pub(crate) fn resolves<G: EmitStore + ?Sized>(g: &mut G) -> bool {
    use gx_state::event::emit::frame;
    let r = g.regions();
    let kind = |at: usize| r.frames.get(at + frame::KIND).copied();
    let top = usize::from(r.control.top);
    r.control.depth > 1
        && (kind(top) == Some(FrameKind::Resolve as u8)
            || kind(top) == Some(FrameKind::Replace as u8))
}

/// The effects that were applied to the draw in whose place the routine runs that makes this draw, or to the
/// damage that the routine's own damage is a part of, by their numbers of now (CR 614.5); empty for an event no such
/// routine makes.
#[cold]
#[inline(never)]
pub(crate) fn already<G: EmitStore + ?Sized>(g: &mut G, idx: &ReplIndex<'_>) -> Bits {
    let Some(f) = waiting(g) else {
        return repl_index::EMPTY;
    };
    // Engine point (CR 614.5): wrong, the routine's own draw is a draw like any other.
    if gx_state::mutant::on("routine-draw-starts-unapplied") {
        return repl_index::EMPTY;
    }
    let mut held = [Event::ZERO; repl::MAX_ROWS];
    let Some((cursor, n)) = super::batch_rows(g, f, &mut held) else {
        return repl_index::EMPTY;
    };
    let rows = held.get(..n).unwrap_or(&[]);
    // Which sets they were in is no question here: the draw that was replaced is what all were applied to,
    // but for those of the rows after it, which are in no set of its own.
    let Some((own, all)) = super::decode::applied_sets(g, f) else {
        return repl_index::EMPTY;
    };
    let named = entries(rows, cursor, &all);
    remap_set(own, &match_live(idx, &named))
}

/// The handler of a frame at stage [`super::RUN`]: the ability with the routine and its `Resolve` frame.
#[cold]
#[inline(never)]
pub(super) fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let ev = super::cursor_event(cx.g, f)
        .filter(|e| drawn::runs(core::slice::from_ref(e), 0))
        .ok_or(StepError::BadFrame(f.at))?;
    // CR 800.4a: nobody runs the routine of a player who left.
    if cx.live_mask() & (1 << (ev.seat() & 7)) == 0 {
        cx.set_pc(f.at, RAN)?;
        cx.set(
            usize::from(f.at) + Off::at(G::SLOTS).step(),
            1,
            u64::from(RAN),
        )?;
        return Ok(Flow::Continue);
    }
    let slot = super::super::trigger::free_slot(cx.g)?;
    under_mark(cx, |cx| {
        put_up(cx, f, &ev, slot).map_err(act::ActError::Frame)
    })
    .map_err(|e| step_error(e, f))?;
    Ok(Flow::Continue)
}

/// Engine point (CR 614.5, 800.4a): wrong, what was applied to a draw is used up after its routine.
fn used_after() -> bool {
    gx_state::mutant::on("draw-routine-before-its-shield-is-used")
}

/// Writes the uses of shields that wait in the batch of `f`: all are of effects applied to the draw the
/// routine replaces, for no row behind it was looked at yet (CR 121.2, 614.5).
fn use_shields<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let mut held = [Event::ZERO; repl::MAX_ROWS];
    let (cursor, n) = super::batch_rows(cx.g, f, &mut held).ok_or(StepError::BadFrame(f.at))?;
    for r in held.iter().take(n).skip(cursor).filter(|r| is_use(r)) {
        let batch = cx.batch()?;
        cx.emit_with(&Event { batch, ..*r }, &[])?;
    }
    Ok(())
}

/// Whether the row `r` is the use of a shield.
fn is_use(r: &Event) -> bool {
    r.event_kind() == Some(K::ShieldUse)
}

/// The writes of [`begin`].
fn put_up<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ev: &Event,
    obj: ObjRef,
) -> Result<(), StepError> {
    cx.set_pc(f.at, RAN)?;
    cx.set(
        usize::from(f.at) + Off::at(G::SLOTS).step(),
        1,
        u64::from(RAN),
    )?;
    if !used_after() {
        use_shields(cx, f)?;
    }
    let below = cx.frame(f.below);
    super::super::sba::followed(cx, below)?;
    let b = cx.batch()?;
    let push = Event::new(K::PushAbility, b)
        .with_seat(ev.seat())
        .with_a(obj.to_u32())
        .with_b(ev.a)
        .with_c(u32::from(drawn::routine(ev)))
        .with_flags(push_ability::PROGRAM_FLAG);
    let o = cx.emit_with(&push, &[])?;
    if drawn::amount(ev) != 0 {
        let kept = crate::act::delayed_source::text::<J, L, G>;
        kept((&mut *cx.g, &mut *cx.d, &mut *cx.log), ev.a, o.to_u32(), b)?;
    }
    priority::push_resolve(cx, o, ev.seat())
}

/// Whether the `Resolve` frame `f` runs a routine in place of a draw.
#[inline]
pub(in crate::control) fn is_routine<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    cx.frame(f.below)
        .is_some_and(|b| b.kind == FrameKind::Replace && b.pc == RAN)
}

/// The routine is done: its ability `o` ceases to exist, which no trigger hears and nothing counts.
#[cold]
#[inline(never)]
pub(in crate::control) fn ended<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> Result<(), StepError> {
    if gx_state::store::resolve(cx.g.regions().slots, o).is_some() {
        let b = cx.batch()?;
        let pop = Event::new(K::PopStack, b)
            .with_a(o.to_u32())
            .with_cause(Cause::Cease as u8);
        cx.emit_with(&pop, &[])?;
    }
    Ok(())
}

/// The handler of a frame at stage [`RAN`]: the routine is done, and the rows behind the draw go on.
#[cold]
#[inline(never)]
pub(super) fn go_on<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let mut rows = repl::take_rows(&mut cx.env.derive.work).map_err(|e| step_error(e.into(), f))?;
    let out = rest(cx, f, &mut rows);
    cx.env.derive.work.put_repl(rows.into_buf());
    let acted = out.map_err(|e| step_error(e, f))?;
    super::super::sba::resumed(cx, acted)?;
    Ok(Flow::Continue)
}

fn rest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
) -> Result<act::Acted, act::ActError> {
    let (batch, cursor) = load(cx, f, rows).map_err(act::ActError::Frame)?;
    let named = entries(rows.rows(), cursor, &union(rows, cursor));
    let n = rows.ev.get(cursor).map_or(0, |e| usize::from(e.flags()));
    let cursor = if drawn::written() {
        cursor + n + 1
    } else {
        for _ in 0..=n {
            rows.remove(cursor);
        }
        cursor
    };
    repl_index::refresh_only(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .map_err(ReplError::Derive)?;
    let to = {
        let idx = repl_index::read(&*cx.d).map_err(ReplError::Derive)?;
        match_live(&idx, &named)
    };
    for i in cursor..rows.n {
        let set = remap_set(rows.applied_of(i), &to);
        rows.set_applied(i, set)?;
    }
    // CR 800.4a: a player who left meanwhile draws no more. The uses of shields are written ([`put_up`]).
    let live = cx.live_mask();
    let left = |e: &Event| {
        is_use(e) && !used_after()
            || matches!(e.event_kind(), Some(K::Draw | K::LoseLife | K::GainLife))
                && live & (1 << (e.seat() & 7)) == 0
    };
    while let Some(i) = (cursor..rows.n).find(|&i| rows.ev.get(i).is_some_and(left)) {
        rows.remove(i);
    }
    let next = repl::phase1(
        &mut *cx.g,
        &mut *cx.d,
        &mut cx.env.derive,
        rows,
        cursor,
        None,
    )?;
    carry_on(cx, rows, batch, next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_view::derive::ReplBuf;

    /// The key of an effect of the object `source`, the `place`-th of equal ones.
    fn effect(source: ObjRef, place: u128) -> u128 {
        u128::from(source.to_u32()) << 96 | 0xFFFF << 80 | 0xE01 << 64 | 0x2A_0103 << 40 | place
    }

    fn of(slot: u16, incarnation: u16) -> ObjRef {
        ObjRef { slot, incarnation }
    }

    #[test]
    fn a_row_says_which_effect_was_applied() {
        for k in [effect(of(7, 1), 0), effect(of(300, 9), 15)] {
            let ev = named(k, 3).expect("a place under 16 has a row");
            assert_eq!(key(&ev), k);
            assert!(!drawn::runs(&[Event::new(K::Draw, 3)], 0));
        }
    }

    /// CR 400.7: the effect of a permanent that left and came back is another one, which was not applied.
    #[test]
    fn a_source_that_came_back_is_another_effect() {
        let was = named(effect(of(7, 1), 0), 3).expect("a row");
        assert_ne!(key(&was), effect(of(7, 2), 0));
    }

    /// No name is dropped in silence: a batch without room and a 17th equal effect stop the draw.
    #[test]
    fn what_has_no_room_is_refused() {
        let run = Event::new(K::Act, 3).with_cause(act_kind::DRAW_ROUTINE);
        let two = |place| {
            let mut e = Entries::EMPTY;
            e.push(4, effect(of(7, 1), 0));
            e.push(9, effect(of(8, 1), place));
            e
        };
        for (room, place, fits) in [(3, 1, true), (2, 1, false), (3, 16, false)] {
            let (mut ev, mut applied) = ([Event::ZERO; 3], [repl_index::EMPTY; 3]);
            let mut rows = Rows::over(ReplBuf {
                ev: &mut ev[..room],
                applied: &mut applied[..room],
            });
            rows.ev[0] = run;
            rows.n = 1;
            let done = write(&mut rows, 0, &two(place));
            assert_eq!(done.is_ok(), fits, "room for {room} rows, place {place}");
            if fits {
                assert_eq!(rows.ev[0].flags(), 2);
                assert_eq!(key(&rows.ev[1]), effect(of(7, 1), 0));
                assert_eq!(key(&rows.ev[2]), effect(of(8, 1), 1));
            }
        }
    }
}
