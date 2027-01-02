//! `gx-core::exec::choice::library`: the library family's and the set
//! family's choices inside a resolution (a search's finds, CR 701.23; a
//! scry's or surveil's cards, CR 701.22, 701.25; a look, CR 701.20e).
//! Moved whole out of `choice.rs` to keep it under the file cap; see
//! `super` for the routing.
//!
//! Cost: none when absent; the routing runs only on a run's error path.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::op::{Arg, Instr, Opcode, Slot};
use gx_state::event::emit::act_kind;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::Buffer;

use super::super::{ExecError, Regs};
use crate::control::choose::library::zones;
use crate::control::choose::{self, library as lib};
use crate::control::{Ctx, Flow, FrameRef, GameStore, StepError, exec_error};

// ---------------------------------------------------------------- library

/// The library family's choice in a resolution (a search's finds, CR
/// 701.23; a scry's or surveil's cards, CR 701.22, 701.25; `exec::library`):
/// the `Resolve` frame suspends at the op after `SEARCH` (at the `SCRY` or
/// `SURVEIL` itself, which restarts), the set
/// register `reg` is emptied, and a `LIBRARY` `Choose` frame above it asks
/// the searcher to pick among the cards of its library that pass the
/// search's filter (`choose::library::begin`). The `SEARCH` op, at `last`,
/// names the filter in the routine's constants; the picks go into set
/// register `reg` and the routine runs on from there.
pub(super) fn library_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let ExecError::Choose {
        pc,
        kind,
        seat,
        min,
        max,
        reg,
    } = e
    else {
        return Err(exec_error(e, last));
    };
    // What the choice offers: a search's cards that pass the filter its op
    // names, or a scry's or surveil's top cards still to place (the op's
    // own state, kept in `aux`).
    let mut head = 0;
    let (filter, cards, source, ctl, within) = match posed_op(cx, f, last) {
        Some(op @ (Opcode::Scry | Opcode::Surveil)) => {
            let surveil = op == Opcode::Surveil;
            let cards = crate::exec::library::offered(cx.g, seat, kept[1] as u32, surveil);
            (None, Some(cards), 0, 0, None)
        }
        // CR 701.62a: manifest dread offers the top two cards of the library.
        Some(Opcode::Manifest) => {
            let cards = crate::exec::library::Cards::top(cx.g, seat, 2);
            (None, Some(cards), 0, 0, None)
        }
        _ => {
            let (filter, source, ctl, x) =
                posed_filter_nth(cx, f, last, Opcode::Search, (0, &mut head))
                    .ok_or_else(|| exec_error(e, last))?;
            let within = look_set(cx, f, last, regs).map_err(|_| exec_error(e, last))?;
            (Some((filter, x)), None, source, ctl, within)
        }
    };
    let pair = pair_of(head);
    // CR 701.23a: whose library it is, when that is not the searcher.
    let owner = if head & crate::exec::zones_head::OTHER == 0 {
        seat
    } else {
        owner_of(cx, f, last, regs).ok_or_else(|| exec_error(e, last))?
    };
    let names = head & crate::exec::library::HEAD_NAMES != 0;
    let looks = cards.is_some() || within.is_some();
    let search_top = search_limit(cx, seat, looks)?;
    let (area, none) = searchable(cx, (f, last), (seat, owner), head, looks)?;
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    if none {
        crate::control::resolve::put_set(cx, f.at, reg, None)?;
        return Ok(Flow::Continue);
    }
    let frame = open_choice(
        cx,
        (f.at, reg),
        (kind, seat, min, max),
        pair.is_some() || names,
    )?;
    crate::control::resolve::put_set(cx, f.at, reg, None)?;
    if let Some(n) = pair {
        pair_marks(cx, (f, last), (frame, seat), (n, area), search_top)
            .map_err(|_| exec_error(e, last))?;
    } else if let Some((filter, x)) = filter {
        if names {
            lib::pair_head(cx, frame, lib::NAMES)?;
        }
        let fcx = filter_cx(cx, &filter, (source, ctl, x), f);
        if let Some(a) = area {
            zones::begin(cx, frame, &a, (&filter, &fcx), search_top)?;
            return Ok(Flow::Continue);
        }
        lib::begin(
            cx,
            frame,
            (seat, owner),
            (&filter, &fcx),
            within,
            search_top,
        )?;
    } else if let Some(cards) = cards {
        lib::begin_slots(cx, frame, cards.as_slice())?;
    }
    if within.is_some() {
        super::forbidden::leave_out(cx, f, frame, (last, pc), reg, regs)?;
    }
    choose::clamp_bounds(cx, frame)?;
    Ok(Flow::Continue)
}

/// Suspends the frame and pushes the choice that asks the search's or look's cards.
fn open_choice<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (dest, reg): (u16, u8),
    (kind, seat, min, max): (u8, u8, u8, u8),
    pair: bool,
) -> Result<u16, StepError> {
    let spec = choose::Spec {
        kind: if pair { kind | lib::PAIR } else { kind },
        seat,
        min,
        max,
        apnap: false,
        dest,
        reg,
    };
    choose::push(cx, &spec)
}

/// The zones that a search with the header `head` names (CR 701.23a), `None` for the library alone, and whether
/// `seat` can search none of them (CR 101.2). A search of their own library is heard here.
fn searchable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (FrameRef, u16),
    (seat, owner): (u8, u8),
    head: u32,
    looks: bool,
) -> Result<(Option<zones::Area>, bool), StepError> {
    use crate::exec::zones_head::{LIBRARY, ZONES};
    if looks {
        return Ok((zones::Area::of(head, (seat, owner)), false));
    }
    let barred = barred(cx, seat)?;
    // CR 101.2: a player who can't search libraries searches the other zones the text names.
    // Engine point (CR 101.2): wrong, they search no zone at all.
    let without = match (barred, gx_state::mutant::on("barred-search-of-every-zone")) {
        (false, _) => 0,
        (true, false) => LIBRARY,
        (true, true) => ZONES,
    };
    let area = zones::Area::of(head & !without, (seat, owner));
    let none = barred && area.is_none();
    if !none && owner == seat && area.is_none_or(|a| has_library(&a, seat)) {
        searched(cx, seat, at)?;
    }
    Ok((area, none))
}

/// Whether `seat` can't search a library now (CR 101.2, 701.23a). What it would search isn't searched, nothing is
/// found, and what the text says after it is done, a shuffle too (CR 101.3).
fn barred<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    // Engine point (CR 101.2): wrong, a player who can't search finds a card.
    if gx_state::mutant::on("barred-search-finds") {
        return Ok(false);
    }
    let mut any = false;
    let kind = gx_prog::player_rule::kind::CANT_SEARCH;
    crate::control::player_rules::each(cx, seat, kind, |_| any = true)?;
    Ok(any)
}

/// Whether the zones a search names hold the library of `seat` (CR 701.23a).
fn has_library(a: &zones::Area, seat: u8) -> bool {
    a.zones.contains(&zone::library(usize::from(seat)))
}

/// Observes that `seat` searches their library (CR 701.23a), in a program that hears it: a batch of its own,
/// as an activation is (`trigger::activated`), and no event is written.
fn searched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (f, last): (FrameRef, u16),
) -> Result<(), StepError> {
    let heard = crate::act::acts_on::heard(cx.env.derive.prog);
    if !heard || goes_on(cx, f, last) || gx_state::mutant::on("search-not-heard") {
        return Ok(());
    }
    let row = Event::new(K::Act, 0)
        .with_seat(seat)
        .with_cause(act_kind::SEARCHED);
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let env = &mut *cx.env;
    crate::trigger::observe_batch::<J, L, G>(cx.g, cx.d, cx.log, &mut env.derive, &[row])
        .map_err(crate::trigger::step_error)
}

/// Whether the `SEARCH` at `last` goes on with one before it: an effect that searches more than once before
/// it shuffles searches the library only once (CR 701.23h). A search that a jump may have passed over, the
/// other branch of a choice, is none that happened. This reads the program's text, not what was carried out: a
/// first search that may be skipped and a second one before the same shuffle would be heard as two, and no
/// compiled card has them.
fn goes_on<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
) -> bool {
    // Engine point (CR 701.23h): wrong, each instruction is a search of its own.
    if gx_state::mutant::on("each-search-is-its-own") {
        return false;
    }
    // Engine point (CR 608.2c): wrong, the branch that was not taken counts as carried out.
    let every = gx_state::mutant::on("untaken-branch-searched");
    let (mut searched, mut passed_to) = (false, 0);
    for k in 0..last {
        let Some(i) = posed_instr(cx, f, k) else {
            continue;
        };
        match (i.op, i.args) {
            (Opcode::Search, _) => searched |= every || passed_to <= k,
            (Opcode::Shuffle, _) => searched = false,
            (Opcode::Jump, [Arg::Imm(to), ..])
            | (Opcode::JumpIf | Opcode::JumpIfNot, [_, Arg::Imm(to), _])
            | (
                Opcode::ForEachObj | Opcode::ForEachSeat | Opcode::ForEachIn | Opcode::Follow,
                [_, _, Arg::Imm(to)],
            ) if to <= last => passed_to = passed_to.max(to),
            _ => {}
        }
    }
    searched
}

/// The owner of the library that the `SEARCH` at `last` searches for its controller
/// (`zones_head::OTHER`): the seat its register argument holds.
fn owner_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    regs: &Regs,
) -> Option<u8> {
    let Some(Instr {
        args: [_, _, Arg::Reg(k)],
        ..
    }) = posed_instr(cx, f, last)
    else {
        return None;
    };
    let seat = u8::try_from(*regs.r.get(usize::from(k))?).ok()?;
    (usize::from(seat) < cx.seats()).then_some(seat)
}

/// The filter count (with `SHARED`) of a pair search whose header is `head`; `None` for any other.
fn pair_of(head: u32) -> Option<u8> {
    let shared = if head & crate::exec::library::PAIR_SHARED != 0 {
        crate::control::choose::library::SHARED
    } else {
        0
    };
    let n = (head >> 8 & 7) as u8;
    (2..=5).contains(&n).then_some(n | shared)
}

/// Marks the cards of a pair search's filters (CR 701.23b) on the choice
/// `frame`, `n` its filter count (and `SHARED` for a shared land type search,
/// whose first row marks the candidates alone and must mark first,
/// CR 205.3i, 305.6). `Err` when the routine names no such filter row.
/// The top-cards limit of a real search (CR 701.23a), asked once here where the choice is known
/// to be a search; a look, an order or a kept set passes `None` and never asks. Engine point
/// `search-top-cuts-a-look`: wrong, the limit also cuts a look.
fn search_limit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    looks: bool,
) -> Result<Option<usize>, StepError> {
    if looks && !gx_state::mutant::on("search-top-cuts-a-look") {
        return Ok(None);
    }
    let mut top = None;
    crate::control::player_rules::search_top(cx, seat, &mut top)?;
    Ok(top)
}

fn pair_marks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (f, last): (FrameRef, u16),
    (frame, seat): (u16, u8),
    (n, area): (u8, Option<zones::Area>),
    search_top: Option<usize>,
) -> Result<(), StepError> {
    let within = area.map_or(lib::own(seat), |a| a.zones);
    lib::pair_head(cx, frame, n)?;
    let shared = n & lib::SHARED != 0;
    let row = |cx: &mut Ctx<'_, '_, J, L, G, C>, k: usize| {
        let (filter, source, ctl, x) = posed_filter_nth(cx, f, last, Opcode::Search, (k, &mut 0))
            .ok_or(StepError::Exec(last))?;
        let fcx = filter_cx(cx, &filter, (source, ctl, x), f);
        Ok::<_, StepError>((filter, fcx))
    };
    if shared {
        let (filter, fcx) = row(cx, 0)?;
        lib::begin(cx, frame, (seat, seat), (&filter, &fcx), None, search_top)?;
    }
    for j in 0..usize::from(n & 7) {
        let (filter, fcx) = row(cx, usize::from(shared) + j)?;
        lib::mark_filter(cx, frame, within, j, (&filter, &fcx), search_top)?;
    }
    if let Some(a) = area {
        zones::look(cx, &a, search_top)?;
    } else if !shared {
        lib::look_at_library(cx, seat, seat, search_top)?;
    }
    Ok(())
}

/// The context `filter` is tested in for a search posed by the ability whose
/// source is `source` and controller `ctl`, with the announced `x` (CR 107.3a).
fn filter_cx<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    filter: &pf::Filter,
    (source, ctl, x): (u32, u8, i16),
    f: FrameRef,
) -> FilterCx {
    let mut fcx = FilterCx {
        controller: ctl,
        source,
        attached: if filter.reads_attached() {
            crate::trigger::attached_of(cx.g.regions().slots, source)
        } else {
            0
        },
        source_card: if filter.reads_source_card() {
            crate::act::lki::source_card_for_resolving(cx.g, source)
        } else {
            0
        },
        protector: crate::chosen::protector_cx(cx.g, filter, source),
        // CR 510.2: the source's damage seats, read only for the history atom.
        mark: crate::target::mark_of(cx.g, filter, source),
        // CR 107.3a: the X the resolving spell or ability announced.
        x,
        ..FilterCx::default()
    };
    // CR 702.124j, 701.42b, 201.5: the name of the source or its pair.
    crate::filter_cx::fill_names(cx.g, &cx.d.view(), cx.env.derive.prog, filter, &mut fcx, 0);
    // CR 607.2, 608.2d: what was chosen as this resolves, or the source's own choice.
    let q = cx.read(usize::from(f.at) + crate::control::resolve::OBJ, 4) as u32;
    crate::chosen::fill_resolving(cx.g, filter, &mut fcx, q);
    fcx
}

/// The opcode of the instruction at `last` of the `Resolve` frame `f`'s routine.
fn posed_op<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
) -> Option<Opcode> {
    posed_instr(cx, f, last).map(|i| i.op)
}

/// For a look's choice (`SEARCH` with `exec::library::SEARCH_LOOK` in its
/// counts register, CR 701.20e), the frame byte offset of the `Resolve`
/// frame `f`'s set register `LOOK_SET`, whose cards it offers; `None` for a
/// search. A look in a frame with no such register is malformed (`Err`).
fn look_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    regs: &Regs,
) -> Result<Option<usize>, ()> {
    use crate::exec::library::{LOOK_SET, SEARCH_LOOK};
    use gx_state::event::emit::set_tail;
    use gx_state::store::d04_control_stack::FrameResolve;
    let Some(Instr {
        op: Opcode::Search,
        args: [Arg::Reg(k), _, _],
    }) = posed_instr(cx, f, last)
    else {
        return Ok(None);
    };
    if regs
        .r
        .get(usize::from(k))
        .is_none_or(|&c| c & SEARCH_LOOK == 0)
    {
        return Ok(None);
    }
    let tail = usize::from(f.at) + FrameResolve::SIZE;
    if cx.read(tail + set_tail::K, 1) <= u64::from(LOOK_SET) {
        return Err(());
    }
    let len = cx.g.regions().slots.len() / 8;
    Ok(Some(tail + set_tail::SETS + usize::from(LOOK_SET) * len))
}

/// The instruction at `last` of the `Resolve` frame `f`'s routine.
pub(in crate::exec) fn posed_instr<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
) -> Option<Instr> {
    use gx_state::store::d04_control_stack::FrameResolve;
    let at = usize::from(f.at);
    let o = ObjRef::from_u32(cx.read(at + core::mem::offset_of!(FrameResolve, obj), 4) as u32);
    let prog = cx.env.derive.prog;
    let fl = cx.read(at + core::mem::offset_of!(FrameResolve, flags), 1) as u8;
    let routine = cx.read(at + core::mem::offset_of!(FrameResolve, routine), 2) as u16;
    let r = cx.g.regions();
    let s = gx_state::store::resolve(r.slots, o).and_then(|si| r.slots.get(usize::from(si)));
    let spell = crate::control::resolve::fused::text_in(prog, s, (fl, routine))?;
    let word = spell.ops.get(usize::from(last))?;
    gx_prog::op::Instr::decode(*word).ok()
}

/// The filter the instruction `op` at `last` of the `Resolve` frame `f`'s
/// routine names, with the ability's source (a spell is its own source, an
/// ability's is its source: CR 113.7a) and controller.
pub(crate) fn posed_filter<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    op: Opcode,
) -> Option<(pf::Filter, u32, u8, i16)> {
    posed_filter_nth(cx, f, last, op, (0, &mut 0))
}

/// The choice instruction and its filter that the `Resolve` frame at `dest` waits for, with its
/// last operand's value (the count word for an object choice, the packed mode for `CHOOSE_OBJS`).
pub(crate) fn posed_choice<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    dest: u16,
) -> Option<(Opcode, pf::Filter, u32, u8, i16, u32)> {
    let f = cx
        .frame(dest)
        .filter(|f| f.kind == crate::control::FrameKind::Resolve)?;
    let last = f.pc.checked_sub(1)?;
    let ins = posed_instr(cx, f, last)?;
    if !matches!(
        ins.op,
        Opcode::ChooseObjs | Opcode::ChooseObj | Opcode::ChooseHand
    ) {
        return None;
    }
    let (filter, source, ctl, x) = posed_filter(cx, f, last, ins.op)?;
    let raw = match ins.args[2] {
        Arg::Imm(v) => u32::from(v),
        Arg::Reg(r) => {
            let regs = crate::control::resolve::load_regs(cx, usize::from(f.at));
            regs.r.get(usize::from(r)).copied().unwrap_or(0)
        }
        _ => return None,
    };
    Some((ins.op, filter, source, ctl, x, raw))
}

/// [`posed_filter`] of the `nth` of the consecutive filter rows from the one
/// the instruction names (a pair search's filters, CR 701.23b); `head` is set to the header word of
/// a pair search or a search of several zones, and left alone for any other search.
pub(super) fn posed_filter_nth<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    op: Opcode,
    (nth, head): (usize, &mut u32),
) -> Option<(pf::Filter, u32, u8, i16)> {
    use gx_state::store::d04_control_stack::FrameResolve;
    let at = usize::from(f.at);
    let o = ObjRef::from_u32(cx.read(at + core::mem::offset_of!(FrameResolve, obj), 4) as u32);
    let ctl = cx.read(at + core::mem::offset_of!(FrameResolve, ctl), 1) as u8;
    let prog = cx.env.derive.prog;
    let fl = cx.read(at + core::mem::offset_of!(FrameResolve, flags), 1) as u8;
    let routine = cx.read(at + core::mem::offset_of!(FrameResolve, routine), 2) as u16;
    let (spell, src) = {
        let r = cx.g.regions();
        let s = gx_state::store::resolve(r.slots, o).and_then(|si| r.slots.get(usize::from(si)));
        // A spell that left the stack while it resolves is its own source.
        let src = s.map_or(0, |s| s.stack_source);
        let spell = crate::control::resolve::fused::text_in(prog, s, (fl, routine))?;
        (spell, src)
    };
    let x = {
        let n = cx.layout_seats();
        crate::target::stack_x(prog, cx.g.regions().slots, n, o.to_u32())
    };
    let ins = spell
        .ops
        .get(usize::from(last))
        .and_then(|x| gx_prog::op::Instr::decode(*x).ok());
    let Some(Instr {
        op: found_op,
        args: [_, Arg::Imm(k), _],
    }) = ins
    else {
        return None;
    };
    if found_op != op {
        return None;
    }
    let mut at = usize::from(k);
    // The header word comes first (`exec::library::PAIR_HEAD`).
    if let Some(&w) = spell.consts.get(at)
        && w & 0xff == crate::exec::library::PAIR_HEAD
    {
        (at, *head) = (at + 1, w);
    }
    for _ in 0..nth {
        at += pf::Filter::decode(spell.consts.get(at..)?)?.words();
    }
    let filter = spell.consts.get(at..).and_then(pf::Filter::decode)?;
    let source = if src != 0 { src } else { o.to_u32() };
    Some((filter, source, ctl, x))
}

// ---------------------------------------------------------------- object

/// The set family's choice in a resolution (`CAST` with `ONE`, CR 608.2g):
/// the `Resolve` frame suspends at the `CAST` op itself, since the op runs
/// again once the pick lands, and a `SET` `Choose` frame above it offers the
/// castable candidates the op left in set register `reg` (`choose::set`).
/// The delivery replaces that register, so the re-run casts exactly the
/// picked card; the register is left alone here.
pub(super) fn set_resolve<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    regs: &Regs,
    kept: [u64; 2],
    last: u16,
) -> Result<Flow, StepError> {
    let ExecError::Choose {
        pc,
        kind,
        seat,
        min,
        max,
        reg,
    } = e
    else {
        return Err(exec_error(e, last));
    };
    let cast_kept = if kind == crate::control::choose::kind::SET
        && let Some(Instr {
            op: Opcode::Cast,
            args: [_, Arg::Imm(flags), cap_arg],
        }) = posed_instr(cx, f, last)
    {
        let cap = match cap_arg {
            Arg::Imm(v) => u32::from(v),
            Arg::Reg(r) => regs.r.get(usize::from(r)).copied().unwrap_or(0xFFFF),
            _ => 0xFFFF,
        };
        // The op pruned the set by its filter already (CR 601.3e), or a cost it names has none: no cap. `c` may be
        // who casts too (CR 608.2g).
        use crate::exec::cast_flag::{self, BY, FACE_FILTER, MADNESS, cost_of};
        let cap = if flags & (FACE_FILTER | MADNESS) != 0 {
            0xFFFF
        } else if flags & BY != 0 {
            cast_flag::by(cap).1
        } else {
            cap
        };
        let row = cost_of(kept[1] as u32);
        Some(filter_cast_set(cx, f, (reg, seat), flags, (cap, row))?)
    } else {
        None
    };
    crate::control::resolve::suspend(cx, f, regs, pc, kept)?;
    // CR 608.2d, 601.2: with no playable candidate left (or one mandatory one),
    // skip the pick list; `CAST` re-runs on the pruned set.
    if let Some(n) = cast_kept
        && (n == 0 || (min > 0 && n == 1))
    {
        return Ok(Flow::Continue);
    }
    let spec = crate::control::choose::Spec {
        kind: kind & !crate::control::choose::APNAP,
        seat,
        min,
        max,
        apnap: false,
        dest: f.at,
        reg,
    };
    let frame = crate::control::choose::push(cx, &spec)?;
    crate::control::choose::set::begin(cx, frame, f.at, reg)?;
    super::tell_earlier(cx, (f, last), frame, regs)?;
    if kind == crate::control::choose::kind::SET && cast_kept.is_none() {
        super::forbidden::leave_out(cx, f, frame, (last, pc), reg, regs)?;
    }
    if let Some(w) = pick_rule(cx, f, last, regs) {
        crate::control::choose::rule::set(cx, frame, w)?;
    }
    crate::control::choose::clamp_bounds(cx, frame)?;
    Ok(Flow::Continue)
}

/// The pick among the objects of a set register that `Resolve` frame `f` waits on at `last`
/// (`CHOOSE_HAND` in the `AMONG` mode, CR 608.2d): where the ops that filled register `reg` begin,
/// and the bounds the pick asks for. The run from there to `last` only reads the game and writes
/// registers, so running it once more finds the objects that are there now (CR 610.3, 800.4a).
/// With them, the registers that held something before that run: they are not emptied for it.
/// `None` for another op, for a register no filter filled in that run, for one that held something
/// before it, and for a run that does not stand alone in the text ([`sealed`]).
pub(crate) fn set_source<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    reg: u8,
) -> Option<(u16, (u8, u8), u32)> {
    let ins = posed_instr(cx, f, last).filter(|i| i.op == Opcode::ChooseHand)?;
    let raw = match ins.args[2] {
        Arg::Imm(v) => u32::from(v),
        Arg::Reg(r) => {
            let regs = crate::control::resolve::load_regs(cx, usize::from(f.at));
            regs.r.get(usize::from(r)).copied()?
        }
        _ => return None,
    };
    let (min, max, mode) = super::hand_bounds(raw);
    if mode != gx_prog::op::choose_hand::AMONG {
        return None;
    }
    let mut first = last;
    while let Some(at) = first.checked_sub(1) {
        if !posed_instr(cx, f, at).is_some_and(|i| only_reads(i.op)) {
            break;
        }
        first = at;
    }
    let start = (first..last).find(|&at| fills(cx, f, at, reg))?;
    let held = (first..start).any(|at| {
        posed_instr(cx, f, at).is_some_and(|i| {
            i.op == Opcode::SetOp
                && crate::exec::Exec::imm(i.args[0]) == u16::from(reg)
                && crate::exec::Exec::imm(i.args[2]) != crate::exec::sets::set_op::CLEAR
        })
    });
    if held
        || !sealed(
            (0..=u16::MAX).map_while(|at| posed_instr(cx, f, at)),
            start,
            last,
        )
    {
        return None;
    }
    let kept = (first..start)
        .filter_map(|at| posed_instr(cx, f, at))
        .filter(|i| match i.op {
            Opcode::SetAdd => true,
            Opcode::SetOp => crate::exec::Exec::imm(i.args[2]) != crate::exec::sets::set_op::CLEAR,
            _ => false,
        })
        .fold(0, |m, i| m | bit(i.args[0]));
    Some((start, (min, max), kept))
}

/// Whether the ops of `text` from `start` to `last` can be run once more by themselves: no jump,
/// `NEXT` or loop exit among them goes back past `start`, which would run writing ops twice, and
/// none from outside them lands after `start` and up to `last`, which would run a branch that was
/// not taken.
fn sealed(text: impl Iterator<Item = Instr>, start: u16, last: u16) -> bool {
    text.zip(0u16..).all(|(ins, at)| {
        let inside = (start..last).contains(&at);
        ins.op.info().slots.iter().zip(ins.args).all(|(slot, arg)| {
            let to = crate::exec::Exec::imm(arg);
            *slot != Slot::Pc
                || if inside {
                    to >= start
                } else {
                    to <= start || to > last
                }
        })
    })
}

/// The bit of set register `reg` in a mask of registers.
fn bit(reg: Arg) -> u32 {
    1u32.checked_shl(u32::from(crate::exec::Exec::imm(reg)))
        .unwrap_or(0)
}

/// Whether the op at `at` is a loop over the objects that pass a filter that adds them to `reg`.
fn fills<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: u16,
    reg: u8,
) -> bool {
    let Some(head) = posed_instr(cx, f, at).filter(|i| i.op == Opcode::ForEachObj) else {
        return false;
    };
    (at + 1..crate::exec::Exec::imm(head.args[2])).any(|k| {
        posed_instr(cx, f, k).is_some_and(|i| {
            i.op == Opcode::SetAdd && crate::exec::Exec::imm(i.args[0]) == u16::from(reg)
        })
    })
}

/// Whether `op` only reads the game and writes registers.
const fn only_reads(op: Opcode) -> bool {
    use Opcode as O;
    matches!(
        op,
        O::ForEachObj
            | O::Next
            | O::Jump
            | O::JumpIf
            | O::JumpIfNot
            | O::Test
            | O::Load
            | O::Add
            | O::Sub
            | O::Eq
            | O::Ne
            | O::Lt
            | O::Le
            | O::Get
            | O::CountSet
            | O::InSet
            | O::SetOp
            | O::SetAdd
    )
}

// The op table says what each op may emit: an op that only reads emits nothing but register writes.
const _: () = {
    let mut rest: &[gx_prog::op::OpInfo] = &gx_prog::op::ROWS;
    while let [row, tail @ ..] = rest {
        assert!(!only_reads(row.code) || row.emits & !K::FrameSet.mask() == 0);
        rest = tail;
    }
};

/// The set registers the ops from `start` to `last` add to: they are emptied before the ops run once
/// more, so that an object that no longer passes is gone from them.
pub(crate) fn set_filled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (start, last): (u16, u16),
) -> u32 {
    (start..last)
        .filter_map(|at| posed_instr(cx, f, at))
        .filter(|i| {
            i.op == Opcode::SetAdd
                || i.op == Opcode::SetOp
                    && crate::exec::Exec::imm(i.args[2]) == crate::exec::sets::set_op::UNION
                    && i.args[0] != i.args[1]
        })
        .fold(0, |m, i| m | bit(i.args[0]))
}

/// The rule the `CHOOSE_HAND` at `last` has for its picks (CR 608.2d, `choose::rule`), with the limit
/// its register holds.
fn pick_rule<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    last: u16,
    regs: &Regs,
) -> Option<u16> {
    use gx_prog::op::choose_hand::rule;
    let Some(Instr {
        op: Opcode::ChooseHand,
        args: [_, Arg::Imm(w), _],
    }) = posed_instr(cx, f, last)
    else {
        return None;
    };
    let (kind, at) = rule::unpack(w);
    if w & rule::REG == 0 {
        return (w != 0).then_some(w);
    }
    let n = *regs.r.get(usize::try_from(at).ok()?)?;
    Some(rule::pack(kind, n as i32))
}

/// Prunes set register `reg` of `Resolve` frame `f` to cards with at least one
/// face `seat` can legally and affordably cast under `flags` and cap `cap`,
/// for the cost of permission `row` where there is one
/// (CR 601.2, 608.2g), returning how many remain.
fn filter_cast_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (reg, seat): (u8, u8),
    flags: u16,
    cap: (u32, Option<u16>),
) -> Result<usize, StepError> {
    use gx_state::event::emit::set_tail;
    use gx_state::store::d04_control_stack::FrameResolve;
    let tail = usize::from(f.at) + FrameResolve::SIZE;
    if usize::from(reg) >= cx.read(tail + set_tail::K, 1) as usize {
        return Err(StepError::BadFrame(f.at));
    }
    let s = cx.g.regions().slots.len();
    let len = s / 8;
    let base = tail + set_tail::SETS + usize::from(reg) * len;
    let mut kept = 0usize;
    for w in (0..len).step_by(8) {
        let orig = cx.read(base + w, 8);
        if orig == 0 {
            continue;
        }
        let mut next = orig;
        let mut bits = orig;
        while bits != 0 {
            let b = bits.trailing_zeros() as usize;
            bits &= bits - 1;
            let si = w * 8 + b;
            let card = cx.g.regions().slots.get(si).map(|sl| ObjRef {
                slot: si as u16,
                incarnation: sl.incarnation,
            });
            let ok = match card {
                Some(c) => {
                    crate::control::resolve::begin_cast::any_playable(cx, seat, c, flags, cap)?
                }
                None => false,
            };
            if ok {
                kept += 1;
            } else {
                next &= !(1u64 << b);
            }
        }
        if next != orig {
            cx.set(base + w, 8, next)?;
        }
    }
    Ok(kept)
}

/// The library family's choice in a mana ability's activation: today's
/// refusal.
pub(super) fn library_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    e: ExecError,
    pc: u16,
) -> Result<Flow, StepError> {
    let _ = (cx, f);
    Err(exec_error(e, pc))
}

#[cfg(test)]
mod tests {
    use super::{Arg, Instr, Opcode, sealed};

    fn op(op: Opcode, slot: usize, to: u16) -> Instr {
        let mut args = [Arg::None; 3];
        args[slot] = Arg::Imm(to);
        Instr { op, args }
    }

    /// A text of `len` ops with `jumps` among them, each at its place.
    fn text(len: u16, jumps: &[(u16, Instr)]) -> impl Iterator<Item = Instr> {
        (0..len).map(move |at| {
            let plain = Instr {
                op: Opcode::Load,
                args: [Arg::Reg(0), Arg::Imm(0), Arg::None],
            };
            jumps.iter().find(|j| j.0 == at).map_or(plain, |j| j.1)
        })
    }

    /// The run is ops 4 to 8; 8 is the choice.
    #[test]
    fn a_run_that_leaves_backward_is_not_run_again() {
        for (jump, slot) in [(Opcode::Next, 0), (Opcode::Jump, 0), (Opcode::JumpIf, 1)] {
            assert!(!sealed(text(12, &[(6, op(jump, slot, 2))]), 4, 8));
            assert!(sealed(text(12, &[(6, op(jump, slot, 4))]), 4, 8));
            assert!(sealed(text(12, &[(6, op(jump, slot, 10))]), 4, 8));
        }
        assert!(!sealed(
            text(12, &[(4, op(Opcode::ForEachObj, 2, 3))]),
            4,
            8
        ));
    }

    #[test]
    fn a_run_entered_past_its_start_is_not_run_again() {
        for at in [1, 10] {
            for to in [5, 8] {
                assert!(!sealed(text(12, &[(at, op(Opcode::Jump, 0, to))]), 4, 8));
            }
            for to in [4, 9] {
                assert!(sealed(text(12, &[(at, op(Opcode::Jump, 0, to))]), 4, 8));
            }
        }
    }
}
