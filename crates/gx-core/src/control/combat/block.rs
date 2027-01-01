//! `gx-core::control::combat::block`: the `DeclareBlockers` frame (CR 509.1).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Flow"; D16.
//!
//! Each defending seat declares in APNAP order from the active seat (CR
//! 509.1, 101.4): the frame poses `BLOCK(slot, row)` for every untapped,
//! phased-in creature the seat controls that is not blocking yet, and every
//! live attacker attacking that seat or a planeswalker it controls (509.1a),
//! then `DONE`. Choosing one emits one `DeclareBlocker` into `COMBAT`
//! (509.1g-h) and defers trigger observation to the closing batch in
//! [`send::declared`] once every defending seat has declared and paid
//! (509.1i, 509.2a). `DONE` passes to the next defending seat; after the last
//! the frame runs [`send::declared`] and pops.
//! A creature blocks at most one attacker unless a `Kind::BlockExtra` check
//! lets it block an additional creature (CR 509.1a): it is offered again while
//! its pairs number at most the extra count, each pair its own `DeclareBlocker`
//! (and its own `blocks` trigger, CR 509.3b). The pinned rules have no damage
//! assignment order (509 and 510 at the 2026-11-06 release), so blockers
//! declare nothing more.

use core::mem::offset_of;

use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d10_combat::FrameBlockers;

use super::afford::Blocks;
use super::checks;
use super::pay::Layout as PayLayout;
use super::{operand, split};
use crate::control::pay::ABANDON;
use crate::control::step::propose_one;
use crate::control::{
    Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, priority,
};
use crate::legal::{Sink, arg_of, class, class_of, code};

mod evasion_points;
mod landwalk;
pub(super) mod pairs;
mod send;

pub use pairs::evasion_allows;
use pairs::{
    Attackers, blockers, build_solver, can_block, can_block_unit, owed_min_blockers, pair_allowed,
};

/// The frame's stages (its header `pc`).
pub mod pc {
    /// Offer one more blocker for the current seat, or finish it (CR 509.1a-509.1c).
    pub const DECLARE: u16 = 0;
    /// Pop.
    pub const POP: u16 = 1;
    /// Lock the total cost to block for the current seat (CR 509.1d).
    pub const TOTAL: u16 = 2;
    /// Mana window for block costs (CR 509.1e).
    pub const MANA: u16 = 3;
    /// Pay locked block costs or roll back this seat's declaration (CR 509.1f).
    pub const PAY: u16 = 4;
    /// The declaration is complete: send the `BLOCKERS_DECLARED` batch, then pop.
    pub const SENT: u16 = 5;
    /// The player whose creatures another player chose as blockers pays the total cost, or doesn't (CR
    /// 509.1d, 118.3; ruling of 2014-11-24).
    pub const ASK: u16 = 6;
}

/// Bits of `FrameBlockers.flags`.
mod flag {
    /// The 509.1a undo mark in `mark` is currently open for the active defender.
    pub const MARKED: u8 = 1 << 0;
}

const H: usize = FrameHeader::SIZE;
const SEAT: usize = offset_of!(FrameBlockers, seat);
const FLAGS: usize = offset_of!(FrameBlockers, flags);
const DONE: usize = offset_of!(FrameBlockers, done);
const DECLARED: usize = offset_of!(FrameBlockers, declared);
const MARK: usize = offset_of!(FrameBlockers, mark);
/// The 8-byte locked block cost plan stored in `FrameBlockers.reserve`.
const PLAN: usize = offset_of!(FrameBlockers, reserve);

pub(super) const PAY_LAYOUT: PayLayout = PayLayout {
    seat: SEAT,
    flags: FLAGS,
    mark: MARK,
    plan: PLAN,
    marked_bit: flag::MARKED,
    pay_pc: pc::PAY,
    block: true,
};

/// Returns the open undo mark handle of the `DeclareBlockers` frame at
/// `base` and the frame's declaring (defending) seat, if a mark is open (CR 509.1a,
/// 800.4a; a concession rolls back only a leaver's, #433).
pub fn open_mark_handle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    base: usize,
) -> Option<(u32, u8)> {
    let fl = cx.read(base + FLAGS, 1) as u8;
    (fl & flag::MARKED != 0).then(|| {
        (
            cx.read(base + MARK, 4) as u32,
            cx.read(base + SEAT, 1) as u8,
        )
    })
}

/// The next defending seat after `done`, in APNAP order from the active seat.
fn next_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    done: u8,
) -> Option<u8> {
    // Engine point (CR 802.2): only one opponent is a defending player; the
    // seats after the first to declare never block.
    if done != 0 && gx_state::mutant::on("one-defending-player") {
        return None;
    }
    let def = super::defending(cx.g) & cx.live_mask() & !done;
    let a = crate::control::step::active(cx.g);
    let n = cx.seats();
    priority::apnap(a, def, n).next()
}

/// Pushes the frame at the first defending seat; with none, pushes nothing.
pub fn push<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let Some(seat) = next_seat(cx, 0) else {
        return Ok(());
    };
    let mut body = [0u8; FrameBlockers::SIZE - H];
    if let Some(b) = body.get_mut(SEAT - H) {
        *b = seat;
    }
    cx.push(FrameKind::DeclareBlockers, pc::DECLARE, &body)?;
    Ok(())
}

/// The frame's handler.
#[inline(never)]
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    match f.pc {
        pc::DECLARE => return run_declare(cx, f),
        pc::TOTAL => total_cost(cx, f)?,
        pc::MANA | pc::PAY => return super::pay::open(cx, f, PAY_LAYOUT),
        // Sets `POP` first, so a batch suspended in `Replace` never re-stages.
        pc::SENT => send::declared(cx, f)?,
        pc::ASK => {
            let seat = cx.read(f.at as usize + SEAT, 1) as u8;
            return Ok(Flow::Decide(Ask {
                seat,
                answerer: seat,
                kind: DecisionKind::Choose,
            }));
        }
        _ => cx.pop()?,
    }
    Ok(Flow::Continue)
}

/// The seat's blocks are paid for (CR 509.1f).
pub(super) fn paid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    finish_seat(cx, f)?;
    // CR 509.1g: now they are blocking creatures.
    super::pay::counts_anew(cx);
    Ok(())
}

fn run_declare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let here = cx.live_mask() & (1 << seat) != 0;
    let mut n = 0;
    if here {
        super::pull(cx)?;
        // The list is made once: `pose` takes it from `env.legal`.
        n = crate::legal::listed(cx, |cx, s| {
            if options(cx, f, s)? && s.count() != 0 {
                s.push(code(class::DONE, 0));
            }
            Ok(())
        })?;
    }
    if n != 0 {
        // CR 509.1a: always open the undo mark before this seat's first
        // declare-blockers decision (509.1a, 734.1).
        super::pay::ensure_mark(cx, f, PAY_LAYOUT)?;
        let ask = Ask {
            seat,
            answerer: chooser(cx, seat),
            kind: DecisionKind::DeclareBlockers,
        };
        crate::legal::keep_listed(cx.env.legal_tag, n);
        return Ok(Flow::Decide(ask));
    }
    if here {
        let active = checks::Active::collect(cx);
        if owed_min_blockers(cx, seat, &active).is_some() {
            return Err(StepError::OutOfRange);
        }
        // CR 509.1, 734.1: a declaration that nothing can make legal is taken back whole.
        if active.has_block_company()
            && cx.read(f.at as usize + DECLARED, 2) != 0
            && owes_blocks(cx, seat, &active)
        {
            return super::attack::give_up(cx, f, PAY_LAYOUT);
        }
    }
    if here && cx.env.derive.prog.has_combat_checks() {
        cx.set_pc(f.at, pc::TOTAL)?;
    } else {
        finish_seat(cx, f)?;
    }
    Ok(Flow::Continue)
}

/// Who chooses the blocks of `seat`'s creatures (CR 509.1a).
fn chooser<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> u8 {
    crate::control::player_rules::decides_blocks(cx, seat)
}

/// Whether a block of `seat`'s creatures that has a cost is offered no more: another player chooses, and
/// `seat` has refused to pay for the third time. The blocks without a cost still are.
#[cold]
pub(super) fn refused_out<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    !super::attack::counts_paid(cx) && chooser(cx, seat) != seat
}

/// CR 509.1d: locks the current defending seat's total block cost; with no
/// cost, closes any open mark and moves to the next seat.
fn total_cost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    super::pull(cx)?;
    let active = checks::Active::collect(cx);
    let total = checks::declared_block_cost(cx, &active, seat);
    if checks::is_zero(&total) {
        super::pay::close_if_marked(cx, f, PAY_LAYOUT)?;
        finish_seat(cx, f)
    } else {
        super::pay::store_plan(cx, f, PAY_LAYOUT, total)?;
        // Engine point (ruling of 2014-11-24): wrong, who chooses the blocks has them paid for.
        if chooser(cx, seat) != seat && !gx_state::mutant::on("block-cost-forced") {
            return cx.set_pc(f.at, pc::ASK);
        }
        super::pay::enter(cx, f.at, pc::MANA)
    }
}

/// The current seat is done: closes any open 509.1a mark, then moves to the
/// next defending seat or the declaration point.
fn finish_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    super::pay::close_if_marked(cx, f, PAY_LAYOUT)?;
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let done = cx.read(at + DONE, 1) as u8 | 1 << seat;
    cx.set(at + DONE, 1, done as u64)?;
    match next_seat(cx, done) {
        Some(s) => {
            cx.set(at + SEAT, 1, s as u64)?;
            cx.set(at + DECLARED, 2, 0)?;
            super::attack::forget_back(cx, at + FLAGS)?;
            cx.set_pc(f.at, pc::DECLARE)
        }
        None => cx.set_pc(f.at, pc::SENT),
    }
}

/// The legal list: `BLOCK` codes in blocker slot then attacker row order,
/// then `DONE`; at `pc::MANA`, the 509.1e mana window; at `pc::PAY`, which mana is spent (118.3a);
/// at `pc::ASK`, whether the cost is paid.
#[inline(never)]
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if matches!(f.pc, pc::MANA | pc::PAY) {
        return super::pay::window(cx, f, PAY_LAYOUT, sink);
    }
    if f.pc == pc::ASK {
        sink.push(code(class::DONE, 0));
        sink.push(code(class::DONE, ABANDON));
        return Ok(());
    }
    super::pull(cx)?;
    if options(cx, f, sink)? {
        sink.push(code(class::DONE, 0));
    }
    Ok(())
}

/// Caller pulled `chars`.
fn options<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<bool, StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    // The seat's possible blockers once, from the battlefield, not a slot
    // scan per blocker and row (F39).
    let active = checks::Active::collect_blocks(cx);
    let owed = owed_min_blockers(cx, seat, &active);
    let mine = blockers(cx, seat).with_extra(cx, &active);
    let mut blocks = Blocks::new(checks::declared_block_cost(cx, &active, seat));
    let solved = active
        .judges_blocks()
        .then(|| build_solver(cx, seat, &mine, &active));
    let req = solved.as_ref().map(|(p, m)| (p, *m));
    let owes_req = solved.as_ref().is_some_and(owes);
    // Built at the first blocker: a seat with none pays nothing.
    let mut att: Option<Attackers> = None;
    for slot in super::members(&mine.offered(), 0) {
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        let att = att.get_or_insert_with(|| Attackers::of(cx, seat, owed));
        for k in 0.. {
            let Some(&(row, ref a)) = att.get(k) else {
                break;
            };
            let row = usize::from(row);
            if can_block_unit(cx, &u, a, row, &mine, &active)
                && pair_allowed(cx, &u, row, &mine, &active, &mut blocks, req)?
                && super::solver::block_extendable(slot as u16, row as u32)
                && !sink.push(code(class::BLOCK, operand(slot as u16, row as u32)))
            {
                return Ok(false);
            }
        }
        for row in att.rest()..super::n_rows(cx.g) {
            if owed.is_some_and(|o| o != row) {
                continue;
            }
            if can_block(cx, &u, row, seat, &mine, &active)
                && pair_allowed(cx, &u, row, &mine, &active, &mut blocks, req)?
                && super::solver::block_extendable(slot as u16, row as u32)
                && !sink.push(code(class::BLOCK, operand(slot as u16, row as u32)))
            {
                return Ok(false);
            }
        }
    }
    Ok(owed.is_none() && !owes_req)
}

/// The answer: `BLOCK` writes one `DeclareBlocker` (observation deferred to the
/// closing batch at `pc::SENT`, CR 509.1i); `DONE` finishes the seat
/// (moving to cost payment when block costs exist); at `pc::MANA`, answers the
/// 509.1e mana window, and at `pc::PAY` which mana is spent.
#[inline(never)]
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if matches!(f.pc, pc::MANA | pc::PAY) {
        return super::pay::answer(cx, f, PAY_LAYOUT, action);
    }
    if f.pc == pc::ASK {
        return match (class_of(action), arg_of(action)) {
            (class::DONE, 0) => super::pay::enter(cx, f.at, pc::MANA),
            // The declaration is taken back, and new blocks are chosen (CR 734.1).
            (class::DONE, ABANDON) => super::attack::give_up(cx, f, PAY_LAYOUT).map(|_| ()),
            _ => Err(StepError::OutOfRange),
        };
    }
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    super::pull(cx)?;
    match class_of(action) {
        class::DONE => {
            let active = checks::Active::collect_blocks(cx);
            if owed_min_blockers(cx, seat, &active).is_some()
                || (active.judges_blocks() && owes_blocks(cx, seat, &active))
            {
                return Err(StepError::OutOfRange);
            }
            if cx.env.derive.prog.has_combat_checks() {
                cx.set_pc(f.at, pc::TOTAL)
            } else {
                finish_seat(cx, f)
            }
        }
        class::BLOCK => declare(cx, f, arg_of(action)),
        _ => Err(StepError::OutOfRange),
    }
}

/// Whether `seat` still owes a tax-free block requirement, or a blocker the company it needs
/// (CR 509.1b, 509.1c).
fn owes_blocks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    active: &checks::Active,
) -> bool {
    let mine = blockers(cx, seat).with_extra(cx, active);
    owes(&build_solver(cx, seat, &mine, active))
}

/// Whether the declaration `prob` holds still owes one of the `m` requirements, or some blocker the
/// company it needs (CR 509.1b, 509.1c).
#[inline]
fn owes((prob, m): &(super::solver::BlockProblem, i32)) -> bool {
    *m > 0 || !prob.stands()
}

fn declare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    arg: u32,
) -> Result<(), StepError> {
    let (slot, row) = split(arg);
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    super::pull(cx)?;
    let u = super::unit(cx, slot as usize).ok_or(StepError::OutOfRange)?;
    let active = checks::Active::collect_blocks(cx);
    let owed = owed_min_blockers(cx, seat, &active);
    let mine = blockers(cx, seat).with_extra(cx, &active);
    let mut blocks = Blocks::new(checks::declared_block_cost(cx, &active, seat));
    let solved = active
        .judges_blocks()
        .then(|| build_solver(cx, seat, &mine, &active));
    let req = solved.as_ref().map(|(p, m)| (p, *m));
    if !mine.offers(usize::from(u.obj.slot))
        || owed.is_some_and(|o| o != row as usize)
        || !can_block(cx, &u, row as usize, seat, &mine, &active)
        || !pair_allowed(cx, &u, row as usize, &mine, &active, &mut blocks, req)?
    {
        return Err(StepError::OutOfRange);
    }
    let c = super::row(cx.g, row as usize).ok_or(StepError::OutOfRange)?;
    let at = f.at as usize + DECLARED;
    let k = cx.read(at, 2);
    cx.set(at, 2, k.saturating_add(1))?;
    let ev = Event::new(K::DeclareBlocker, 0)
        .with_a(u.obj.to_u32())
        .with_b(c.obj);
    if per_blocker_mutant() {
        propose_one(cx, f.at, ev)?;
        cx.pull(gx_view::derive::ViewId::Chars)?;
        pend_flanking_pair(cx, u.obj.to_u32(), c.obj)?;
    } else {
        let b = cx.batch()?;
        let ev = Event { batch: b, ..ev };
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// Engine point (CR 509.1i, 509.2a, 509.3a): observe each declared blocker in
/// its own batch instead of holding block-trigger observation to the closing
/// batch.
#[inline]
pub(super) fn per_blocker_mutant() -> bool {
    gx_state::mutant::on("block-trigger-per-blocker")
}

/// CR 702.25a-b: the flanking triggers of the declared pair `blk`, `att`
/// (`trigger::keyword::flanking_blocked`). Caller pulled `chars`.
pub(super) fn pend_flanking_pair<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    blk: u32,
    att: u32,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    crate::trigger::keyword::flanking_blocked::<J, L, G>(cx.g, cx.d, cx.log, prog, (blk, att))
        .map_err(crate::trigger::step_error)
}

/// Sets remaining block capacity on `prob` when `active` grants extra blocks (CR 509.1a, 509.1c).
pub(super) fn set_solver_cap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prob: &mut super::solver::BlockProblem,
    i: usize,
    u: &super::Unit,
    active: &checks::Active,
) {
    if !active.has_block_extra() {
        return;
    }
    let already = u.status & gx_state::zone::status::BLOCKING != 0;
    let tot = 1usize.saturating_add(usize::from(active.extra_blocks(cx, u)));
    let used = if already {
        pairs::blocks_made(cx, u.obj.to_u32())
    } else {
        0
    };
    let cap = tot.saturating_sub(used).min(super::solver::MAX_SIDE) as u16;
    prob.set_blocker_cap(i, cap, already);
}

/// Adds legal edge `(i, j)` to `prob`, skipping pairs already declared by `b` (CR 509.1a, 509.1c).
pub(super) fn add_solver_edge<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prob: &mut super::solver::BlockProblem,
    (i, b): (usize, &super::Unit),
    (j, a): (usize, &super::Unit),
    mine: &pairs::Blockers,
    active: &checks::Active,
    blocks: &mut Option<Blocks>,
) {
    let dup = b.status & gx_state::zone::status::BLOCKING != 0
        && prob
            .attacker_row(j)
            .is_some_and(|r| pairs::blocks_pair(cx, b.obj.to_u32(), r));
    if !dup && pairs::pair_may_block(cx, a, b, mine, active) {
        let lure = active.lure_req(cx, a, b);
        let due = pairs::added_cost(cx, active, b, a);
        let free = due.free();
        let ok = free
            || (!refused_out(cx, mine.seat)
                && blocks.as_mut().is_none_or(|bl| {
                    super::afford::can_afford_block(cx, mine.seat, bl, (&[0; 8], &due.pips))
                        .unwrap_or(false)
                }));
        if ok {
            prob.set_edge(i, j, free, lure);
        }
    }
}
