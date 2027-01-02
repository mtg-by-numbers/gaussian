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
//! its chosen type ([`keep`]); the same list and answer apply, but for the type "other than" names,
//! kept in the frame's `filter` field ([`set_except`]). That choice passes to another player when its
//! chooser has left (CR 800.4g, `choose/player.rs`).
//!
//! Cost: cold; runs only for a permanent whose entry asks for a choice.

use gx_prog::chosen::{self, Question};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::derive::{Program, View};

use super::{DEST, FILTER, MAX, PICKED, REG, SEAT, SET, byte, has, kind};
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

/// Whether subtype id `id` belongs to one of the card types `of` in `prog`
/// (CR 205.3m, 205.3p: kindred types are creature types).
fn is_type(prog: &dyn Program, of: u16, id: u16) -> bool {
    id != 0
        && (prog.subtype_types(id) & of != 0
            || gx_state::mutant::on("type-choice-offers-any-subtype"))
}

/// The values `ask` offers in `prog`, ascending: its options (CR 105.1,
/// 607.2f, 208.2b), or the subtype ids of its card types (CR 205.3m).
fn offers(prog: &dyn Program, ask: Question) -> impl Iterator<Item = u16> + '_ {
    let (ids, of) = match ask {
        Question::Subtype(of) => (1..type_end(prog), of),
        Question::BasicLand(_) => (1..type_end(prog), ty::LAND),
        Question::Listed(_) => (1..type_end(prog), ty::CREATURE | ty::KINDRED),
        // A name has a rule of its own (`choose::name`), and an object is a pick of the resolving ability.
        Question::Name | Question::Object => (0..0, 0),
        Question::Colour
        | Question::Option(_)
        | Question::Seat
        | Question::Number
        | Question::CardType(_) => (0..ask.options().unwrap_or(0), 0),
    };
    ids.filter(move |&id| (of == 0 || is_type(prog, of, id)) && listed(prog, ask, id))
}

/// Whether value `id` is on the list of `ask`, if it has one: basic land types (CR 305.6), creature
/// types (CR 205.3m) or card types (CR 205.2a).
fn listed(prog: &dyn Program, ask: Question, id: u16) -> bool {
    // Engine point (CR 607.2d): wrong, the list the card names is not kept to.
    if gx_state::mutant::on("entry-choice-list-ignored") {
        return true;
    }
    match ask {
        Question::BasicLand(of) => {
            let at = prog.basic_land_subtypes().iter().position(|&b| b == id);
            at.is_some_and(|i| of >> i & 1 != 0)
        }
        Question::Listed(at) => {
            let list = chosen::TYPE_LISTS.get(usize::from(at));
            list.is_some_and(|l| prog.subtype_name(id).is_some_and(|n| l.contains(&n)))
        }
        Question::CardType(of) => of.checked_shr(u32::from(id)).is_some_and(|t| t & 1 != 0),
        _ => true,
    }
}

/// Whether `prog` offers anything in the entry choice of kind `k` with the entering face's
/// `except` ([`chosen::asked`]).
pub(super) fn any_candidate(prog: &dyn Program, k: u8, except: Option<u8>) -> bool {
    chosen::asked(k, except).is_some_and(|ask| offers(prog, ask).next().is_some())
}

/// Whether `prog` has a creature type besides subtype id `except`, 0 for none (CR 101.3, 608.2d).
pub(crate) fn any_type_but(prog: &dyn Program, except: u16) -> bool {
    let row = chosen::row(chosen::kind::TYPE);
    row.is_some_and(|r| offers(prog, r.ask).any(|id| id != except))
}

/// Records in the `TYPE` frame at `at` of a resolution the subtype id it does not offer, 0 for none.
pub(crate) fn set_except<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    id: u16,
) -> Result<(), StepError> {
    cx.set(usize::from(at) + FILTER, 2, u64::from(id))
}

/// The frame kind that poses `ask`.
pub(crate) const fn frame_kind(ask: Question) -> u8 {
    match ask {
        Question::Subtype(_) | Question::BasicLand(_) | Question::Listed(_) => kind::TYPE,
        Question::Colour => kind::COLOUR,
        Question::Option(_) | Question::Number | Question::CardType(_) => kind::WORD,
        Question::Seat => kind::PLAYER,
        // No frame asks for an object: it is never the first of its frame's questions ([`asked`]).
        Question::Name | Question::Object => kind::NAME,
    }
}

/// What the frame at `at` asks: the kept value its `Replace` frame waits for, as the entering face
/// limits it (CR 614.1c), else the first one its kind poses.
fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<Question> {
    let k = byte(cx.g, at + super::CKIND) & 0x0f;
    let dest = cx.read(at + DEST, 2) as u16;
    if let Some(g) = cx.frame(dest).filter(|g| g.kind == FrameKind::Replace)
        && let Some(kept) = super::super::replace::asked_link(cx, g).and_then(chosen::of_link)
    {
        let except = super::super::replace::entry_except(cx, g, kept);
        return chosen::asked(kept, except);
    }
    let mut asks = chosen::ROWS.iter().map(|r| r.ask);
    asks.find(|&a| frame_kind(a) == k)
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
/// (CR 105.1), or `CHOOSE | 0..1` for the two words (CR 607.2f), or each number from the lowest to
/// the highest printed (CR 107.1), with no `DONE`.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) {
    let at = f.at as usize;
    let prog = cx.env.derive.prog;
    // CR 702.155b: read ahead offers chapter 1 up to the final chapter number.
    if let Some(n) = ahead_n(cx, at) {
        for i in 0..u32::from(n) {
            if !sink.push(code(class::CHOOSE, i)) {
                return;
            }
        }
        return;
    }
    if let Some((lo, hi)) = numbers(cx, at) {
        for i in lo..=hi {
            sink.push(code(class::CHOOSE, u32::from(i)));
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
    let Some(ask) = asked(cx, at) else { return };
    let skip = excluded(cx, at);
    for i in offers(prog, ask).filter(|&i| !skip.is_some_and(|x| bars(x, i))) {
        if !sink.push(code(class::CHOOSE, u32::from(i))) {
            return;
        }
    }
}

/// Whether `skip` bars option `v`: for `0x20 | mask`, only colours with bit `v` in `mask` are
/// allowed (CR 105.1: "choose black or red"); otherwise `skip` is the single excluded value.
fn bars(skip: u16, v: u16) -> bool {
    if skip >= 0x20 && v < 5 {
        !gx_state::mutant::on("enter-colour-list-offers-all") && ((skip & 0x1F) >> v) & 1 == 0
    } else {
        skip == v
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
        .or_else(|| super::super::replace::counter_options(cx, g))
        .or_else(|| super::super::replace::tucked::options(cx, g))
}

/// The lowest and the highest number the entry choice in the frame at `at` offers when it is one of
/// a number (CR 107.1, 614.12), as the entering face prints them or the life paid for it allows; `None` for any other.
fn numbers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<(u8, u8)> {
    if byte(cx.g, at + super::CKIND) & 0x0f != kind::WORD {
        return None;
    }
    let dest = cx.read(at + DEST, 2) as u16;
    let g = cx.frame(dest).filter(|g| g.kind == FrameKind::Replace)?;
    match super::super::replace::entry_except(cx, g, chosen::kind::NUMBER)? {
        // CR 119.4: any amount of the life the chooser can pay.
        chosen::LIFE => Some((0, super::super::replace::most_life(cx, g)?)),
        code => Some(chosen::numbers(code)),
    }
}

/// The value the choice in the frame at `at` does not offer: the colour index of an entry's
/// "choose a colour other than black" (CR 105.1), read from the `Replace` frame it answers, or the
/// subtype id of a resolution's "creature type other than Wall" ([`set_except`]); `None` for any
/// other. The other values keep their option numbers.
fn excluded<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<u16> {
    let k = byte(cx.g, at + super::CKIND) & 0x0f;
    let dest = cx.read(at + DEST, 2) as u16;
    let g = cx.frame(dest)?;
    match (k, g.kind) {
        (kind::COLOUR, FrameKind::Replace) => {
            super::super::replace::entry_except(cx, g, chosen::kind::COLOUR).map(u16::from)
        }
        (kind::TYPE, FrameKind::Resolve) => {
            let id = cx.read(at + FILTER, 2) as u16;
            (id != 0).then_some(id)
        }
        _ => None,
    }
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

/// What a question about an object on its way is about ([`placed`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The entering object; a token has its slot from the batch that waits, and is there after it (CR 111.2).
    /// `None` when the question is which card goes into a library next (CR 401.4): each option is one of them.
    pub object: Option<ObjRef>,
    /// The card of a token.
    pub token: Option<u16>,
}

/// The entering object for which the frame at byte `at` asks what it attacks (CR 508.4) or enchants (CR 303.4f);
/// `None` for any other question. Every option of such a question is a target operand (`legal::operand::target`).
/// Read-only: only a session calls it. Cost: two frame headers, and for a question of its kind the staged rows.
pub fn placed<G: EmitStore>(g: &mut G, at: u16) -> Option<Placed> {
    let r = g.regions();
    let f = super::super::frame_at(r.frames, r.control.used, at)
        .filter(|f| f.kind == FrameKind::Choose)?;
    let base = usize::from(f.at);
    (r.frames.get(base + super::CKIND)? & 0x0f == kind::TYPE).then_some(())?;
    let b: [u8; 2] = r
        .frames
        .get(base + DEST..base + DEST + 2)?
        .try_into()
        .ok()?;
    let to = super::super::frame_at(r.frames, r.control.used, u16::from_le_bytes(b))
        .filter(|d| d.kind == FrameKind::Replace)?;
    let (object, token) = super::super::replace::subject(g, to)?;
    Some(Placed { object, token })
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
    if let Some((lo, hi)) = numbers(cx, at) {
        let i = arg_of(action);
        if class_of(action) != class::CHOOSE || !(u32::from(lo)..=u32::from(hi)).contains(&i) {
            return Err(StepError::OutOfRange);
        }
        cx.set(at + SET, 4, u64::from(i))?;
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
    let prog = cx.env.derive.prog;
    let ask = asked(cx, at);
    if class_of(action) != class::CHOOSE
        || !ask.is_some_and(|a| offers(prog, a).any(|i| u32::from(i) == arg_of(action)))
        || excluded(cx, at).is_some_and(|x| bars(x, arg_of(action) as u16))
    {
        return Err(StepError::OutOfRange);
    }
    cx.set(at + SET, 4, u64::from(arg_of(action)))?;
    cx.set(at + PICKED, 1, 1)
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
    let ck = byte(cx.g, at + super::CKIND);
    if left && super::player::pass_on(cx, f.at, (ck, seat, live), true)? {
        return Ok(Flow::Continue);
    }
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
        Some(g) if g.kind == FrameKind::Resolve => {
            keep(cx, g.at, reg, (chosen::kind::TYPE, value))?
        }
        Some(g) => super::super::replace::entry_answer(cx, g, value)?,
        None => {}
    }
    Ok(Flow::Continue)
}

/// A creature type or a card name chosen as a spell or ability resolves (CR 608.2d, 205.3m,
/// 201.4; `exec::choice::name`): the value of kind `k` goes into register `reg` of the
/// `Resolve` frame at `at` and onto the resolving object as a row of that
/// kind's link, which the rest of its instructions read as "the
/// chosen type" or "the chosen name" (CR 607.2; `crate::chosen::fill_resolving`). The row names the
/// stack object, so no other object reads it (CR 400.7); a spell that left with its
/// controller has it too, for the rest of its text (CR 608.2m). No answer writes nothing.
pub(super) fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    reg: u8,
    (k, value): (u8, Option<u16>),
) -> Result<(), StepError> {
    let (Some(v), Some(kept)) = (value, chosen::row(k)) else {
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
            if crate::chosen::marks(cx.g, src).get(k).is_some() {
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
        .with_b(u32::from(kept.link) | u32::from(v) << 16);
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
