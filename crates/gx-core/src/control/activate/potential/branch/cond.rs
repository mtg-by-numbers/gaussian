//! `gx-core::control::activate::potential::branch::cond`: the predicate proof
//! that picks one arm of a conditional mana ability (CR 605.3a, 601.2g,
//! 106.1).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! `gx-compile` lowers `if (cond) { ... } else { ... }` as the ops that
//! compute `cond` (`COUNT`, a compare, `MIN`, `MAX`) immediately followed by
//! `JUMP_IF r, #then` on the register they leave 1 or 0 in, the `else` arm, and
//! a `JUMP #end` over it (`gx-compile::routine::flow`). [`taken_arm`] walks
//! back from that jump over the ops that compute the tested register and
//! evaluates them when every one of them is a reader of the board the scan
//! already has: `COUNT` of a filter over the layer walk's `chars` entries, a sum over them (devotion
//! too, CR 700.5), the life of the controller, and register arithmetic. The caller then sums the arm the board takes instead
//! of the per-key minimum of both.
//!
//! The walk is sound because the caller has already proved the ability is one
//! forward `if / else` with no other control flow: `branch::sum_linear`
//! refuses a prefix, an arm or a tail that holds a jump or a loop, so no op
//! outside the jump at `jump_pc` can enter the range the walk reads, and the
//! nearest preceding write of a register is the one that reaches the jump.
//!
//! Anything else refuses and the caller keeps its minimum: a predicate over a
//! register the routine loads from the context (`ctx.x`, a target, a kicker
//! count), a `TEST` of a filter on one object, a filter whose atoms read the
//! ability rather than the candidate (its host, its
//! defending player), and a `COUNT` whose filter would need a resolving frame's context
//! (an event group). Never a `then` arm without a proof.

use gx_prog::filter::{self as pf, FilterCx, parts};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Ctx as OpCtx, Instr, Opcode, Slot as OpSlot};
use gx_state::event::EventKind;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::ce::part::zone_bit;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::word::pays_you;
use super::is_flow_op;
use super::own_tap::OwnTap;
use crate::control::activate::{Ctx, GameStore, SLOT_WORDS};
use crate::control::combat::members;

/// Who asks: a seat, its ability's source slot, when the caller has it, the objects that no count of
/// permanents is to have, by slot, and whether the ability costs `{T}`: its source is tapped when
/// the amount is read ([`OwnTap`]).
pub(super) type Who<'a> = (u8, Option<u16>, Option<&'a [u32; SLOT_WORDS]>, bool);

/// What a count reads of the ability's source itself: its name and the choices it keeps.
const OF_SOURCE: u32 = parts::SOURCE_NAME | parts::CHOSEN;

/// The most ops the walk reads back from the jump for one register.
const WALK: u8 = 8;

/// The most operands one predicate nests (`LE r0, #1, r0` over `COUNT r0` is
/// two; `All(..)` adds a `MIN` per part).
const DEPTH: u8 = 8;

/// Whether the `then` arm of the `if / else` at `jump_pc` runs: `Some(true)`
/// for the `then` arm, `Some(false)` for the `else` arm, `None` when the
/// predicate cannot be proved (CR 605.3a: the caller then keeps its per-key
/// minimum of both arms).
#[cold]
#[inline(never)]
pub(super) fn taken_arm<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    who: Who<'_>,
    jump_pc: usize,
) -> Option<bool> {
    // The predicate may count any zone or characteristic: a hand cast is
    // walked again with its card on the stack (`Env::cond_read`,
    // `Env::cond_always`, CR 601.2a). Engine point: the read is not noted.
    if !gx_state::mutant::on("mana-branch-unnoted") {
        (cx.env.cond_read, cx.env.cond_always) = (true, true);
    }
    let ins = Instr::decode(*ops.get(jump_pc)?).ok()?;
    // The `if / else` lowering (`gx-compile::routine::flow`) jumps to the
    // `then` arm when the predicate's register is nonzero: zero, and a register
    // that is dead (CR 608.2b), fall into the `else` arm.
    if ins.op != Opcode::JumpIf {
        return None;
    }
    let Arg::Reg(r) = *ins.args.first()? else {
        return None;
    };
    Some(reg_value(cx, ops, consts, who, r, jump_pc, DEPTH)? != 0)
}

/// The word the `ADD_MANA` at `at` adds when its amount register is computed
/// from the board alone: a count of objects times a constant, as
/// `gx-compile::routine::mana::counted` emits it for "add {G} for each Elf
/// you control" (CR 106.4, 605.3b), with the arithmetic `crate::exec` runs.
/// `me` is the ability's source slot, when the caller has it: a count of its
/// counters or its power is read from it (CR 122.1, 208.1). `None` for a
/// constant amount or a register this walk cannot read.
pub(super) fn counted_word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    who: Who<'_>,
    at: usize,
) -> Option<u32> {
    let ins = Instr::decode(*ops.get(at)?).ok()?;
    let (Opcode::AddMana, Some(&Arg::Reg(r)), true) = (ins.op, ins.args.get(1), pays_you(&ins))
    else {
        return None;
    };
    // As in `taken_arm`: the amount may count any zone or characteristic.
    // Engine point: the amount's read is not noted.
    if !gx_state::mutant::on("mana-count-unnoted") {
        (cx.env.cond_read, cx.env.cond_always) = (true, true);
    }
    reg_value(cx, ops, consts, who, r, at, DEPTH)
}

/// What register `r` of the routine of `ab` of the object in `slot` holds at the op `at`, as the board is.
pub(super) fn held<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &gx_prog::spell::Ability<'_>,
    (r, at): (u8, usize),
) -> Option<u32> {
    (cx.env.cond_read, cx.env.cond_always) = (true, true);
    let who = (seat, Some(slot), None, ab.tap);
    reg_value(cx, ab.effect.ops, ab.effect.consts, who, r, at, DEPTH)
}

/// The value register `r` holds when the op at `at` reads it: the nearest
/// preceding op that writes it, and no control flow in between (see the
/// module doc for why the range is straight-line).
fn reg_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    who: Who<'_>,
    r: u8,
    at: usize,
    depth: u8,
) -> Option<u32> {
    if depth == 0 {
        return None;
    }
    let mut pc = at;
    for _ in 0..WALK {
        pc = pc.checked_sub(1)?;
        let op = *ops.get(pc)?;
        // A `MAX`/`ADD` fold over a set (`Expr::Most`, `Expr::Sum`) is a loop
        // that leaves its total in the accumulator: read it, or step over the
        // whole loop when `r` is not what it writes.
        if op.is(Opcode::Next)
            && let Some(l) = Whole::at(ops, pc)
        {
            let (head, acc, inner) = l.regs();
            if r == acc {
                return l.value(cx, consts, who);
            }
            if inner.contains(&r) {
                return None;
            }
            pc = head;
            continue;
        }
        if is_flow_op(&op) || op.is(Opcode::Ret) || op.is(Opcode::Return) {
            return None;
        }
        let ins = Instr::decode(op).ok()?;
        if ins.op.info().has(OpSlot::Dst) && ins.args.first() == Some(&Arg::Reg(r)) {
            return op_value(cx, ops, consts, who, ins, pc, depth - 1);
        }
    }
    None
}

/// A loop that is read whole: it leaves one number and does nothing else.
enum Whole {
    /// The greatest or the sum of a property.
    Fold(Fold),
    /// How many objects there are but the source.
    Others(Others),
}

impl Whole {
    /// The one whose `NEXT` is at `next`.
    fn at(ops: &[Op], next: usize) -> Option<Self> {
        let fold = fold_at(ops, next).map(Self::Fold);
        fold.or_else(|| others_at(ops, next).map(Self::Others))
    }

    /// Where it starts, the register it leaves the number in, and those that hold nothing after it.
    const fn regs(&self) -> (usize, u8, [u8; 2]) {
        match self {
            Self::Fold(f) => (f.head, f.acc, [f.obj, f.val]),
            Self::Others(o) => (o.head, o.acc, [o.obj, o.same]),
        }
    }

    fn value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        consts: &[u32],
        who: Who<'_>,
    ) -> Option<u32> {
        match self {
            Self::Fold(f) => fold_value(cx, consts, who, f),
            Self::Others(o) => others_value(cx, consts, who, o),
        }
    }
}

/// A pure fold loop as `gx-compile::routine::arith` emits it for `Expr::Most`
/// and `Expr::Sum` over a set with no owner or exclusion guard (CR 208.1,
/// 202.3), and devotion, the sum of the symbols of some colours (CR 700.5):
///
/// ```text
/// head-1: LOAD acc, #0
/// head:   FOR_EACH_OBJ obj, #filter, #end
///         GET val, obj, #prop
///         MAX | ADD acc, acc, val
/// next:   NEXT #head            ; end = next + 1
/// ```
pub(super) struct Fold {
    head: usize,
    acc: u8,
    obj: u8,
    val: u8,
    filter: usize,
    prop: u8,
    /// The colours whose symbols are counted, for [`pf::prop::PIPS`].
    colours: u8,
    max: bool,
}

/// The fold loop whose `NEXT` is at `next`, when its ops are exactly the shape
/// above; any other loop is not one this proof reads.
pub(super) fn fold_at(ops: &[Op], next: usize) -> Option<Fold> {
    let n = Instr::decode(*ops.get(next)?).ok()?;
    let (Opcode::Next, Some(&Arg::Imm(head))) = (n.op, n.args.first()) else {
        return None;
    };
    let head = usize::from(head);
    let ins = |pc: usize| Instr::decode(*ops.get(pc)?).ok();
    let h = ins(head)?;
    let (Opcode::ForEachObj, [Arg::Reg(obj), Arg::Imm(k), Arg::Imm(end)]) = (h.op, h.args) else {
        return None;
    };
    if usize::from(end) != next + 1 || head + 3 != next {
        return None;
    }
    let l = ins(head.checked_sub(1)?)?;
    let (Opcode::Load, [Arg::Reg(acc), Arg::Imm(0), _]) = (l.op, l.args) else {
        return None;
    };
    let g = ins(head + 1)?;
    let (Opcode::Get, [Arg::Reg(val), Arg::Reg(o), Arg::Imm(prop)]) = (g.op, g.args) else {
        return None;
    };
    let m = ins(head + 2)?;
    let (Opcode::Max | Opcode::Add, [Arg::Reg(a), Arg::Reg(b), Arg::Reg(c)]) = (m.op, m.args)
    else {
        return None;
    };
    let [prop, colours] = prop.to_le_bytes();
    let known = match prop {
        pf::prop::POWER | pf::prop::TOUGHNESS | pf::prop::MANA_VALUE => colours == 0,
        // Engine point (CR 106.7, 700.5): wrong, devotion is a number that nobody knows.
        pf::prop::PIPS => {
            m.op != Opcode::Max && !gx_state::mutant::on("mana-potential-devotion-unread")
        }
        _ => false,
    };
    let distinct = acc != obj && acc != val && obj != val;
    (o == obj && a == acc && b == acc && c == val && distinct && known).then_some(Fold {
        head,
        acc,
        obj,
        val,
        filter: usize::from(k),
        prop,
        colours,
        max: m.op == Opcode::Max,
    })
}

/// The index just past the fold loop headed at `head`, when it is a [`Fold`].
pub(super) fn fold_end(ops: &[Op], head: usize) -> Option<usize> {
    let h = Instr::decode(*ops.get(head)?).ok()?;
    let Some(&Arg::Imm(end)) = h.args.get(2) else {
        return None;
    };
    let end = usize::from(end);
    (fold_at(ops, end.checked_sub(1)?)?.head == head).then_some(end)
}

/// A loop that counts the objects of a filter but the source, as `gx-compile` emits it for "another"
/// (CR 109.5):
///
/// ```text
/// head-1: LOAD acc, #0
/// head:   FOR_EACH_OBJ obj, #filter, #end
///         EQ same, obj, source
///         JUMP_IF_NOT same, #add
///         JUMP #next
/// add:    ADD acc, acc, #1
/// next:   NEXT #head            ; end = next + 1
/// ```
struct Others {
    head: usize,
    acc: u8,
    obj: u8,
    same: u8,
    filter: usize,
}

/// The loop of [`Others`] whose `NEXT` is at `next`, when its ops are exactly that shape.
fn others_at(ops: &[Op], next: usize) -> Option<Others> {
    let ins = |pc: usize| Instr::decode(*ops.get(pc)?).ok().map(|i| (i.op, i.args));
    let head = next.checked_sub(5)?;
    let to = |pc: usize| Arg::Imm(pc as u16);
    let (Opcode::ForEachObj, [Arg::Reg(obj), Arg::Imm(k), end]) = ins(head)? else {
        return None;
    };
    let (Opcode::Load, [Arg::Reg(acc), Arg::Imm(0), _]) = ins(head.checked_sub(1)?)? else {
        return None;
    };
    let (Opcode::Eq, [Arg::Reg(same), a, b]) = ins(head + 1)? else {
        return None;
    };
    let regs = acc != obj && acc != same && obj != same;
    let own = (a, b) == (Arg::Reg(obj), Arg::Ctx(OpCtx::Source));
    let (skip, over, add, back) = (ins(head + 2)?, ins(head + 3)?, ins(head + 4)?, ins(next)?);
    let shape = end == to(next + 1)
        && (skip.0, skip.1[0], skip.1[1]) == (Opcode::JumpIfNot, Arg::Reg(same), to(head + 4))
        && (over.0, over.1[0]) == (Opcode::Jump, to(next))
        && add == (Opcode::Add, [Arg::Reg(acc), Arg::Reg(acc), Arg::Imm(1)])
        && (back.0, back.1[0]) == (Opcode::Next, to(head));
    (regs && own && shape).then_some(Others {
        head,
        acc,
        obj,
        same,
        filter: usize::from(k),
    })
}

/// The index just past the loop headed at `head`, when it is one of [`Others`].
pub(super) fn others_end(ops: &[Op], head: usize) -> Option<usize> {
    let next = head + 5;
    others_at(ops, next).map(|_| next + 1)
}

/// How many objects the loop counts.
fn others_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    consts: &[u32],
    (seat, me, gone, tap): Who<'_>,
    o: &Others,
) -> Option<u32> {
    let (me, mut out) = (me?, gone.copied().unwrap_or([0; SLOT_WORDS]));
    *out.get_mut(usize::from(me) / 32)? |= 1 << (me % 32);
    let mut n = 0u32;
    let who = (seat, Some(me), Some(&out), tap);
    scan(cx, consts, who, o.filter, |_, _| n = n.saturating_add(1))?;
    Some(n)
}

/// What the fold leaves in its accumulator: the greatest (signed, from 0) or
/// the wrapping total of the property over the matching objects, as `GET`
/// reads it (`crate::exec::each`).
fn fold_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    consts: &[u32],
    who: Who<'_>,
    f: &Fold,
) -> Option<u32> {
    if f.prop == pf::prop::PIPS {
        return symbols(cx, consts, who, f);
    }
    let mut acc = 0u32;
    scan(cx, consts, who, f.filter, |_, e| {
        let v = match f.prop {
            pf::prop::POWER => e.power as i32 as u32,
            pf::prop::TOUGHNESS => e.toughness as i32 as u32,
            _ => u32::from(e.mana_value),
        };
        acc = if f.max {
            (acc as i32).max(v as i32) as u32
        } else {
            acc.wrapping_add(v)
        };
    })?;
    Some(acc)
}

/// The mana symbols of the colours of `f` in the costs of the objects it goes through (CR 700.5).
#[cold]
#[inline(never)]
fn symbols<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    consts: &[u32],
    who: Who<'_>,
    f: &Fold,
) -> Option<u32> {
    let mut of = [0u32; SLOT_WORDS];
    scan(cx, consts, who, f.filter, |si, _| {
        if let Some(w) = of.get_mut(si / 32) {
            *w |= 1 << (si % 32);
        }
    })?;
    let (prog, facts, v) = (cx.env.derive.prog, cx.g.facts(), cx.d.view());
    let each = |si| {
        let e = chars::get(&v, si)?;
        Some(chars::devotion::symbols(prog, &facts, &e, si, f.colours))
    };
    Some(members(&of, 0).filter_map(each).sum())
}

/// The value of `a` read at the op `at`, with the arithmetic exactly as
/// `gx-core::exec::arith` runs it.
fn arg_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    who: Who<'_>,
    a: Arg,
    at: usize,
    depth: u8,
) -> Option<u32> {
    match a {
        Arg::Imm(v) => Some(u32::from(v)),
        Arg::Const(k) => consts.get(usize::from(k)).copied(),
        Arg::Reg(r) => reg_value(cx, ops, consts, who, r, at, depth),
        // CR 107.3a: the X that is announced, or supposed, for the ability.
        Arg::Ctx(OpCtx::X) if cx.cost_x != pf::X_UNANNOUNCED => u32::try_from(cx.cost_x).ok(),
        Arg::None | Arg::Ctx(_) => None,
    }
}

/// The value the op `ins` at `at` leaves in its register.
fn op_value<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    who: Who<'_>,
    ins: Instr,
    at: usize,
    depth: u8,
) -> Option<u32> {
    let (seat, me, _, tap) = who;
    if gx_state::mutant::on("mana-amount-potential-blind")
        && matches!(ins.op, Opcode::CountCounters | Opcode::Get)
    {
        return None;
    }
    match ins.op {
        Opcode::Load => arg_value(cx, ops, consts, who, ins.args[1], at, depth),
        Opcode::Count => {
            let Arg::Imm(k) = ins.args[1] else {
                return None;
            };
            count_matches(cx, consts, who, usize::from(k))
        }
        // CR 305.6, 105.2: the different values among them, as the op counts them.
        Opcode::CountDistinct => {
            let (Arg::Imm(k), Arg::Imm(index)) = (ins.args[1], ins.args[2]) else {
                return None;
            };
            let asked = pf::values::read(index).filter(|a| !a.other && a.set.is_none())?;
            let prog = cx.env.derive.prog;
            let mut seen = chars::values::Values::new(asked.prop);
            let mut all = Some(());
            scan(cx, consts, who, usize::from(k), |_, e| {
                all = all.and_then(|()| seen.add(prog, e, false));
            })?;
            // Engine point (wrong): it counts none.
            let blind = gx_state::mutant::on("mana-potential-distinct-unread");
            all.filter(|()| !blind).map(|()| seen.number())
        }
        Opcode::Add
        | Opcode::Sub
        | Opcode::Mul
        | Opcode::Min
        | Opcode::Max
        | Opcode::Eq
        | Opcode::Ne
        | Opcode::Lt
        | Opcode::Le => {
            let x = arg_value(cx, ops, consts, who, ins.args[1], at, depth)?;
            let y = arg_value(cx, ops, consts, who, ins.args[2], at, depth)?;
            Some(arith(ins.op, x, y))
        }
        Opcode::CountCounters => {
            let (Arg::Ctx(OpCtx::Source), Arg::Imm(k)) = (ins.args[1], ins.args[2]) else {
                return None;
            };
            let k = u8::try_from(k).ok()?;
            let (si, put) = own_counters(cx, ops, consts, me?, at, k)?;
            // CR 122.1: kind 0 is every kind, as the op counts it.
            Some(crate::exec::counters::counters_on(cx.g, usize::from(si), k).saturating_add(put))
        }
        // CR 500.4, 508.6: the controller's this-turn tally (the opponents
        // it attacked), read as the ability resolves.
        Opcode::GetTally => {
            let (Arg::Ctx(OpCtx::Controller), Arg::Imm(id)) = (ins.args[1], ins.args[2]) else {
                return None;
            };
            gx_prog::spell::tally::assert_read(cx.env.derive.prog.tally_reads(), id);
            crate::exec::tally::read(cx.g, usize::from(seat), id)
        }
        Opcode::Get => match (ins.args[1], ins.args[2]) {
            // CR 119.1: the life total of its controller, as the ability resolves.
            (Arg::Ctx(OpCtx::Controller), Arg::Imm(k)) if k == u16::from(pf::prop::LIFE) => {
                let still = ops.get(..at)?.iter().all(pure);
                // Engine point (CR 106.7): wrong, the life total is not read.
                if !still || gx_state::mutant::on("mana-potential-life-unread") {
                    return None;
                }
                let life = cx.g.regions().seats.get(usize::from(seat))?.life;
                Some(life as u32)
            }
            (Arg::Ctx(OpCtx::Source), Arg::Imm(k)) if k == u16::from(pf::prop::POWER) => own_power(
                cx,
                usize::from(source_read(ops, me?, at)?),
                me.filter(|_| tap),
            ),
            _ => None,
        },
        _ => None,
    }
}

/// The power of the source in slot `si`, which its own cost taps when that is `tapped` (CR 208.1).
fn own_power<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    tapped: Option<u16>,
) -> Option<u32> {
    cx.pull(ViewId::Chars).ok()?;
    let v = cx.d.view();
    let own = OwnTap::of(&v, cx.env.derive.prog, &cx.g.regions(), tapped);
    let mut e = chars::get(&v, si)?;
    own.lower(&v, si, &mut e);
    // Engine point (CR 208.3): wrong, the size kept for a permanent that is no creature.
    if gx_state::mutant::on("mana-potential-keeps-power") {
        return Some(e.power as i32 as u32);
    }
    Some(chars::size_of(&e, false) as i32 as u32)
}

/// The source slot `me` when no op of `ops` before the reader at `at` can
/// change what the reader reads: only arithmetic, readers and `ADD_MANA`
/// (which touches the pool alone) stand ahead of it. A counter put on the
/// source, a move or a sacrifice first leaves the live number short of what
/// the ability reads when it resolves (CR 608.2b), so the walk answers none.
fn source_read(ops: &[Op], me: u16, at: usize) -> Option<u16> {
    ops.get(..at)?.iter().all(pure).then_some(me)
}

/// Whether `op` only reads the board or registers, or adds to the pool.
pub(super) fn pure(op: &Op) -> bool {
    [
        Opcode::Load,
        Opcode::Add,
        Opcode::Sub,
        Opcode::Mul,
        Opcode::Div,
        Opcode::DivUp,
        Opcode::Min,
        Opcode::Max,
        Opcode::Eq,
        Opcode::Ne,
        Opcode::Lt,
        Opcode::Le,
        Opcode::Count,
        Opcode::CountDistinct,
        Opcode::CountCounters,
        Opcode::Get,
        Opcode::GetTally,
        Opcode::ForEachObj,
        Opcode::Next,
        Opcode::AddMana,
    ]
    .iter()
    .any(|&o| op.is(o))
}

/// The source slot `me` and the counters of kind `k` (0: every kind) that the
/// ops before the `COUNT_COUNTERS` at `at` put on it: [`source_read`]'s ops,
/// and `ADD_COUNTERS` of a fixed number of one named kind on the source
/// itself. The ability puts its counter before it counts (CR 608.2c), so "put
/// a counter on this, then add one mana for each counter on it" adds the live
/// count plus the counters it puts (CR 106.4, 122.1, 605.3b). A replacement
/// that watches counter placement may change the number put (CR 614.1,
/// 122.6), and the walk then answers none.
fn own_counters<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ops: &[Op],
    consts: &[u32],
    me: u16,
    at: usize,
    k: u8,
) -> Option<(u16, u32)> {
    if let Some(si) = source_read(ops, me, at) {
        return Some((si, 0));
    }
    if gx_state::mutant::on("mana-amount-own-counter-ignored") {
        return None;
    }
    let mut put = 0u32;
    for op in ops.get(..at)? {
        if pure(op) {
            continue;
        }
        let ins = Instr::decode(*op).ok()?;
        // One named kind (not proliferate's 0, not the entering or each-kind
        // flags above 0xff) on the ability's own source.
        let (Opcode::AddCounters, [Arg::Ctx(OpCtx::Source), Arg::Imm(id), n]) = (ins.op, ins.args)
        else {
            return None;
        };
        if id == 0 || id > 0xff {
            return None;
        }
        // CR 107.1b: a negative number puts none, as `crate::exec` reads it.
        let n = match n {
            Arg::Imm(v) => u32::from(v),
            Arg::Const(c) => (*consts.get(usize::from(c))? as i32).max(0) as u32,
            _ => return None,
        };
        if k == 0 || u16::from(k) == id {
            put = put.saturating_add(n);
        }
    }
    let watched = cx.pull(ViewId::ReplIndex).is_err()
        || gx_view::repl_index::read(&*cx.d)
            .map_or(true, |idx| idx.kinds() & EventKind::AddCounters.mask() != 0);
    (!watched).then_some((me, put))
}

/// `op` over `x` and `y`, as `crate::exec::arith` computes it: wrapping for
/// `ADD`, `SUB` and `MUL`, signed for `MIN`, `MAX`, `LT` and `LE` (CR 107.1).
fn arith(op: Opcode, x: u32, y: u32) -> u32 {
    let (sx, sy) = (x as i32, y as i32);
    match op {
        Opcode::Add => x.wrapping_add(y),
        Opcode::Sub => x.wrapping_sub(y),
        Opcode::Mul => x.wrapping_mul(y),
        Opcode::Min => sx.min(sy) as u32,
        Opcode::Max => sx.max(sy) as u32,
        Opcode::Eq => u32::from(x == y),
        Opcode::Ne => u32::from(x != y),
        Opcode::Lt => u32::from(sx < sy),
        _ => u32::from(sx <= sy),
    }
}

/// How many objects the filter at `consts[k..]` matches for `seat`, as the
/// `COUNT` op counts them (CR 608.2b; `crate::exec::each` reads the same live
/// `chars` entries).
fn count_matches<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    consts: &[u32],
    who: Who<'_>,
    k: usize,
) -> Option<u32> {
    // The rows of one ability, a colour each, count the same cards of a graveyard.
    let f = if cx.env.judge.counts() {
        consts.get(k..).and_then(pf::Filter::decode)
    } else {
        None
    };
    // What a source is named or chose is its own: a count by it is no other source's.
    let f = f.filter(|f| f.only_zone(zone_bit::GRAVEYARD) && f.parts() & OF_SOURCE == 0);
    if let Some(n) = f.and_then(|f| cx.env.judge.counted(who.0, &f)) {
        return Some(n);
    }
    let mut n = 0u32;
    scan(cx, consts, who, k, |_, _| n = n.saturating_add(1))?;
    if let Some(f) = f {
        cx.env.judge.keep_count(who.0, f, n);
    }
    Some(n)
}

/// Calls `each` on the `chars` entry of every object the filter at
/// `consts[k..]` matches for `who`, a seat and its ability's source slot;
/// `None` when the filter cannot be answered from `chars` and those two. The order is not the slots': both callers
/// fold with an operation that commutes (a count, a sum, a greatest). Every
/// listing asks this for each conditional source, so a filter over the
/// battlefield or over graveyards walks those, not every card of every library.
fn scan<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    consts: &[u32],
    (seat, me, gone, tap): Who<'_>,
    k: usize,
    mut each: impl FnMut(usize, &ChEntry),
) -> Option<()> {
    let f = pf::Filter::decode(consts.get(k..)?)?;
    // A filter that reads a part this count does not fill would be answered
    // from an empty default: it is not known (`gx-prog::filter::parts`).
    let unnamed = if me.is_none() { OF_SOURCE } else { 0 };
    if f.parts() & (!parts::MANA_COUNT | unnamed) != 0 {
        return None;
    }
    // A stalled pull (D5) only costs the proof: the caller keeps its minimum,
    // and the scan has already read `chars` for every source it admits.
    cx.pull(ViewId::Chars).ok()?;
    let prog = cx.env.derive.prog;
    let v = cx.d.view();
    // CR 109.5: `COUNT` and `FOR_EACH_OBJ` run for the ability's controller,
    // the seat the scan is building the supply for.
    let mut cx_f = FilterCx {
        controller: seat,
        ..FilterCx::default()
    };
    // CR 201.5: "permanents named this" counts by the source's own name,
    // which a walk with no source cannot answer. Engine point: wrong, the
    // name is not read, so no object has it.
    if f.reads_source_name() && !gx_state::mutant::on("mana-count-own-name-unread") {
        cx_f.source_name = chars::get(&v, usize::from(me?))?.name;
    }
    let r = cx.g.regions();
    // CR 607.2: "of the chosen type" counts by the choice that the source keeps, as the resolving
    // ability reads it; a source that made none counts nothing. Engine point: wrong, it is not read.
    if f.reads_chosen() && !gx_state::mutant::on("mana-count-own-choice-unread") {
        let me = me?;
        let incarnation = r.slots.get(usize::from(me))?.incarnation;
        let source = ObjRef {
            slot: me,
            incarnation,
        }
        .to_u32();
        let kept = crate::chosen::marks_of(&crate::chosen::choices(&r), source);
        crate::chosen::set_cx(&mut cx_f, kept);
    }
    let own = OwnTap::of(&v, prog, &r, me.filter(|_| tap));
    let mut visit = |si: usize, s: &Slot| {
        let out = gone.and_then(|g| g.get(si / 32));
        let out = out.is_some_and(|w| w >> (si % 32) & 1 != 0);
        // CR 108.2: a token given up for mana and a copy that waits in exile are no cards there.
        let off = s.zone == zone::NONE || s.status & status::PHASED_OUT != 0;
        if out || off || zone::no_card(s, r.n) {
            return;
        }
        let Some(mut e) = chars::get(&v, si) else {
            return;
        };
        own.lower(&v, si, &mut e);
        let o = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        let mut c = chars::candidate(prog, &e, o, &f, Some(s));
        crate::facts::fill_turn_history(&mut c, &f, &r, si);
        if pf::test(&f, &c, &cx_f) {
            each(si, &e);
        }
    };
    // The signature's zone bit is the slot's zone (`chars::base`), so a filter
    // that wants the battlefield bit passes no slot outside that segment, and one that wants the
    // graveyard bit none outside the graveyards.
    let mut walk = |z: u8| {
        for &si in zone::segment(r.order, r.zones, r.index, z) {
            let si = usize::from(si);
            if let Some(s) = r.slots.get(si) {
                visit(si, s);
            }
        }
    };
    if f.only_zone(zone_bit::BATTLEFIELD) {
        walk(zone::battlefield(r.n));
    } else if f.only_zone(zone_bit::GRAVEYARD) {
        (0..r.n).for_each(|seat| walk(zone::graveyard(seat)));
    } else {
        for (si, s) in r.slots.iter().enumerate() {
            visit(si, s);
        }
    }
    Some(())
}

/// Whether paying `ab` (tapping sources or changing counters on its source)
/// cannot change what its board count reads (CR 605.3b, 608.2h).
pub(super) fn steady_count(ab: &gx_prog::spell::Ability<'_>) -> bool {
    use gx_prog::op::spec::facet;
    use gx_prog::spell::leg;
    let steady = |f: &pf::Filter| f.self_reads & facet::TAPPED == 0;
    let ctrs = ab
        .costs
        .iter()
        .any(|l| matches!(l.kind, leg::REMOVE_COUNTERS_SELF | leg::ADD_COUNTERS_SELF));
    ab.costs.iter().all(|l| steady(&l.filter))
        && ab.effect.ops.iter().all(|op| {
            if ctrs && (op.is(Opcode::CountCounters) || op.is(Opcode::Get)) {
                return false;
            }
            if !(op.is(Opcode::Count) || op.is(Opcode::CountDistinct) || op.is(Opcode::ForEachObj))
            {
                return true;
            }
            Instr::decode(*op).ok().is_some_and(|ins| {
                let Some(&Arg::Imm(k)) = ins.args.get(1) else {
                    return false;
                };
                ab.effect
                    .consts
                    .get(usize::from(k)..)
                    .and_then(pf::Filter::decode)
                    .is_some_and(|f| steady(&f))
            })
        })
}
