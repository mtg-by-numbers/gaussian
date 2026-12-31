//! `gx-core::control::activate::potential::branch`: cold guaranteed-minimum
//! mana yield analyzer for branched conditional mana abilities (CR 605.3a,
//! 601.2g, 106.1).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Ordinary mana abilities have no control flow and never enter this
//! module. For an ability whose ops contain `JUMP`, `JUMP_IF`, `JUMP_IF_NOT`
//! or a loop op ([`is_flow_op`]; a loop guarantees nothing of what it adds, and one that adds nothing
//! takes nothing from what stands beside it, [`silent`]).
//! A `mana::CHOSEN` word in a branch resolves to `chosen`, the colour the
//! source chose (CR 607.2), for the same reason the linear scan does.
//!
//! [`branched_guaranteed`] recognizes the forward `if / else`
//! layout emitted by `gx-compile::routine::flow` and sums unconditional
//! prefix/suffix `ADD_MANA` ops together with the per-key minimum of both
//! branches; any backward, out-of-bounds, nested, or unrecognised control flow
//! conservatively returns empty cells so potential mana never over-approximates.
//! When [`cond::taken_arm`] proves the branch's own predicate from `chars`, the
//! arm the board takes is summed instead of the minimum (CR 605.3a, 601.2g).

mod cond;
mod own_tap;

use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::each::{self, Each};
use super::{chosen_ty, others_mana, yield_chosen, yield_raw};
use crate::control::activate::{Ctx, GameStore, SLOT_WORDS};
use crate::mana;

/// Whether `op` is a control-flow jump (`JUMP`, `JUMP_IF`, `JUMP_IF_NOT`).
#[inline]
const fn is_branch_op(op: &Op) -> bool {
    op.is(Opcode::Jump) || op.is(Opcode::JumpIf) || op.is(Opcode::JumpIfNot)
}

/// Whether `op` is control flow for the potential scan: a jump or a loop
/// op (`FOR_EACH_OBJ`, `FOR_EACH_SEAT`, `FOR_EACH_IN`, `NEXT`). A loop may run
/// zero times, so its `ADD_MANA` is not guaranteed (CR 605.3a).
#[inline]
pub(super) const fn is_flow_op(op: &Op) -> bool {
    is_branch_op(op)
        || op.is(Opcode::ForEachObj)
        || op.is(Opcode::ForEachSeat)
        || op.is(Opcode::ForEachIn)
        || op.is(Opcode::Next)
}

/// Whether control flow in `ops` ([`is_flow_op`]) can change what it adds: a jump, or a loop that is
/// not [`silent`].
#[inline]
pub(super) fn has_branch(ops: &[Op]) -> bool {
    ops.iter().any(is_flow_op) && branches(ops)
}

/// [`has_branch`] for `ops` with control flow.
#[cold]
#[inline(never)]
fn branches(ops: &[Op]) -> bool {
    let mut pc = 0;
    while let Some(op) = ops.get(pc) {
        pc = match silent(ops, pc) {
            Some(end) => end,
            None if is_flow_op(op) => return true,
            None => pc + 1,
        };
    }
    false
}

/// The index just past the loop headed at `head`, if it adds no mana for the controller and always runs to its end,
/// however often: "each opponent gains 1 life", or a count of others of a kind. What the ability
/// adds before and after it is the same as without it (CR 605.3b, 608.2c).
fn silent(ops: &[Op], head: usize) -> Option<usize> {
    let h = ops
        .get(head)
        .filter(|o| is_flow_op(o) && !is_branch_op(o))?;
    // Engine point (wrong): with any loop an ability adds nothing.
    if gx_state::mutant::on("potential-loop-hides-the-mana") {
        return None;
    }
    let imm = |op: &Op, at: usize| match Instr::decode(*op).ok()?.args.get(at)? {
        Arg::Imm(pc) => Some(usize::from(*pc)),
        _ => None,
    };
    if h.is(Opcode::Next) {
        return None;
    }
    if let Some(end) = others_mana(ops, head) {
        return Some(end);
    }
    let end = imm(h, 2)?;
    let (last, body) = ops.get(head + 1..end)?.split_last()?;
    let stays = |op: &Op| {
        let at = usize::from(!op.is(Opcode::Jump));
        !is_branch_op(op) || imm(op, at).is_some_and(|pc| (head..=end).contains(&pc))
    };
    let leaves = |op: &Op| {
        [Opcode::AddMana, Opcode::Ret, Opcode::Return]
            .iter()
            .any(|&o| op.is(o))
    };
    let whole = last.is(Opcode::Next) && imm(last, 0) == Some(head);
    (whole && body.iter().all(|op| !leaves(op) && stays(op))).then_some(end)
}

/// The first jump of `ops` that is not inside a [`silent`] loop.
fn first_jump(ops: &[Op]) -> Option<usize> {
    let mut pc = 0;
    while let Some(op) = ops.get(pc) {
        if is_branch_op(op) {
            return Some(pc);
        }
        pc = silent(ops, pc).unwrap_or(pc + 1);
    }
    None
}

/// Adds `n` units of `key` to `cells` (same cell rule as [`mana::merge`], for
/// `u16` counts produced by branch analysis).
fn merge_units(cells: &mut [u32; unit::CELLS], key: u16, n: u16) {
    if n == 0 || unit::ty(key) == unit::NO_TYPE {
        return;
    }
    let at = cells
        .iter()
        .position(|&c| unit::count(c) > 0 && unit::key_of(c) == key)
        .or_else(|| cells.iter().position(|&c| unit::count(c) == 0));
    if let Some(c) = at.and_then(|i| cells.get_mut(i)) {
        let total = u32::from(unit::count(*c))
            .saturating_add(u32::from(n))
            .min(0xffff);
        *c = u32::from(key) | total << 16;
    }
}

/// Subtracts `n` units of `key` from `cells`, returning `false` if absent or
/// short.
pub(super) fn unmerge_units(cells: &mut [u32; unit::CELLS], key: u16, n: u16) -> bool {
    if n == 0 || unit::ty(key) == unit::NO_TYPE {
        return true;
    }
    let Some(c) = cells
        .iter_mut()
        .find(|c| unit::count(**c) > 0 && unit::key_of(**c) == key)
    else {
        return false;
    };
    let cur = unit::count(*c);
    if cur < n {
        return false;
    }
    let rem = cur - n;
    *c = if rem == 0 {
        0
    } else {
        u32::from(key) | u32::from(rem) << 16
    };
    true
}

/// Sums constant `ADD_MANA` yields across a linear slice with no nested jumps
/// or loops. When `allow_ret` is `true` (suffix), stops at `RET`/`RETURN`;
/// otherwise an early return rejects the slice so the suffix is never
/// over-approximated.
fn sum_linear(
    ops: &[Op],
    consts: &[u32],
    src: (u16, bool),
    allow_ret: bool,
) -> Option<[u32; unit::CELLS]> {
    let mut out = [0u32; unit::CELLS];
    let mut pc = 0;
    while let Some(&op) = ops.get(pc) {
        pc += 1;
        // A loop that adds no mana (a count that feeds a predicate, life for each opponent) runs to
        // its end whatever the board holds.
        if let Some(end) = silent(ops, pc - 1) {
            pc = end;
            continue;
        }
        if op.is(Opcode::Ret) || op.is(Opcode::Return) {
            if allow_ret {
                break;
            }
            return None;
        }
        if is_flow_op(&op) {
            return None;
        }
        if let Some(w) = yield_chosen(op, consts, src) {
            mana::merge(&mut out, w);
        }
    }
    Some(out)
}

/// The word the `ADD_MANA` at `at` adds when its amount is counted from the
/// board ([`cond::counted_word`]): what autopay sizes a counted source by.
pub(crate) fn counted_yield<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    seat: u8,
    me: Option<u16>,
    at: usize,
) -> Option<u32> {
    cond::counted_word(cx, ops, consts, (seat, me, None, false), at)
}

/// [`counted_yield`] for the ability `ab` of the object in `slot`, with the objects `gone` in no count.
pub(in crate::control::activate) fn counted_without<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    (seat, slot): (u8, u16),
    gone: &[u32; SLOT_WORDS],
    at: usize,
) -> Option<u32> {
    let who = (seat, Some(slot), Some(gone), ab.tap);
    cond::counted_word(cx, ab.effect.ops, ab.effect.consts, who, at)
}

/// The type of the mana the `ADD_MANA` at `at` of `ab` makes when its amount is
/// counted from the board and is not none (CR 106.4, 106.12a): what a "tapped
/// for mana" trigger hears of it. `None` in an ability with a jump, whose arm
/// may not run.
#[cold]
#[inline(never)]
pub(super) fn counted_type<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    seat: u8,
    slot: u16,
    at: usize,
) -> Option<u8> {
    let ops = ab.effect.ops;
    if first_jump(ops).is_some() || gx_state::mutant::on("counted-tap-heard-by-none") {
        return None;
    }
    let w = cond::counted_word(
        cx,
        ops,
        ab.effect.consts,
        (seat, Some(slot), None, ab.tap),
        at,
    )?;
    let some = (w >> 16) & 0xff != 0 || gx_state::mutant::on("counted-tap-of-none-heard");
    some.then(|| unit::ty(unit::key_of(w)))
}

/// Whether paying `ab` (tapping sources or changing counters on its source)
/// cannot change what its board count reads (CR 605.3b, 608.2h).
pub(super) fn steady_count(ab: &Ability<'_>) -> bool {
    cond::steady_count(ab)
}

/// The index just past the pure fold loop headed at `head` (a greatest or a
/// total over a set, [`cond::fold_end`]): autopay steps over it.
pub(crate) fn fold_end(ops: &[Op], head: usize) -> Option<usize> {
    cond::fold_end(ops, head)
}

/// The index just past the loop headed at `head` that counts all objects of a filter but the source
/// ([`cond::others_at`]).
pub(in crate::control::activate) fn others_end(ops: &[Op], head: usize) -> Option<usize> {
    cond::others_end(ops, head)
}

/// Merges into `cells` each `ADD_MANA` of `ab` whose amount is counted from
/// the board ([`cond::counted_word`]): the units the ability adds if it
/// resolves now (CR 106.4, 605.3b), a count of none adding none (CR 106.5).
/// Only an unbranched ability reaches it ([`super::merge_all`]).
#[cold]
#[inline(never)]
pub(super) fn merge_counted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cells: &mut [u32; unit::CELLS],
    ab: &Ability<'_>,
    seat: u8,
    me: Option<u16>,
    snow: bool,
) {
    let ops = ab.effect.ops;
    for pc in 0..ops.len() {
        let who = (seat, me, None, ab.tap);
        let Some(mut w) = cond::counted_word(cx, ops, ab.effect.consts, who, pc) else {
            continue;
        };
        if gx_state::mutant::on("potential-counted-adds-one") && (w >> 16) & 0xff > 1 {
            w = w & 0xffff | 1 << 16;
        }
        if usize::from(unit::ty(unit::key_of(w))) < unit::TYPES {
            mana::merge(cells, mana::with_snow(w, snow));
        }
    }
}

/// Locates the `then` and `else` arms of the forward `if / else` whose
/// conditional jump at `jump_pc` targets `then_pc`: the `else` arm is
/// `[jump_pc + 1, then_pc - 1)`, whose last op is the `JUMP #end` over it, and
/// the `then` arm is `[then_pc, end)`.
fn branch_join(ops: &[Op], jump_pc: usize, then_pc: usize) -> Option<(usize, usize, usize)> {
    if then_pc <= jump_pc + 1 {
        return None;
    }
    let last = *ops.get(then_pc - 1)?;
    if !last.is(Opcode::Jump) {
        return None;
    }
    let ins = Instr::decode(last).ok()?;
    let Arg::Imm(pc) = ins.args.first().copied()? else {
        return None;
    };
    let end_pc = usize::from(pc);
    if end_pc < then_pc || end_pc > ops.len() {
        return None;
    }
    Some((jump_pc + 1, then_pc, end_pc))
}

/// Merges `min(a[key], b[key])` for every mana key present in both `a` and `b`.
fn intersect_into(base: &mut [u32; unit::CELLS], a: &[u32; unit::CELLS], b: &[u32; unit::CELLS]) {
    for &ca in a {
        let na = unit::count(ca);
        if na == 0 {
            continue;
        }
        let key = unit::key_of(ca);
        if let Some(&cb) = b
            .iter()
            .find(|&&c| unit::count(c) > 0 && unit::key_of(c) == key)
        {
            merge_units(base, key, na.min(unit::count(cb)));
        }
    }
}

/// Analyzes a single forward `if / else` starting at `jump_pc`, returning
/// `None` for any unsupported, nested, backward or out-of-bounds control flow.
/// With `prove`, the arm the predicate [`cond::taken_arm`] establishes for it is
/// the only one summed (CR 605.3a, 601.2g); without it, the per-key minimum of
/// both arms.
fn analyze_if_else<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    src: (u16, bool),
    jump_pc: usize,
    prove: Option<cond::Who<'_>>,
) -> Option<[u32; unit::CELLS]> {
    let ops = ab.effect.ops;
    let consts = ab.effect.consts;
    // CR 605.3b, 608.2c: all of it is added before the first jump, so no way through what follows changes it: a land
    // that is sacrificed once its counters are gone.
    let (first, rest) = (ops.get(..jump_pc)?, ops.get(jump_pc..)?);
    if rest.iter().all(|op| !op.is(Opcode::AddMana)) {
        return sum_linear(first, consts, src, false);
    }
    let ins = Instr::decode(*ops.get(jump_pc)?).ok()?;
    let then_pc = match (ins.op, ins.args.get(1)) {
        (Opcode::JumpIf, Some(Arg::Imm(pc))) => usize::from(*pc),
        _ => return None,
    };
    if then_pc <= jump_pc || then_pc > ops.len() {
        return None;
    }
    let (else_pc, then_pc, end_pc) = branch_join(ops, jump_pc, then_pc)?;
    let mut base = sum_linear(ops.get(..jump_pc)?, consts, src, false)?;
    let a = sum_linear(ops.get(else_pc..then_pc - 1)?, consts, src, false)?;
    let b = sum_linear(ops.get(then_pc..end_pc)?, consts, src, false)?;
    let tail = sum_linear(ops.get(end_pc..)?, consts, src, true)?;
    for c in tail {
        merge_units(&mut base, unit::key_of(c), unit::count(c));
    }
    // CR 605.3a, 601.2g: an arm the predicate proves is the only one that
    // runs, so its yield is guaranteed; only an unprovable predicate keeps the
    // per-key minimum of both arms.
    if let Some(taken) = prove.and_then(|w| cond::taken_arm(cx, ops, consts, w, jump_pc)) {
        let (first, end) = if taken {
            (then_pc, end_pc)
        } else {
            (else_pc, then_pc - 1)
        };
        let arm = sum_linear(ops.get(first..end)?, consts, src, false)?;
        for c in arm {
            merge_units(&mut base, unit::key_of(c), unit::count(c));
        }
        return Some(base);
    }
    intersect_into(&mut base, &a, &b);
    Some(base)
}

/// Guaranteed minimum mana yield of a branched ability (CR 605.3a, 601.2g).
///
/// For a single forward `if / else`, sums the unconditional prefix and suffix
/// plus the yield of the arm the predicate [`cond::taken_arm`] proves, or the
/// per-key minimum of both branches when it cannot be proved. Any backward,
/// out-of-bounds, nested, or unrecognised branch conservatively returns empty
/// cells.
#[cold]
#[inline(never)]
pub(super) fn branched_guaranteed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    seat: u8,
    src: (u16, bool),
) -> ([u32; unit::CELLS], bool) {
    let Some(jump_pc) = first_jump(ab.effect.ops) else {
        return ([0; unit::CELLS], false);
    };
    (
        analyze_if_else(cx, ab, src, jump_pc, Some((seat, None, None, ab.tap)))
            .unwrap_or([0; unit::CELLS]),
        true,
    )
}

/// The per-key minimum of both arms, for a model that cannot hold the proved
/// yield: one unit of one type only ([`super::alts`]). Never more than either
/// arm, so it is still guaranteed (CR 605.3a).
#[cold]
#[inline(never)]
fn branched_min<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    src: (u16, bool),
) -> [u32; unit::CELLS] {
    let Some(jump_pc) = first_jump(ab.effect.ops) else {
        return [0; unit::CELLS];
    };
    analyze_if_else(cx, ab, src, jump_pc, None).unwrap_or([0; unit::CELLS])
}

/// The least `ab` adds whatever the condition of its one `if / else` is when it resolves, where it
/// does nothing else (CR 605.3b, 608.2c): the prefix, the suffix and what both arms add. With
/// `surely`, a condition that no payment can end, the arm for it where it holds for `surely`.
#[cold]
pub(in crate::control::activate) fn least_branched<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    src: (u16, bool),
    surely: Option<(u8, u16, &[u32; SLOT_WORDS])>,
) -> [u32; unit::CELLS] {
    let (ops, consts) = (ab.effect.ops, ab.effect.consts);
    let plain = |op: &Op| cond::pure(op) || is_branch_op(op) || op.is(Opcode::Ret);
    let jump = first_jump(ops);
    let Some(at) = jump.filter(|_| ops.iter().all(plain)) else {
        return [0; unit::CELLS];
    };
    let surely = surely.map(|(seat, slot, gone)| (seat, Some(slot), Some(gone), ab.tap));
    let holds = surely.filter(|&w| cond::taken_arm(cx, ops, consts, w, at) == Some(true));
    analyze_if_else(cx, ab, src, at, holds).unwrap_or([0; unit::CELLS])
}

/// The mana `ab` of the object in `slot` adds for `seat` if it resolves now, along the one way that
/// the board takes through its jumps (CR 605.3b, 608.2c); `other` says of each op there that adds
/// none, and is no jump, which op comes after it: past the end of a loop that it has read whole.
/// `None` for one that may not be there, for a jump or an amount that the board does not tell, and for
/// a jump back.
#[cold]
#[inline(never)]
pub(in crate::control::activate) fn resolved<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    mut other: impl FnMut(usize, Op) -> Option<usize>,
) -> Option<[u32; unit::CELLS]> {
    let (ops, consts) = (ab.effect.ops, ab.effect.consts);
    let snow = mana::slot_is_snow(&*cx.d, slot);
    let (src, who) = (
        (chosen_ty(cx, slot), snow),
        (seat, Some(slot), None, ab.tap),
    );
    let target = |op: Op, at: usize| match Instr::decode(op).ok()?.args.get(at)? {
        Arg::Imm(pc) => Some(usize::from(*pc)),
        _ => None,
    };
    let (mut out, mut pc) = ([0; unit::CELLS], 0);
    while let Some(&op) = ops.get(pc).filter(|o| !o.is(Opcode::Ret)) {
        let next = if op.is(Opcode::JumpIf) {
            let to = target(op, 1)?;
            if cond::taken_arm(cx, ops, consts, who, pc)? {
                to
            } else {
                pc + 1
            }
        } else if op.is(Opcode::Jump) {
            target(op, 0)?
        } else if op.is(Opcode::AddMana) {
            if yield_raw(op, consts).is_none() {
                let w = cond::counted_word(cx, ops, consts, who, pc)?;
                if usize::from(unit::ty(unit::key_of(w))) >= unit::TYPES {
                    return None;
                }
                mana::merge(&mut out, mana::with_snow(w, snow));
            } else if let Some(w) = yield_chosen(op, consts, src) {
                mana::merge(&mut out, w);
            }
            pc + 1
        } else {
            other(pc, op)?
        };
        if next <= pc {
            return None;
        }
        pc = next;
    }
    Some(out)
}

/// The units that `ab` of the object in `slot` adds for `seat` if it resolves now, each of any type of a mask, where
/// it asks for them one after the other ([`each::counted`]; CR 106.1, 605.3b).
#[cold]
#[inline(never)]
pub(in crate::control::activate) fn picked<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
    ab: &Ability<'_>,
) -> Option<Each> {
    let c = each::counted(ab, mana::slot_is_snow(&*cx.d, at.1))?;
    let n = cond::held(cx, at, ab, (c.left, c.head))?;
    // Engine point (wrong): one unit, whatever the count.
    let one = gx_state::mutant::on("mana-picks-count-one") && n > 1;
    let n = if one { 1 } else { u8::try_from(n).ok()? };
    Some(Each { n, ..c.unit })
}

/// Cold path for [`super::merge_all`] on branched abilities.
#[cold]
#[inline(never)]
pub(super) fn merge_branched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cells: &mut [u32; unit::CELLS],
    ab: &Ability<'_>,
    seat: u8,
    src: (u16, bool),
) {
    let (guaranteed, _) = branched_guaranteed(cx, ab, seat, src);
    for c in guaranteed {
        merge_units(cells, unit::key_of(c), unit::count(c));
    }
}

/// Cold path for [`super::unmerge_all`] on branched abilities.
#[cold]
#[inline(never)]
pub(super) fn unmerge_branched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cells: &mut [u32; unit::CELLS],
    ab: &Ability<'_>,
    seat: u8,
    src: (u16, bool),
) -> bool {
    let (guaranteed, _) = branched_guaranteed(cx, ab, seat, src);
    let mut next = *cells;
    for c in guaranteed {
        if !unmerge_units(&mut next, unit::key_of(c), unit::count(c)) {
            return false;
        }
    }
    *cells = next;
    true
}

/// Cold path for [`super::one_unit`] on branched abilities.
///
/// `Alts` can hold one unit of one type per ability and no more, so a proved
/// arm worth two units falls back to the per-key minimum, which is still
/// guaranteed and keeps the ability's colour (CR 605.3a).
#[cold]
#[inline(never)]
pub(super) fn one_unit_branched<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    seat: u8,
    src: (u16, bool),
) -> Option<u16> {
    let (guaranteed, _) = branched_guaranteed(cx, ab, seat, src);
    single_unit(&guaranteed).or_else(|| single_unit(&branched_min(cx, ab, src)))
}

/// The one `(key, amount)` a branched ability guarantees, when its proved arm
/// adds one constant amount of one typed mana: the same shape an unbranched
/// `ADD_MANA` word gives [`super::alts::Alts`], so a proved arm worth two
/// units is carried at its amount, not the per-key minimum (CR 605.3a, 601.2g).
#[cold]
#[inline(never)]
pub(super) fn branched_const<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ab: &Ability<'_>,
    seat: u8,
    src: (u16, bool),
) -> Option<(u16, u8)> {
    let (cells, _) = branched_guaranteed(cx, ab, seat, src);
    let mut out = None;
    for &c in &cells {
        let n = unit::count(c);
        if n == 0 {
            continue;
        }
        let k = unit::key_of(c);
        if out.is_some() || usize::from(unit::ty(k)) >= unit::TYPES {
            return None;
        }
        out = Some((k, u8::try_from(n).ok()?));
    }
    out
}

/// The one unit `cells` guarantees, when it holds exactly one unit of one type.
fn single_unit(cells: &[u32; unit::CELLS]) -> Option<u16> {
    let mut out = None;
    for &c in cells {
        let n = unit::count(c);
        if n == 0 {
            continue;
        }
        let k = unit::key_of(c);
        if out.is_some() || n != 1 || usize::from(unit::ty(k)) >= unit::TYPES {
            return None;
        }
        out = Some(k);
    }
    out
}
