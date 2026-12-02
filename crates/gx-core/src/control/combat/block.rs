//! `gx-core::control::combat::block`: the `DeclareBlockers` frame (CR 509.1).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md) "Flow"; D16.
//!
//! Each defending seat declares in APNAP order from the active seat (CR
//! 509.1, 101.4): the frame poses `BLOCK(slot, row)` for every untapped,
//! phased-in creature the seat controls that is not blocking yet, and every
//! live attacker attacking that seat or a planeswalker it controls (509.1a),
//! then `DONE`. Choosing one proposes one `DeclareBlocker` through `act`.
//! `DONE` passes to the next defending seat; after the last the frame pops.
//! A creature blocks at most one attacker (no "can block an additional
//! creature" check records yet, 509.1a). The pinned rules have no damage
//! assignment order (509 and 510 at the 2026-11-06 release), so blockers
//! declare nothing more.

use core::mem::offset_of;

use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d04_control_stack::FrameHeader;
use gx_state::store::d10_combat::FrameBlockers;
use gx_state::zone::status;

use super::checks::{self, Active};
use super::pay::Layout as PayLayout;
use super::solver::BlockProblem;
use super::{SlotSet, Unit, kw, operand, split, ty};
use crate::control::step::propose_one;
use crate::control::{
    Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError, priority,
};
use crate::legal::{Sink, arg_of, class, class_of, code};
use gx_prog::spell::Pips;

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

const PAY_LAYOUT: PayLayout = PayLayout {
    seat: SEAT,
    flags: FLAGS,
    mark: MARK,
    plan: PLAN,
    marked_bit: flag::MARKED,
    pay_pc: pc::PAY,
};

/// Returns the open undo mark handle of the `DeclareBlockers` frame at
/// `base`, if any (CR 509.1a, 800.4a).
pub fn open_mark_handle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    base: usize,
) -> Option<u32> {
    let fl = cx.read(base + FLAGS, 1) as u8;
    (fl & flag::MARKED != 0).then(|| cx.read(base + MARK, 4) as u32)
}

/// The next defending seat after `done`, in APNAP order from the active seat.
fn next_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    done: u8,
) -> Option<u8> {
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
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    match f.pc {
        pc::DECLARE => run_declare(cx, f),
        pc::TOTAL => {
            total_cost(cx, f)?;
            Ok(Flow::Continue)
        }
        pc::MANA => super::pay::open(cx, f, PAY_LAYOUT),
        pc::PAY => {
            if super::pay::pay_or_rollback(cx, f, PAY_LAYOUT)? {
                finish_seat(cx, f)?;
            }
            Ok(Flow::Continue)
        }
        _ => {
            cx.pop()?;
            Ok(Flow::Continue)
        }
    }
}

fn run_declare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    let here = cx.live_mask() & (1 << seat) != 0;
    let mut s = Sink::nth(0);
    if here {
        options(cx, f, &mut s);
    }
    if s.found().is_some_and(|c| class_of(c) == class::BLOCK) {
        // CR 509.1a: open the undo mark before this seat's first block
        // decision when a block cost is active so an unpayable cost rolls back.
        if cx.env.derive.prog.has_combat_checks() && checks::Active::collect(cx).has_block_costs() {
            super::pay::ensure_mark(cx, f, PAY_LAYOUT)?;
        }
        return Ok(Flow::Decide(Ask {
            seat,
            answerer: seat,
            kind: DecisionKind::DeclareBlockers,
        }));
    }
    // CR 702.111b: `options` always offers the second blocker a menace
    // attacker is owed; with none the seat must not finish with one block.
    if here && owed_menace(cx, seat).is_some() {
        return Err(StepError::OutOfRange);
    }
    let marked = cx.read(f.at as usize + FLAGS, 1) as u8 & flag::MARKED != 0;
    if here && (marked || cx.env.derive.prog.has_combat_checks()) {
        cx.set_pc(f.at, pc::TOTAL)?;
    } else {
        finish_seat(cx, f)?;
    }
    Ok(Flow::Continue)
}

/// CR 509.1d: locks the current defending seat's total block cost; with no
/// cost, closes any open mark and moves to the next seat.
fn total_cost<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    super::pull(cx);
    let active = checks::Active::collect(cx);
    let total = checks::declared_block_cost(cx, &active, seat);
    if checks::is_zero(&total) {
        super::pay::close_if_marked(cx, f, PAY_LAYOUT)?;
        finish_seat(cx, f)
    } else {
        super::pay::store_plan(cx, f, PAY_LAYOUT, total)?;
        cx.set_pc(f.at, pc::MANA)
    }
}

/// The current seat is done: on to the next defending seat, or pop.
fn finish_seat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let done = cx.read(at + DONE, 1) as u8 | 1 << seat;
    cx.set(at + DONE, 1, done as u64)?;
    match next_seat(cx, done) {
        Some(s) => {
            cx.set(at + SEAT, 1, s as u64)?;
            cx.set(at + DECLARED, 2, 0)?;
            cx.set_pc(f.at, pc::DECLARE)
        }
        None => cx.set_pc(f.at, pc::POP),
    }
}

/// The legal list: `BLOCK` codes in blocker slot then attacker row order,
/// then `DONE`; at `pc::MANA`, the 509.1e mana window.
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _kind: DecisionKind,
    sink: &mut Sink,
) {
    if f.pc == pc::MANA {
        super::pay::window(cx, f, PAY_LAYOUT, sink);
        return;
    }
    if options(cx, f, sink) {
        sink.push(code(class::DONE, 0));
    }
}

/// Defending seat's candidate blockers and controlled basic land types (bits
/// 0..=4; 0 when the program has no landwalk face) for one declaration check.
struct Blockers {
    seat: u8,
    slots: SlotSet,
    lands: u8,
}

/// Builds the CR 509.1c requirement solver problem and its current tax-free
/// maximum `M` for `seat`.
fn build_solver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mine: &Blockers,
    active: &Active,
) -> (BlockProblem, i32) {
    let mut prob = BlockProblem::empty();
    let mut b_units = [None; super::solver::MAX_SIDE];
    for slot in super::members(&mine.slots, 0) {
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        if !super::rule::may_block(cx, &u, seat) {
            continue;
        }
        if let Some(i) = prob.push_blocker(&u, active)
            && let Some(dst) = b_units.get_mut(i)
        {
            *dst = Some(u);
        }
    }
    let mut a_units = [None; super::solver::MAX_SIDE];
    for row in 0..super::n_rows(cx.g) {
        let Some(a) = attacker_unit(cx, row, seat) else {
            continue;
        };
        let counts = blocker_counts(cx, row);
        if let Some(j) = prob.push_attacker(row, &a, counts, active)
            && let Some(dst) = a_units.get_mut(j)
        {
            *dst = Some(a);
        }
    }
    for (i, bu) in b_units.iter().enumerate() {
        let Some(b) = bu else {
            break;
        };
        for (j, au) in a_units.iter().enumerate() {
            let Some(a) = au else {
                break;
            };
            if pair_may_block(cx, a, b, seat, mine.lands) {
                prob.set_edge(i, j, super::solver::pair_is_free(active, b, a));
            }
        }
    }
    let m = prob
        .max_reward(cx.env.nodes, cx.env.arcs, None, None)
        .unwrap_or(0);
    (prob, m)
}

/// Whether declaring `(u, row)` is affordable (including a second payable
/// blocker for an unblocked menace attacker, CR 509.1d, 702.111b) and meets
/// the CR 509.1c requirement maximum when `req` is `Some((prob, base_m))`.
fn pair_allowed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    row: usize,
    mine: &Blockers,
    active: &Active,
    base_cost: &Pips,
    req: Option<(&BlockProblem, i32)>,
) -> bool {
    if active.has_block_costs() {
        let Some(a) = attacker_unit(cx, row, mine.seat) else {
            return false;
        };
        let cost = active.block_cost(u, &a);
        if !checks::can_afford_block(cx, mine.seat, base_cost, &cost)
            || (a.any(kw::MENACE)
                && blockers_of(cx, row) == 0
                && !second_affordable(cx, &a, u, mine, active, base_cost, &cost))
        {
            return false;
        }
    }
    if let Some((prob, base_m)) = req
        && base_m > 0
    {
        let Some(bi) = prob.blocker_index(u.obj.slot) else {
            return false;
        };
        let Some(ai) = prob.attacker_index(row) else {
            return false;
        };
        if !prob.is_legal(bi, ai) || !prob.extendable(cx.env.nodes, cx.env.arcs, base_m, bi, ai) {
            return false;
        }
    }
    true
}

/// Another blocker in `mine` can block menace `a` on top of `base_cost + first` (509.1d, 702.111b).
#[cold]
fn second_affordable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    u: &Unit,
    mine: &Blockers,
    active: &Active,
    base_cost: &Pips,
    first: &Pips,
) -> bool {
    let mut after = *base_cost;
    checks::add_pips(&mut after, first);
    super::members(&mine.slots, 0).any(|slot| {
        slot != u.obj.slot as usize
            && super::unit(cx, slot).is_some_and(|b2| {
                pair_may_block(cx, a, &b2, mine.seat, mine.lands)
                    && checks::can_afford_block(cx, mine.seat, &after, &active.block_cost(&b2, a))
            })
    })
}

fn options<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> bool {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    super::pull(cx);
    // CR 702.111b: a menace attacker blocked by one creature of this seat
    // takes this seat's next block, and the seat cannot finish before it.
    let owed = owed_menace(cx, seat);
    // The seat's possible blockers once, from the battlefield, not a slot
    // scan per blocker and row (F39).
    let mine = blockers(cx, seat);
    let active = checks::Active::collect(cx);
    let base_cost = checks::declared_block_cost(cx, &active, seat);
    let solved = active
        .has_block_reqs()
        .then(|| build_solver(cx, seat, &mine, &active));
    let req = solved.as_ref().map(|(p, m)| (p, *m));
    let owes_req = solved.as_ref().is_some_and(|(_, m)| *m > 0);
    for slot in super::members(&mine.slots, 0) {
        let Some(u) = super::unit(cx, slot) else {
            continue;
        };
        for row in 0..super::n_rows(cx.g) {
            if owed.is_some_and(|o| o != row) {
                continue;
            }
            if can_block(cx, &u, row, seat, &mine)
                && pair_allowed(cx, &u, row, &mine, &active, &base_cost, req)
                && super::solver::block_extendable(slot as u16, row as u32)
                && !sink.push(code(class::BLOCK, operand(slot as u16, row as u32)))
            {
                return false;
            }
        }
    }
    owed.is_none() && !owes_req
}

/// Whether `b` alone may block attacker `a`: the one predicate for a first
/// blocker and for the second blocker a menace attacker needs, so the two
/// cannot drift apart and leave a seat owing a blocker it cannot name
/// (CR 509.1, 509.1b, 613.11, 702.14c, 702.111b).
fn pair_may_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    b: &Unit,
    seat: u8,
    lands: u8,
) -> bool {
    if !super::rule::may_block(cx, b, seat) || !super::rule::blockable(cx, a, b) {
        return false;
    }
    if !evasion_allows(a, b) {
        return false;
    }
    // 702.14c: `lands` is 0 when the program has no landwalk face or the
    // defending seat controls no basic land type (10 "Landwalk").
    !(a.any(kw::LANDWALK) && lands != 0 && landwalked(cx, a, lands))
}

/// Whether `u` may block attacker row `row` now: the row attacks `seat`,
/// the evasion rules allow the pair, and a menace attacker not yet blocked
/// has a second possible blocker (702.111b; block-cost affordability of
/// that second blocker is checked in `pair_allowed`, 509.1d).
fn can_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    row: usize,
    seat: u8,
    mine: &Blockers,
) -> bool {
    let Some(a) = attacker_unit(cx, row, seat) else {
        return false;
    };
    if !pair_may_block(cx, &a, u, seat, mine.lands) {
        return false;
    }
    if !a.any(kw::MENACE) || blockers_of(cx, row) > 0 {
        return true;
    }
    for slot in super::members(&mine.slots, 0) {
        if slot != u.obj.slot as usize
            && super::unit(cx, slot).is_some_and(|b| pair_may_block(cx, &a, &b, seat, mine.lands))
        {
            return true;
        }
    }
    false
}

/// The creatures on the battlefield that may block for `seat` now (CR 509.1a)
/// and, when the program has a landwalk face, the 5-bit mask of basic land
/// types `seat` controls (CR 702.14c), from one pass over the battlefield.
#[inline(never)]
fn blockers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Blockers {
    let field = super::field(cx);
    let mut slots = [0u32; super::super::activate::SLOT_WORDS];
    let (basic, want_mask) = basic_land_filter(cx.env.derive.prog);
    let mut lands = 0u8;
    for p in super::members(&field, 0) {
        if super::unit(cx, p).is_some_and(|u| blocker(&u, seat))
            && let Some(w) = slots.get_mut(p / 32)
        {
            *w |= 1 << (p % 32);
        }
        if lands != want_mask {
            lands |= land_mask(cx, p, seat, &basic);
        }
    }
    Blockers { seat, slots, lands }
}

/// The program's basic land subtype ids and mask of nonzero entries, or zeros
/// when the program has no landwalk face.
fn basic_land_filter(prog: &dyn gx_view::ce::part::Program) -> ([u16; 5], u8) {
    if !prog.has_landwalk() {
        return ([0; 5], 0);
    }
    let basic = prog.basic_land_subtypes();
    let mask = basic
        .iter()
        .enumerate()
        .fold(0u8, |m, (i, &id)| m | u8::from(id != 0) << i);
    (basic, mask)
}

/// Basic land type bits (0..=4) slot `p` contributes when `seat` controls it
/// as a land (CR 205.3, 613.1d, 702.14c).
fn land_mask<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    p: usize,
    seat: u8,
    basic: &[u16; 5],
) -> u8 {
    use gx_view::chars;
    use gx_view::derive::Buffer;
    const LAND: u16 = 1 << 8;
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    let Some(e) = chars::get(&v, p) else {
        return 0;
    };
    if e.controller() != seat || chars::types(&e) & LAND == 0 {
        return 0;
    }
    let mut mask = 0u8;
    for id in chars::subtypes(prog, &e) {
        if id != 0 {
            for (i, &bid) in basic.iter().enumerate() {
                if id == bid {
                    mask |= 1 << i;
                }
            }
        }
    }
    mask
}

/// Row `row`'s attacker when it is live and attacks `seat` or a permanent
/// `seat` controls.
fn attacker_unit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
    seat: u8,
) -> Option<Unit> {
    if !attacks(cx, row, seat) {
        return None;
    }
    let c = super::row(cx.g, row)?;
    let s = gx_state::store::resolve(
        cx.g.regions().slots,
        gx_state::store::ObjRef::from_u32(c.obj),
    )?;
    super::unit(cx, s as usize)
}

/// CR 702.14c: whether attacker `a` can't be blocked because the defending
/// player controls a land with a basic land type (`lands`, bits 0..=4) its
/// face has landwalk for (702.14a). Printed landwalk only: the face is the
/// one whose abilities the attacker has (`chars::ability_face`), and an
/// attacker that lost all abilities (613.1f) has none; `lands` is built once
/// per declaration from `chars` (205.3, 613.1d), so a type-changing effect
/// counts.
fn landwalked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    lands: u8,
) -> bool {
    use gx_view::chars::{self, ch_flag};
    use gx_view::derive::Buffer;
    if lands == 0 {
        return false;
    }
    let prog = cx.env.derive.prog;
    let si = usize::from(a.obj.slot);
    let Some(s) = cx.g.regions().slots.get(si).copied() else {
        return false;
    };
    let v = cx.d.view();
    let walks = chars::get(&v, si)
        .filter(|e| e.flags & ch_flag::LOST_ALL == 0)
        .and_then(|_| chars::ability_face(prog, chars::copies(v.ce_orders), &s, v.chars, si))
        .map_or(0, |(card, face)| prog.face(card, face).landwalk);
    walks & lands != 0
}

/// CR 509.1b and the evasion keywords: whether `b` may block `a`.
pub fn evasion_allows(a: &Unit, b: &Unit) -> bool {
    const ARTIFACT: u16 = 1;
    const BLACK: u8 = 1 << 2;
    // 702.9b flying, 702.17b reach; 702.31b horsemanship.
    let flying = !a.any(kw::FLYING) || b.any(kw::FLYING | kw::REACH);
    let horse = !a.any(kw::HORSEMANSHIP) || b.any(kw::HORSEMANSHIP);
    // 702.28b: shadow blocks and is blocked only by shadow.
    let shadow = a.any(kw::SHADOW) == b.any(kw::SHADOW);
    // 702.36b fear: artifact creatures and black creatures only.
    let fear = !a.any(kw::FEAR) || b.types & ARTIFACT != 0 || b.colours & BLACK != 0;
    // 702.13b intimidate: artifact creatures and creatures sharing a colour.
    let intim =
        !a.any(kw::INTIMIDATE) || b.types & ARTIFACT != 0 || b.colours & a.colours & 0x1f != 0;
    // 702.118b skulk: no creature with greater power.
    let skulk = !a.any(kw::SKULK) || b.power <= a.power;
    // 702.16f, 702.16j: not by a creature with a colour it has protection from,
    // or any creature when it has protection from everything.
    let prot = a.protection & gx_view::chars::PROTECTION_EVERYTHING == 0
        && a.protection & b.colours & 0x1f == 0;
    flying && horse && shadow && fear && intim && skulk && prot
}

/// Live blockers of attacker row `row`: `(total, declared)`.
fn blocker_counts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
) -> (usize, usize) {
    let (mut total, mut declared) = (0, 0);
    for p in 0..super::n_pairs(cx.g) {
        let Some(pr) = super::pair(cx.g, p) else {
            continue;
        };
        if pr.attacker as usize == row
            && let Some(b) = super::row(cx.g, pr.blocker as usize)
                .filter(|b| super::is(cx.g, b, combat_role::BLOCKER))
        {
            total += 1;
            if b.flags & combat_flag::ENTERED == 0 {
                declared += 1;
            }
        }
    }
    (total, declared)
}

/// Live blockers of attacker row `row`.
fn blockers_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
) -> usize {
    blocker_counts(cx, row).0
}

/// A menace attacker attacking `seat` with exactly one blocker, declared
/// rather than entered (CR 702.111b, 509.4b).
fn owed_menace<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Option<usize> {
    (0..super::n_rows(cx.g)).find(|&row| {
        attacker_unit(cx, row, seat).is_some_and(|a| a.any(kw::MENACE))
            && blocker_counts(cx, row) == (1, 1)
    })
}

/// CR 509.1a: an untapped creature `seat` controls, not in combat yet.
fn blocker(u: &Unit, seat: u8) -> bool {
    u.controller == seat
        && u.types & ty::CREATURE != 0
        && u.status & (status::TAPPED | status::ATTACKING | status::BLOCKING) == 0
}

/// Whether row `row` is a live attacker attacking `seat` or a permanent it
/// controls.
fn attacks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    row: usize,
    seat: u8,
) -> bool {
    let Some(c) = super::row(cx.g, row) else {
        return false;
    };
    let n = cx.seats();
    super::is(cx.g, &c, combat_role::ATTACKER) && super::target_seat(cx, n, c.target) == Some(seat)
}

/// The answer: `BLOCK` proposes one `DeclareBlocker`; `DONE` finishes the seat
/// (moving to cost payment when block costs exist); at `pc::MANA`, answers the
/// 509.1e mana window.
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if f.pc == pc::MANA {
        return super::pay::answer(cx, f, PAY_LAYOUT, action);
    }
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    super::pull(cx);
    match class_of(action) {
        class::DONE if owed_menace(cx, seat).is_some() || owes_blocks(cx, seat) => {
            Err(StepError::OutOfRange)
        }
        class::DONE => {
            let marked = cx.read(f.at as usize + FLAGS, 1) as u8 & flag::MARKED != 0;
            if marked || cx.env.derive.prog.has_combat_checks() {
                cx.set_pc(f.at, pc::TOTAL)
            } else {
                finish_seat(cx, f)
            }
        }
        class::BLOCK => declare(cx, f, arg_of(action)),
        _ => Err(StepError::OutOfRange),
    }
}

/// Whether `seat` still owes a tax-free block requirement (CR 509.1c).
fn owes_blocks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    let active = checks::Active::collect(cx);
    if !active.has_block_reqs() {
        return false;
    }
    let mine = blockers(cx, seat);
    build_solver(cx, seat, &mine, &active).1 > 0
}

fn declare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    arg: u32,
) -> Result<(), StepError> {
    let (slot, row) = split(arg);
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    super::pull(cx);
    let u = super::unit(cx, slot as usize).ok_or(StepError::OutOfRange)?;
    let owed = owed_menace(cx, seat);
    let mine = blockers(cx, seat);
    let active = checks::Active::collect(cx);
    let base_cost = checks::declared_block_cost(cx, &active, seat);
    let solved = active
        .has_block_reqs()
        .then(|| build_solver(cx, seat, &mine, &active));
    let req = solved.as_ref().map(|(p, m)| (p, *m));
    if !blocker(&u, seat)
        || owed.is_some_and(|o| o != row as usize)
        || !can_block(cx, &u, row as usize, seat, &mine)
        || !pair_allowed(cx, &u, row as usize, &mine, &active, &base_cost, req)
    {
        return Err(StepError::OutOfRange);
    }
    let c = super::row(cx.g, row as usize).ok_or(StepError::OutOfRange)?;
    let at = f.at as usize + DECLARED;
    let k = cx.read(at, 2);
    cx.set(at, 2, k.saturating_add(1))?;
    let flanking_ctl = (!u.any(kw::FLANKING))
        .then(|| super::unit(cx, gx_state::store::ObjRef::from_u32(c.obj).slot as usize))
        .flatten()
        .filter(|a| a.any(kw::FLANKING))
        .map(|a| a.controller);
    let ev = Event::new(K::DeclareBlocker, 0)
        .with_a(u.obj.to_u32())
        .with_b(c.obj);
    propose_one(cx, f.at, ev)?;
    // CR 702.25a: flanking triggers when blocked by a creature without flanking.
    if let Some(ctl) = flanking_ctl {
        crate::trigger::keyword::pend_flanking::<J, L, G>(cx.g, cx.d, cx.log, ctl, u.obj.to_u32())
            .map_err(crate::trigger::step_error)?;
    }
    Ok(())
}
