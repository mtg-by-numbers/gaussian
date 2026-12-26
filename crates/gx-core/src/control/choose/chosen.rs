//! `gx-core::control::choose::chosen`: the entry-choice `Choose` kinds
//! ([`kind::TYPE`], [`kind::COLOUR`], [`kind::WORD`]): a creature type, a
//! colour or a word chosen as a permanent enters (CR 614.1c, 614.12, 205.3m,
//! 105.1, 607.2, 607.2f, 800.4a).
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md),
//! [07-replacement.md](../../../../../docs/hld/07-replacement.md).
//!
//! The `Replace` frame's entry stage poses one of these above itself
//! (`replace::entry_run`), naming itself as the destination. The legal list
//! is one `CHOOSE | id` per creature-type subtype id of the program,
//! ascending ([`super::kind::TYPE`]), `CHOOSE | 0..4` for W U B R G
//! ([`super::kind::COLOUR`]), or `CHOOSE | 0..1` for the two words of a word
//! choice ([`super::kind::WORD`], CR 607.2f), with no `DONE`
//! (`min = max = 1`); a program with no creature type offers nothing and the
//! frame drops the mark instead of posing ([`any_candidate`]).
//!
//! [`answer`] keeps the chosen id in the frame's pick set. [`run`] delivers
//! it: the answer is written into the staged mark row of the destination
//! `Replace` frame that is waiting for it (CR 614.1c, 614.12), or, when the
//! chooser left the game before answering (CR 800.4a), that row is dropped,
//! so the permanent enters with no choice made.
//!
//! A `TYPE` frame may also answer a `Resolve` frame: "choose a creature type"
//! as a spell or ability resolves (CR 608.2d; `exec::choice::name`). Its
//! answer goes into the routine's register and onto the resolving object as
//! its chosen type ([`resolving`]); the same list and answer apply.
//!
//! Cost: cold; runs only for a permanent whose entry asks for a choice.

use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Program, View};

use super::{DEST, MAX, PICKED, REG, SEAT, SET, byte, has, kind};
use crate::act::entering::chapter::READ_AHEAD_LINK;
use crate::chosen::{
    CHOSEN_COLOUR_LINK, CHOSEN_SIZE_LINK, CHOSEN_TYPE_LINK, CHOSEN_WORD_LINK, WORD_COUNT, colour,
};
use crate::control::{Ask, Ctx, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::operand::OBJECT_BASE;
use crate::legal::{Sink, arg_of, class, class_of, code};

/// A choice of a name is an answer, not an object: `DONE` is never legal.
pub(super) const ANSWERS: bool = true;

/// Whether slot `i` is a candidate for `seat`: never (an entry choice names
/// no object).
pub(super) fn candidate<G: EmitStore>(g: &mut G, v: &View<'_>, seat: u8, i: usize) -> bool {
    let _ = (g, v, seat, i);
    false
}

/// The row an object pick becomes: none (an entry choice is delivered into
/// the destination frame's mark row by [`run`]).
pub(super) fn pick_row(dest: FrameKind, seat: u8, o: ObjRef) -> Result<Event, StepError> {
    let _ = (seat, o);
    Err(StepError::Unbuilt(dest))
}

/// A yes or no answer: none (an entry choice is delivered by [`run`]).
pub(super) fn deliver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
    seat: u8,
    reg: u8,
    pick: super::Pick,
) -> Result<(), StepError> {
    let _ = (seat, reg, pick);
    let d = cx.frame(dest).ok_or(StepError::BadFrame(dest))?;
    Err(StepError::Unbuilt(d.kind))
}

/// One past the highest creature-type subtype id of `prog` (CR 205.3m): the
/// end of the walk [`list`] makes. Ids are numbered from 1.
fn type_end(prog: &dyn Program) -> u16 {
    prog.subtype_id_end().min(crate::chosen::MARK_NONE)
}

/// Whether subtype id `id` is a creature type of `prog` (CR 205.3m, 205.3p:
/// kindred types are creature types).
fn is_type(prog: &dyn Program, id: u16) -> bool {
    id != 0
        && (prog.subtype_types(id) & (ty::CREATURE | ty::KINDRED) != 0
            || gx_state::mutant::on("type-choice-offers-any-subtype"))
}

/// Whether `prog` offers anything in the entry choice of `link`: a
/// creature-type subtype (CR 205.3m), any colour (CR 105.1), or one of the two
/// listed options of a word choice (CR 607.2f) or a size choice (CR 208.2b).
pub(super) fn any_candidate(prog: &dyn Program, link: u16) -> bool {
    if link == CHOSEN_COLOUR_LINK {
        return colour::COUNT != 0;
    }
    if link == CHOSEN_WORD_LINK || link == CHOSEN_SIZE_LINK {
        return WORD_COUNT > 0;
    }
    // CR 702.155b: a Saga with read ahead has a final chapter number of 1 or
    // more (staging checks it), so 1 to that number is never empty.
    if link == READ_AHEAD_LINK
        || link == crate::chosen::RIOT_LINK
        || link == crate::chosen::REVEAL_LINK
        || link == crate::chosen::UNLEASH_LINK
        || link == crate::chosen::ENTER_PRICE_LINK
    {
        return true;
    }
    (1..type_end(prog)).any(|id| is_type(prog, id))
}

/// Whether `idx` is a legal answer in the entry choice of `link`.
fn legal(prog: &dyn Program, link: u16, idx: u32) -> bool {
    let Ok(idx) = u16::try_from(idx) else {
        return false;
    };
    if link == CHOSEN_COLOUR_LINK {
        return u8::try_from(idx).is_ok_and(|i| i < colour::COUNT);
    }
    if link == CHOSEN_WORD_LINK || link == CHOSEN_SIZE_LINK {
        return u8::try_from(idx).is_ok_and(|i| i < WORD_COUNT);
    }
    u32::from(idx) < u32::from(type_end(prog)) && is_type(prog, idx)
}

/// CR 614.1c: lists "copy nothing" and each permanent a pending copy choice offers; false if none.
fn list_copy<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    sink: &mut Sink,
) -> bool {
    let Some((g, copy)) = copy_of(cx, at) else {
        return false;
    };
    if sink.push(code(class::CHOOSE, 0)) {
        let _ = super::super::replace::copy_options(cx, g, copy, |h| {
            sink.push(code(class::CHOOSE, OBJECT_BASE + h as u32))
        });
    }
    true
}

/// The legal list of an entry choice: `CHOOSE | id` per creature-type
/// subtype id, ascending (CR 205.3m), `CHOOSE | 0..4` for W U B R G
/// (CR 105.1), or `CHOOSE | 0..1` for the two words (CR 607.2f), with no
/// `DONE`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let at = f.at as usize;
    let prog = cx.env.derive.prog;
    let k = byte(cx.g, at + super::CKIND) & 0x0f;
    // CR 702.155b: read ahead offers chapter 1 up to the final chapter number.
    if let Some(n) = ahead_n(cx, at) {
        for i in 0..u32::from(n) {
            if !sink.push(code(class::CHOOSE, i)) {
                return;
            }
        }
        return;
    }
    if list_copy(cx, at, sink) {
        return;
    }
    // CR 303.4f: an Aura's host is one of the players or permanents it could enchant.
    if let Some((g, host)) = host_of(cx, at) {
        let _ = super::super::replace::hosts(cx, g, host, |h| sink.push(code(class::CHOOSE, h)));
        return;
    }
    if k == kind::COLOUR {
        let skip = excluded(cx, at).map(u32::from);
        for i in (0..u32::from(colour::COUNT)).filter(|i| Some(*i) != skip) {
            if !sink.push(code(class::CHOOSE, i)) {
                return;
            }
        }
        return;
    }
    if k == kind::WORD {
        for i in 0..u32::from(WORD_COUNT) {
            if !sink.push(code(class::CHOOSE, i)) {
                return;
            }
        }
        return;
    }
    for id in 1..type_end(prog) {
        if is_type(prog, id) && !sink.push(code(class::CHOOSE, u32::from(id))) {
            return;
        }
    }
}

/// The number of chapters the entry choice in the frame at `at` offers when it
/// is a read-ahead choice (CR 702.155b), read from the `Replace` frame it
/// answers; `None` for any other entry choice.
fn ahead_n<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<u8> {
    if byte(cx.g, at + super::CKIND) & 0x0f != kind::WORD {
        return None;
    }
    let dest = cx.read(at + DEST, 2) as u16;
    let g = cx.frame(dest)?;
    super::super::replace::ahead_chapters(cx, g)
        .or_else(|| super::super::replace::tribute_options(cx, g))
}

/// The colour index the entry colour choice in the frame at `at` does not
/// offer ("choose a colour other than black", CR 105.1), read from the
/// `Replace` frame it answers; `None` for any other entry choice. The other
/// colours keep their option numbers.
fn excluded<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<u8> {
    if byte(cx.g, at + super::CKIND) & 0x0f != kind::COLOUR {
        return None;
    }
    let dest = cx.read(at + DEST, 2) as u16;
    let g = cx.frame(dest)?;
    if g.kind != FrameKind::Replace {
        return None;
    }
    super::super::replace::excluded_colour(cx, g)
}

/// The `Replace` frame the entry choice in the frame at `at` answers and its
/// pending host row and chooser, when the choice is an Aura's host
/// (CR 303.4f); `None` for any other entry choice.
fn host_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<(FrameRef, (usize, u8))> {
    if byte(cx.g, at + super::CKIND) & 0x0f != kind::TYPE {
        return None;
    }
    let dest = cx.read(at + DEST, 2) as u16;
    let g = cx.frame(dest)?;
    if g.kind != FrameKind::Replace {
        return None;
    }
    Some((g, super::super::replace::host_choice(cx, g)?))
}

/// The `Replace` frame and pending copy row and chooser the frame at `at` answers, if it is one.
fn copy_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<(FrameRef, (usize, u8))> {
    if byte(cx.g, at + super::CKIND) & 0x0f != kind::TYPE {
        return None;
    }
    let dest = cx.read(at + DEST, 2) as u16;
    let g = cx.frame(dest)?;
    if g.kind != FrameKind::Replace {
        return None;
    }
    Some((g, super::super::replace::copy_choice(cx, g)?))
}

/// Whether the `Choose` frame `f` asks what an Aura enchants as it enters
/// (CR 303.4f) or which permanent a permanent may enter as a copy of (CR 614.1c, 707.2): a pick
/// of a permanent in the creature-type kind's frame (for the copy, answer 0 is none).
/// Read-only: nothing in the engine calls it.
#[cold]
#[inline(never)]
pub fn asks_host<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    f.kind == FrameKind::Choose
        && (host_of(cx, usize::from(f.at)).is_some() || copy_of(cx, usize::from(f.at)).is_some())
}

/// Whether the `Choose` frame `f` asks which permanent a permanent may enter as
/// a copy of (CR 614.1c, 707.2), where answer 0 is none; for an Aura's host
/// (CR 303.4f) answer 0 is the first seat. Read-only: nothing in the engine calls it.
#[cold]
#[inline(never)]
pub fn asks_copy<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    f.kind == FrameKind::Choose && copy_of(cx, usize::from(f.at)).is_some()
}

/// The link of the entry choice the `Choose` frame `f` asks ([`crate::chosen`]): which of the
/// two-answer choices it is (riot, an entry price, two words); `None` for any other frame
/// (CR 614.1c). Read-only: nothing in the engine calls it.
#[cold]
#[inline(never)]
pub fn entry_link<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<u16> {
    if f.kind != FrameKind::Choose {
        return None;
    }
    let dest = cx.read(usize::from(f.at) + DEST, 2) as u16;
    let g = cx.frame(dest).filter(|g| g.kind == FrameKind::Replace)?;
    super::super::replace::asked_link(cx, g)
}

/// Answers frame `f` with `action`: `CHOOSE | id` for a legal subtype id or
/// colour index records `id` in the pick set and counts the pick; anything
/// else (including `DONE`) is out of range.
pub(super) fn answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let at = usize::from(f.at);
    if let Some(n) = ahead_n(cx, at) {
        if class_of(action) != class::CHOOSE || arg_of(action) >= u32::from(n) {
            return Err(StepError::OutOfRange);
        }
        cx.set(at + SET, 4, u64::from(arg_of(action)))?;
        return cx.set(at + PICKED, 1, 1);
    }
    if let Some((g, copy)) = copy_of(cx, at) {
        if class_of(action) != class::CHOOSE {
            return Err(StepError::OutOfRange);
        }
        // The answer is the slot plus 1, or 0 for no permanent.
        let Some(want) = arg_of(action).checked_sub(OBJECT_BASE).map(|h| h as usize) else {
            if arg_of(action) != 0 {
                return Err(StepError::OutOfRange);
            }
            cx.set(at + SET, 4, 0)?;
            return cx.set(at + PICKED, 1, 1);
        };
        let mut legal = false;
        let _ = super::super::replace::copy_options(cx, g, copy, |h| {
            legal |= h == want;
            !legal
        });
        if !legal {
            return Err(StepError::OutOfRange);
        }
        cx.set(at + SET, 4, want as u64 + 1)?;
        return cx.set(at + PICKED, 1, 1);
    }
    if let Some((g, host)) = host_of(cx, at) {
        let want = arg_of(action);
        let mut legal = false;
        if class_of(action) == class::CHOOSE {
            let _ = super::super::replace::hosts(cx, g, host, |h| {
                legal |= h == want;
                !legal
            });
        }
        if !legal {
            return Err(StepError::OutOfRange);
        }
        cx.set(at + SET, 4, u64::from(want))?;
        return cx.set(at + PICKED, 1, 1);
    }
    let link = mark_link(byte(cx.g, at + super::CKIND) & 0x0f);
    if class_of(action) != class::CHOOSE
        || !legal(cx.env.derive.prog, link, arg_of(action))
        || excluded(cx, at).is_some_and(|x| u32::from(x) == arg_of(action))
    {
        return Err(StepError::OutOfRange);
    }
    cx.set(at + SET, 4, u64::from(arg_of(action)))?;
    cx.set(at + PICKED, 1, 1)
}

/// The mark link the entry choice of kind `k` writes.
const fn mark_link(k: u8) -> u16 {
    if k == kind::COLOUR {
        CHOSEN_COLOUR_LINK
    } else if k == kind::WORD {
        CHOSEN_WORD_LINK
    } else {
        CHOSEN_TYPE_LINK
    }
}

/// The entry-choice `Choose` frame's handler: the chooser's decision, then
/// the answer handed to the `Replace` frame below (CR 614.1c, 614.12).
pub(super) fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = byte(cx.g, at + SEAT);
    let live = cx.live_mask();
    let left = !has(live, seat);
    if !left && byte(cx.g, at + PICKED) < byte(cx.g, at + MAX) {
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::Choose,
        }));
    }
    let dest = cx.read(at + DEST, 2) as u16;
    // A chooser who left before answering makes no choice (CR 800.4a).
    let value = (!left)
        .then(|| u16::try_from(cx.read(at + SET, 4)).ok())
        .flatten();
    let reg = byte(cx.g, at + REG);
    cx.pop()?;
    match cx.frame(dest) {
        Some(g) if g.kind == FrameKind::Resolve => resolving(cx, g.at, reg, value)?,
        Some(g) => super::super::replace::entry_answer(cx, g, value)?,
        None => {}
    }
    Ok(Flow::Continue)
}

/// A creature type chosen as a spell or ability resolves (CR 608.2d, 205.3m;
/// `exec::choice::name`): the subtype id goes into register `reg` of the
/// `Resolve` frame at `at` and onto the resolving object as a
/// [`CHOSEN_TYPE_LINK`] row, which the rest of its instructions read as "the
/// chosen type" (CR 607.2; `crate::chosen::fill_resolving`). The row names the
/// stack object, so it leaves with it (CR 400.7). No answer (the chooser left,
/// CR 800.4a) writes nothing.
fn resolving<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    reg: u8,
    value: Option<u16>,
) -> Result<(), StepError> {
    let Some(v) = value else {
        return Ok(());
    };
    super::super::resolve::put_reg(cx, at, reg, u32::from(v))?;
    if gx_state::mutant::on("resolution-type-unkept") {
        return Ok(());
    }
    // The resolving spell or ability (CR 608.2): where the choice is kept.
    let obj = cx.read(usize::from(at) + super::super::resolve::OBJ, 4) as u32;
    // Engine point `resolving-choice-first-sticks` (debug builds only, CR
    // 607.1c): an ability's choice is kept on its source, and a source that
    // already holds one keeps it, so a later activation reads the first.
    let obj = if gx_state::mutant::on("resolving-choice-first-sticks") {
        let src = stack_source(cx, obj);
        if src != 0 {
            if crate::chosen::marks(cx.g, src).ty != 0 {
                return Ok(());
            }
            src
        } else {
            obj
        }
    } else {
        obj
    };
    let b = cx.batch()?;
    let ev = Event::new(gx_state::event::EventKind::LinkSet, b)
        .with_a(obj)
        .with_b(u32::from(CHOSEN_TYPE_LINK) | u32::from(v) << 16);
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// The source of the ability on the stack as `obj` (0 for a spell).
fn stack_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    obj: u32,
) -> u32 {
    let slots = &cx.g.regions().slots;
    gx_state::store::resolve(slots, ObjRef::from_u32(obj))
        .and_then(|si| slots.get(usize::from(si)))
        .map_or(0, |s| s.stack_source)
}
