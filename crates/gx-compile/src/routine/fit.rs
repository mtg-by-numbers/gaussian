//! `gx-compile::routine::fit`: a routine written with more than eight registers put on eight
//! (`gx_prog::op::REGS`).
//!
//! A body is lowered first with the eight registers of the engine. Only one that asks for a ninth is
//! lowered again with [`WIDE`] of them, and [`fit`] gives each a register of the engine so that two
//! that hold a value at the same time never share one; a body that needs more than eight at once
//! stays refused. No other routine passes here.
//!
//! What the pass keeps:
//!
//! | Register | Kept because |
//! |---|---|
//! | target `i` | it is `ri` as the routine starts (CR 608.2b), so it stays `ri` |
//! | one read before any write | it is 0 as the routine starts, so it never takes a target's place |
//! | the destination of an op that may do nothing | the old value stays when the op is skipped (CR 609.3): it counts as read |
//! | what the head of a loop reads, and its member | `NEXT` reads them again |
//! | the ones a filter compares with | the filter's words name them, and are written anew |
//! | the payer and the amount of a `PAY_COST` | its index names them |
//! | `r0`, `r6` and `r7` at an `ADD_EFFECT` | its parts read them by number |
//! | `r7` over a `CAST` | the pick of a face is delivered there |
//!
//! An op with another register that its operands do not show has no line in [`shown`], or its number is
//! known to [`hidden`], and refuses the body; so does a hand pick by a rule ([`by_rule`]). [`holds`] then follows the finished routine along every path and refuses it when a read could
//! meet another register's value.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md) "Routine compile".

use crate::effects::LIVE_SCOPE;
use crate::filter::Refusal;
use gx_prog::delayed;
use gx_prog::enter::{DESIGNATE_ACT, DESIGNATE_PROLIFERATED};
use gx_prog::filter::{Filter, operand::kind};
use gx_prog::op::{Opcode, REGS, Slot, counter_in};

use super::pay::{PAY_PAYER, PAY_SCALE, PAYER_SHIFT};

/// The registers a body lowered again may use: what the index of a `PAY_COST` can name.
pub(super) const WIDE: u8 = 16;

/// Refusal of a mapping that loses a value: a fault of the pass, not of the card.
pub const LOST: &str = "compile:register freed early";

use super::regs::FULL;
const PICK: u8 = super::hidden::PICK_REG;

/// A set of registers, one bit each.
type Set = u16;

fn bit(r: u8) -> Set {
    1u16.checked_shl(u32::from(r)).unwrap_or(0)
}

fn each(s: Set) -> impl Iterator<Item = u8> {
    (0..WIDE).filter(move |&r| s & bit(r) != 0)
}

/// How far an op's operands show the registers it uses.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    /// All, and the op always writes its destination or marks it dead.
    Writes,
    /// All, and the op may leave its destination as it was.
    MayWrite,
    /// All but its first operand, which numbers a set.
    Set,
    /// Not all: the body is refused.
    No,
}

/// What an op's operands show; an op with no line here is refused.
fn shown(op: Opcode) -> Shown {
    use Opcode as O;
    match op {
        O::Load | O::Add | O::Sub | O::Mul | O::Div | O::DivUp | O::Min | O::Max => Shown::Writes,
        O::Eq | O::Ne | O::Lt | O::Le | O::Mode | O::TargetShare | O::Test => Shown::Writes,
        O::Get | O::GetTally | O::Count | O::CountSet | O::ChooseMay | O::Follow => Shown::Writes,
        O::ForEachObj | O::ForEachSeat | O::ForEachIn | O::Next => Shown::Writes,
        O::ChooseObj | O::ChooseHand => Shown::Set,
        O::Ret | O::Jump | O::JumpIf | O::JumpIfNot | O::BatchOpen | O::BatchClose => {
            Shown::MayWrite
        }
        O::SetOp | O::SetAdd | O::CollectNext | O::TakeTop | O::MoveSet | O::FightEach => {
            Shown::MayWrite
        }
        O::CountCounters | O::ChooseSeat | O::Search | O::Roll | O::PayCost => Shown::MayWrite,
        O::Move | O::PutOntoBattlefield | O::Destroy | O::Sacrifice | O::Exile => Shown::MayWrite,
        O::Discard | O::Mill | O::Draw | O::Shuffle | O::Counter => Shown::MayWrite,
        O::Reveal | O::LookAt | O::Tap | O::Untap | O::Cast => Shown::MayWrite,
        O::CreateToken | O::CreateTokenCopy | O::AddCounters | O::RemoveCounters => Shown::MayWrite,
        O::GainLife | O::LoseLife | O::DealDamage | O::AddMana => Shown::MayWrite,
        O::ChooseObjs | O::PhaseOut => Shown::MayWrite,
        // Of its codes only the record of an act and of a proliferate ([`step`]).
        O::AddEffect | O::Delay | O::Designate => Shown::MayWrite,
        _ => Shown::No,
    }
}

/// An operand of a line.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Reg(u8),
    Num(u16),
    /// `ctx.self`.
    Own,
    Other,
}

/// One op of the routine and the registers it uses.
struct Step {
    op: Opcode,
    parts: [Part; 3],
    reads: Set,
    dst: Option<u8>,
    /// Optional second destination register (`FOLLOW`'s `Slot::Other` when it is a register != r0).
    dst2: Option<u8>,
    /// The words of the filter it names.
    filter: Option<usize>,
}

impl Step {
    fn writes(&self) -> Set {
        self.dst.map_or(0, bit) | self.dst2.map_or(0, bit)
    }
}

fn part(s: &str) -> Part {
    match s.strip_prefix('r').and_then(|n| n.parse().ok()) {
        Some(r) => return Part::Reg(r),
        None if s == "ctx.self" => return Part::Own,
        None => {}
    }
    let n = s.strip_prefix('#').and_then(|n| n.parse().ok());
    n.map_or(Part::Other, Part::Num)
}

/// The register that number `n` of an op names and the pass does not move: a body with one is refused.
fn hidden(op: Opcode, slot: Slot, n: u16) -> Option<u8> {
    match slot {
        // A kind of counter that a register holds.
        Slot::Counter => counter_in(n & gx_prog::op::COUNTER_KIND_MASK),
        // A part for all there are names a seat's register beside its own operand.
        Slot::Effect if n & LIVE_SCOPE != 0 => Some((n >> 8 & 0xF) as u8).filter(|&r| r != 0),
        Slot::Key => delayed::player_of(n).or(delayed::number_of(n)),
        // What the members of a set can be attached to, or be attached to it.
        _ if op == Opcode::SetOp => super::attach::code_reg(n),
        _ => None,
    }
}

/// Virtual putting-seat register packed into an `ADD_COUNTERS` immediate before `fit` runs
/// (`0` = controller, `1 + r` for virtual register `r`).
fn virtual_putter(n: u16) -> Option<u8> {
    (n >> gx_prog::op::COUNTER_PUTTER_SHIFT)
        .checked_sub(1)
        .map(|r| r as u8)
}

/// The registers that name a kind or a number of counters in number `n` of an op the pass refuses.
fn counters(op: Opcode, slot: Slot, n: u16) -> Set {
    use gx_prog::op::{CHOICE_COUNTER, CHOICE_NEXT_COUNTER, COUNT_IN, OPTION_BASE};
    let at = |r: u16| if r < REGS { bit(r as u8) } else { 0 };
    match (op, slot) {
        (Opcode::AddCounters, Slot::Counter) => {
            counter_in(n & gx_prog::op::COUNTER_KIND_MASK).map_or(0, bit)
                | gx_prog::op::counter_putter(n).map_or(0, bit)
        }
        (Opcode::MoveCounters, Slot::Counter) => {
            counter_in(n & 0xFF).map_or(0, bit) | at((n >> 8).wrapping_sub(COUNT_IN))
        }
        (Opcode::ChooseValue, Slot::Choice) if n < OPTION_BASE => {
            at(n.wrapping_sub(CHOICE_COUNTER)) | at(n.wrapping_sub(CHOICE_NEXT_COUNTER))
        }
        _ => 0,
    }
}

/// Where the filter that number `n` of an op names starts among the words after `base` constants.
fn filter_at(op: Opcode, n: u16, base: usize) -> Option<usize> {
    use Opcode as O;
    match op {
        // Of a hand pick by a rule ([`by_rule`]) no line comes here.
        O::Test
        | O::ForEachObj
        | O::Count
        | O::ChooseObj
        | O::ChooseObjs
        | O::Search
        | O::ChooseHand => usize::from(n).checked_sub(base),
        _ => None,
    }
}

/// Whether line `l` is a hand pick whose number is a rule and not a filter's
/// (`gx_prog::op::choose_hand::rule`): it may name a register the pass does not move. A finished
/// line no longer says which of the two it is, so any number but 0 counts; an unfinished one names
/// a filter by `#@F`.
pub(super) fn by_rule(l: &str) -> bool {
    let number = l
        .strip_prefix("CHOOSE_HAND ")
        .and_then(|l| l.split(", ").nth(1));
    number.is_some_and(|n| n != "#0" && !n.starts_with("#@F"))
}

/// The registers the index `ix` of a `PAY_COST` names: the scale's and the payer's.
fn paid_from(ix: u16) -> Set {
    let high = (ix >> PAYER_SHIFT) as u8;
    let scale = ix & PAY_SCALE != 0;
    let at = if scale { high & 7 } else { high & (WIDE - 1) };
    let payer = if ix & PAY_PAYER != 0 {
        bit(at + u8::from(scale))
    } else {
        0
    };
    payer | if scale { bit(at) } else { 0 }
}

/// Reads one line. `base` is the number of constants before the filter words `words`.
fn step(line: &str, base: usize, words: &[u32]) -> Result<Step, Refusal> {
    let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
    let op = Opcode::from_name(name).ok_or(FULL)?;
    let how = shown(op);
    let mut s = Step {
        op,
        parts: [Part::Other; 3],
        reads: 0,
        dst: None,
        dst2: None,
        filter: None,
    };
    if how == Shown::No {
        return Err(FULL.into());
    }
    let args = rest.split(", ").filter(|a| !a.is_empty());
    for ((k, a), slot) in args.enumerate().zip(op.info().slots) {
        let p = part(a);
        s.parts[k] = p;
        match (slot, p) {
            (Slot::Dst, Part::Reg(_)) if how == Shown::Set => {}
            (Slot::Dst, Part::Reg(r)) => {
                s.dst = Some(r);
                if how == Shown::MayWrite {
                    s.reads |= bit(r);
                }
            }
            // `r0` in `Slot::Other` means "no second card"; any other register is a second dst.
            (Slot::Other, Part::Reg(0)) => {}
            (Slot::Other, Part::Reg(r)) => s.dst2 = Some(r),
            (_, Part::Reg(r)) => s.reads |= bit(r),
            (_, Part::Num(n)) if hidden(op, slot, n).is_some() => return Err(FULL.into()),
            (Slot::Filter, Part::Num(n)) => s.filter = filter_at(op, n, base),
            _ => {}
        }
    }
    // Another code's value may number a filter, whose registers no operand shows.
    let plain = [DESIGNATE_ACT, DESIGNATE_PROLIFERATED].map(|id| Part::Num(id.into()));
    if op == Opcode::Designate && !plain.contains(&s.parts[1]) {
        return Err(FULL.into());
    }
    if let (Opcode::PayCost, Part::Num(ix)) = (op, s.parts[1]) {
        s.reads |= paid_from(ix);
    }
    if let (Opcode::AddCounters, Part::Num(n)) = (op, s.parts[1])
        && let Some(r) = virtual_putter(n)
    {
        s.reads |= bit(r);
    }
    let f = s.filter.and_then(|at| Filter::decode(words.get(at..)?));
    match f {
        Some(f) => {
            for o in named(&f) {
                s.reads |= bit(o);
            }
        }
        None => s.filter = None,
    }
    Ok(s)
}

/// The registers filter `f` compares with.
fn named(f: &Filter) -> impl Iterator<Item = u8> {
    let ops = f.ops.iter().take(usize::from(f.ops_n));
    ops.filter(|o| o.kind == kind::REG).map(|o| o.reg)
}

/// Where the routine goes after op `pc`: to the next op, and to another one.
fn next(all: &[Step], pc: usize) -> [Option<usize>; 2] {
    let to = |k: usize| match all[pc].parts[k] {
        Part::Num(n) if usize::from(n) < all.len() => Some(usize::from(n)),
        _ => None,
    };
    let after = (pc + 1 < all.len()).then_some(pc + 1);
    match all[pc].op {
        Opcode::Ret | Opcode::Return => [None, None],
        Opcode::Jump => [None, to(0)],
        Opcode::JumpIf | Opcode::JumpIfNot => [after, to(1)],
        Opcode::ForEachObj | Opcode::ForEachSeat | Opcode::ForEachIn | Opcode::Follow => {
            [after, to(2)]
        }
        Opcode::Next => [after, to(0).map(|h| h + 1)],
        _ => [after, None],
    }
}

/// The registers with a value that is read later, before each op and after it.
fn live(all: &[Step]) -> Vec<(Set, Set)> {
    let mut at = vec![(0, 0); all.len()];
    loop {
        let mut same = true;
        for pc in (0..all.len()).rev() {
            let s = &all[pc];
            let [after, jump] = next(all, pc).map(|n| n.map_or(0, |n| at[n].0));
            // Wrong compile (test only): what a loop reads again is free at its end.
            let jump = match s.op == Opcode::Next && crate::toggle::on("loop-register-freed") {
                true => 0,
                false => jump,
            };
            let own = s.writes();
            let before = match (s.op, shown(s.op)) {
                // The member is written on the way in only.
                (_, Shown::Writes) if jump != 0 => after & !own | jump,
                (_, Shown::Writes) => after & !own,
                _ => after | jump,
            };
            let now = (before | s.reads, after | jump);
            same &= at[pc] == now;
            at[pc] = now;
        }
        if same {
            return at;
        }
    }
}

/// Which registers may not share one of the engine's.
fn apart(all: &[Step], targets: u8) -> [Set; WIDE as usize] {
    let mut with = [0; WIDE as usize];
    let mut split = |a: Set, b: Set| {
        for r in each(a) {
            with[usize::from(r)] |= b & !bit(r);
        }
        for r in each(b) {
            with[usize::from(r)] |= a & !bit(r);
        }
    };
    let held = each(Set::MAX)
        .filter(|&r| r < targets)
        .map(bit)
        .sum::<Set>();
    let at = live(all);
    let start = held | at.first().map_or(0, |a| a.0);
    split(start, start);
    for (pc, s) in all.iter().enumerate() {
        let own = s.writes();
        if shown(s.op) == Shown::Writes {
            split(own, own | at[pc].1);
        } else if next(all, pc) != [None, None] {
            // The op may write the registers it reads (a moved object's), and read them after a choice.
            let used = own | s.reads;
            split(used, used | at[pc].1);
        }
        // CR 608.2h: once the spell has left the stack its targets are read from their registers.
        let rest = all[pc + 1..].iter().any(|s| s.op != Opcode::Ret);
        let moves = matches!(s.op, Opcode::Move | Opcode::Exile | Opcode::Sacrifice);
        if s.parts[0] == Part::Own && moves && rest {
            split(held, Set::MAX);
        }
    }
    with
}

/// A register of the engine for each of the routine's.
type Places = [Option<u8>; WIDE as usize];

/// Gives each register of `left` a place that none of its neighbours has, its own number first.
fn place(
    left: &[u8],
    with: &[Set],
    (not_pick, not_zero): (Set, Set),
    at: &mut Places,
    tries: &mut u32,
) -> bool {
    let Some((&r, rest)) = left.split_first() else {
        return true;
    };
    *tries += 1;
    let own = Some(r).filter(|&r| u16::from(r) < REGS);
    let others = (0..REGS as u8).rev().filter(|&p| Some(p) != own);
    for p in own.into_iter().chain(others) {
        let taken = each(with[usize::from(r)]).any(|o| at[usize::from(o)] == Some(p));
        let banned = (p == PICK && not_pick & bit(r) != 0) || (p == 0 && not_zero & bit(r) != 0);
        if taken || banned || *tries > 10_000 {
            continue;
        }
        at[usize::from(r)] = Some(p);
        if place(rest, with, (not_pick, not_zero), at, tries) {
            return true;
        }
        at[usize::from(r)] = None;
    }
    false
}

/// What a register of the engine holds on the way to an op.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    /// The 0 it starts with.
    Start,
    /// The value of this register of the routine.
    Of(u8),
    /// One value on one path and another on another.
    Lost,
}

/// What the registers of the engine hold.
type Held = [Holds; REGS as usize];

/// What they hold where two paths meet.
fn met(mut now: Held, old: Held) -> Held {
    for (n, o) in now.iter_mut().zip(old) {
        *n = match (*n, o) {
            (a, b) if a == b => a,
            (Holds::Start, v @ Holds::Of(_)) | (v @ Holds::Of(_), Holds::Start) => v,
            _ => Holds::Lost,
        };
    }
    now
}

/// Whether each register op `s` reads holds its own value, or the 0 it starts with.
fn finds(s: &Step, now: &Held, at: &Places, targets: u8) -> bool {
    each(s.reads).all(|r| {
        at[usize::from(r)].is_some_and(|p| match now[usize::from(p)] {
            Holds::Of(v) => v == r,
            Holds::Start => r >= targets,
            Holds::Lost => false,
        })
    })
}

/// What they hold once op `s` has written its destination.
fn after_op(s: &Step, now: Held, at: &Places) -> Held {
    let mut done = now;
    if s.op == Opcode::Cast {
        done[usize::from(PICK)] = Holds::Lost;
    }
    for r in [s.dst, s.dst2].into_iter().flatten() {
        if let Some(p) = at[usize::from(r)] {
            done[usize::from(p)] = Holds::Of(r);
        }
    }
    done
}

/// Whether every read of the routine finds its own value, along every path.
fn holds(all: &[Step], at: &Places, targets: u8) -> bool {
    let mut start: Held = [Holds::Start; REGS as usize];
    for r in 0..targets {
        start[usize::from(r)] = Holds::Of(r);
    }
    let mut seen: Vec<Option<Held>> = vec![None; all.len()];
    let mut todo = vec![(0, start)];
    while let Some((pc, new)) = todo.pop() {
        let mut now = new;
        if let Some(old) = seen[pc] {
            now = met(new, old);
            if now == old {
                continue;
            }
        }
        seen[pc] = Some(now);
        let s = &all[pc];
        if !finds(s, &now, at, targets) {
            return false;
        }
        let [after, jump] = next(all, pc);
        let done = after_op(s, now, at);
        // A loop that ends leaves its member's register as it was.
        let left = if shown(s.op) == Shown::Writes {
            now
        } else {
            done
        };
        todo.extend(after.map(|n| (n, if s.op == Opcode::Next { left } else { done })));
        todo.extend(jump.map(|n| (n, if s.op == Opcode::Next { done } else { left })));
    }
    true
}

/// Writes the routine `lines` with the engine's registers, and the filters of `words` it names, which
/// start after `base` constants; the first `targets` registers hold the targets.
pub(super) fn fit(
    lines: &mut [String],
    words: &mut [u32],
    base: usize,
    targets: u8,
) -> Result<(), Refusal> {
    let mut all = Vec::with_capacity(lines.len());
    for l in lines.iter() {
        all.push(step(l, base, words)?);
    }
    // `NEXT` reads its loop's head again.
    for pc in 0..all.len() {
        if let (Opcode::Next, Part::Num(h)) = (all[pc].op, all[pc].parts[0]) {
            let head = all.get(usize::from(h)).ok_or(FULL)?;
            let (reads, dst) = (head.reads, head.dst);
            all[pc].reads = reads | dst.map_or(0, bit);
            all[pc].dst = dst;
        }
    }
    let used = all.iter().fold(0, |u, s| u | s.reads | s.writes());
    let not_zero = all.iter().filter_map(|s| s.dst2).fold(0, |m, r| m | bit(r));
    let mut at: Places = [None; WIDE as usize];
    for r in 0..targets {
        at[usize::from(r)] = Some(r);
    }
    let mut not_pick = 0;
    let fixed = (bit(0) | bit(PICK - 1) | bit(PICK)) & used;
    for s in all.iter_mut().filter(|s| s.op == Opcode::AddEffect) {
        s.reads |= fixed;
        for r in each(fixed) {
            at[usize::from(r)] = Some(r);
        }
    }
    for (s, a) in all.iter().zip(live(&all)) {
        if s.op == Opcode::Cast {
            not_pick |= a.1 | s.reads;
        }
    }
    let with = apart(&all, targets);
    let mut left: Vec<u8> = each(used)
        .filter(|&r| at[usize::from(r)].is_none())
        .collect();
    // The engine's own numbers first: a payer stays beside its amount.
    left.sort_by_key(|&r| {
        let near = with[usize::from(r)].count_ones();
        (u16::from(r) >= REGS, core::cmp::Reverse(near))
    });
    let kept = (at[usize::from(PICK)] == Some(PICK) && not_pick & bit(PICK) != 0)
        || (at[0] == Some(0) && not_zero & bit(0) != 0);
    if kept || !place(&left, &with, (not_pick, not_zero), &mut at, &mut 0) {
        return Err(FULL.into());
    }
    if !holds(&all, &at, targets) {
        return Err(LOST.into());
    }
    let to = |r: u8| at[usize::from(r)].unwrap_or(r);
    let mut done = Vec::new();
    for (l, s) in lines.iter_mut().zip(&all) {
        *l = renamed(l, s, &to)?;
        let Some(f) = s.filter.filter(|f| !done.contains(f)) else {
            continue;
        };
        done.push(f);
        let w = words.get_mut(f..).ok_or(FULL)?;
        if let Some(mut x) = Filter::decode(w)
            && named(&x).next().is_some()
        {
            let n = usize::from(x.ops_n);
            for o in x.ops.iter_mut().take(n).filter(|o| o.kind == kind::REG) {
                o.reg = to(o.reg);
            }
            x.encode(w);
        }
    }
    Ok(())
}

/// Line `l` with the registers it names moved `to` their places.
fn renamed(l: &str, s: &Step, to: &dyn Fn(u8) -> u8) -> Result<String, Refusal> {
    let Some((name, rest)) = l.split_once(' ') else {
        return Ok(l.to_owned());
    };
    let set = shown(s.op) == Shown::Set;
    let mut args = Vec::new();
    for (k, a) in rest.split(", ").enumerate() {
        args.push(match part(a) {
            Part::Reg(0) if s.op == Opcode::Follow && k == 2 => "r0".to_owned(),
            Part::Reg(r) if k > 0 || !set => format!("r{}", to(r)),
            Part::Num(ix) if s.op == Opcode::PayCost && k == 1 => format!("#{}", paid(ix, to)?),
            Part::Num(n) if s.op == Opcode::AddCounters && k == 1 => {
                format!("#{}", counter_putter_moved(n, to)?)
            }
            _ => a.to_owned(),
        });
    }
    Ok(format!("{name} {}", args.join(", ")))
}

/// The counter immediate `n` of an `ADD_COUNTERS` with its putting-seat register moved `to` its place.
fn counter_putter_moved(n: u16, to: &dyn Fn(u8) -> u8) -> Result<u16, Refusal> {
    let Some(r) = virtual_putter(n) else {
        return Ok(n);
    };
    let moved = u16::from(to(r)) + 1;
    if moved > (u16::MAX >> gx_prog::op::COUNTER_PUTTER_SHIFT) {
        return Err(FULL.into());
    }
    Ok((n & gx_prog::op::COUNTER_KIND_MASK) | (moved << gx_prog::op::COUNTER_PUTTER_SHIFT))
}

/// The index `ix` of a `PAY_COST` with the registers it names moved `to` their places: with a scale
/// the payer's is the one after it.
fn paid(ix: u16, to: &dyn Fn(u8) -> u8) -> Result<u16, Refusal> {
    let high = (ix >> PAYER_SHIFT) as u8;
    let put =
        |n: u8, mask: u8| ix & !(u16::from(mask) << PAYER_SHIFT) | u16::from(to(n)) << PAYER_SHIFT;
    if ix & PAY_SCALE != 0 {
        let at = high & 7;
        if ix & PAY_PAYER != 0 && to(at + 1) != to(at) + 1 {
            return Err(FULL.into());
        }
        return Ok(put(at, 7));
    }
    Ok(match ix & PAY_PAYER {
        0 => ix,
        _ => put(high & (WIDE - 1), WIDE - 1),
    })
}

/// The register that number `n`, operand `i` of `op`, says the op writes; `None` for a number that says no such thing.
fn written(op: Opcode, (i, slot): (usize, Slot), n: u16) -> Option<Set> {
    match (op, slot) {
        // CR 701.12g: the exchange says in this register whether it was made.
        (Opcode::ExchangeLife, Slot::IndexOr) => Some(bit(gx_prog::op::life_for::unpack(n).0)),
        // CR 608.2c, 701.27, 701.28: a `SET_FACE` probe writes whether it can turn.
        (Opcode::SetFace, Slot::Index) if i == 2 => {
            Some(gx_prog::op::face_can::unpack(n).map_or(0, bit))
        }
        // CR 701.25a: how many cards a surveil kept on top.
        (Opcode::Surveil, Slot::IndexOr) => Some(bit(n as u8)),
        _ => None,
    }
}

/// The registers op `line` reads and those it writes, one bit each, for a check over finished
/// routines. Of an op with no line in [`shown`], those its operands show and [`hidden`] finds.
pub fn uses(line: &str, base: usize, words: &[u32]) -> (u16, u16) {
    let known = (!by_rule(line)).then(|| step(line, base, words));
    let Some(Ok(s)) = known else {
        let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
        let Some(op) = Opcode::from_name(name) else {
            return (0, 0);
        };
        let (mut reads, mut own) = (0, 0);
        for (i, (a, slot)) in rest.split(", ").zip(op.info().slots).enumerate() {
            match (part(a), slot) {
                (Part::Reg(r), Slot::Dst) => own |= bit(r),
                (Part::Reg(r), _) => reads |= bit(r),
                (Part::Num(n), _) => match written(op, (i, slot), n) {
                    Some(w) => own |= w,
                    None => reads |= hidden(op, slot, n).map_or(0, bit) | counters(op, slot, n),
                },
                _ => {}
            }
        }
        return (reads, own);
    };
    let mut own = s.writes();
    // An op that may leave its destination as it was reads it only to keep it.
    let kept = shown(s.op) == Shown::MayWrite && s.op != Opcode::Search;
    let mut reads = if kept { s.reads & !own } else { s.reads };
    // CR 107.1b: the number of times "any amount" is paid is chosen into the scale's register.
    if let (Opcode::PayCost, Part::Num(ix)) = (s.op, s.parts[1])
        && ix & PAY_SCALE != 0
        && ix & super::pay_any::PAY_ANY != 0
    {
        let at = bit((ix >> PAYER_SHIFT) as u8 & 7);
        (reads, own) = (reads & !at, own | at);
    }
    (reads, own)
}

#[cfg(test)]
mod tests {
    use super::{FULL, LOST, fit};

    /// `text` on eight registers.
    fn on_eight(text: &str, targets: u8) -> Result<Vec<String>, String> {
        let mut lines: Vec<String> = text.lines().map(|l| l.trim().to_owned()).collect();
        fit(&mut lines, &mut [], 0, targets).map(|()| lines)
    }

    /// Eight targets that are all read again, and one more register in the middle.
    #[test]
    fn nine_at_once_stay_refused() {
        let ends: String = (0..8).map(|r| format!("DESTROY r{r}\n")).collect();
        let text = format!("LOAD r8, #1\nDRAW ctx.controller, r8\n{ends}RET");
        assert_eq!(on_eight(&text, 8), Err(FULL.to_owned()));
        // With target 0 done first its register is free (CR 608.2h).
        let text = format!(
            "DESTROY r0\nLOAD r8, #1\nDRAW ctx.controller, r8\n{}RET",
            &ends[11..]
        );
        let done = on_eight(&text, 8).expect("fits");
        assert_eq!(done[1], "LOAD r0, #1");
        assert_eq!(done[2], "DRAW ctx.controller, r0");
    }

    /// The place of a target is not given away while a spell that has left still reads it.
    #[test]
    fn a_spell_that_leaves_early_keeps_its_targets() {
        let ends: String = (1..8).map(|r| format!("DESTROY r{r}\n")).collect();
        let text =
            format!("DESTROY r0\nEXILE ctx.self\nLOAD r8, #1\nDRAW ctx.controller, r8\n{ends}RET");
        assert_eq!(on_eight(&text, 8), Err(FULL.to_owned()));
    }

    /// The set a pick goes to is a number, not a register, and stays.
    #[test]
    fn the_number_of_a_set_is_no_register() {
        let text = "LOAD r9, #1\nCHOOSE_OBJ r1, #0, r9\nMOVE_SET s1, #3, #2\nRET";
        let done = on_eight(text, 0).expect("fits");
        assert_eq!(done[1], "CHOOSE_OBJ r1, #0, r7");
        assert_eq!(done[2], "MOVE_SET s1, #3, #2");
    }

    /// The register a payer is in is named by the payment's index and moves with it.
    #[test]
    fn the_payer_of_a_cost_moves_with_its_register() {
        let index = |r: u16| super::PAY_PAYER | r << super::PAYER_SHIFT;
        let text = format!(
            "GET r9, r0, #4\nPAY_COST r10, #{}, #0\nRETURN_ r10",
            index(9)
        );
        assert_eq!(on_eight(&text, 1), Err(FULL.to_owned()));
        let text = format!("GET r9, r0, #4\nPAY_COST r10, #{}, #0\nRET", index(9));
        let done = on_eight(&text, 1).expect("fits");
        let at: u16 = done[0][5..6].parse().expect("a register");
        assert!(
            done[1].ends_with(&format!(", #{}, #0", index(at))),
            "{done:?}"
        );
    }

    /// A register that only an op's number names is refused, and the check over finished routines
    /// counts it as read.
    #[test]
    fn a_register_named_by_a_code_is_refused() {
        let text = |code: u16| {
            format!(
                "LOAD r9, #3\nLOAD r10, #4\nADD_COUNTERS r9, #1, r10\nSET_OP s0, s0, #{code}\nRET"
            )
        };
        for code in [6 + 9, 22 + 9] {
            assert_eq!(on_eight(&text(code), 1), Err(FULL.to_owned()));
        }
        // The source, and what sets have in common, name none.
        for code in [4, 5] {
            assert!(on_eight(&text(code), 1).is_ok());
        }
        assert_eq!(super::uses("SET_OP s0, s0, #9", 0, &[]).0, super::bit(3));
        assert_eq!(super::uses("SET_OP s0, s0, #25", 0, &[]).0, super::bit(3));
    }

    /// The scale of a payment has room for a register of the engine only.
    #[test]
    fn a_scale_in_a_ninth_register_is_refused() {
        use super::super::pay::scale_by;
        let seven = super::PAY_SCALE | 7 << super::PAYER_SHIFT;
        assert_eq!(scale_by(7), Ok(seven));
        assert_eq!(scale_by(8), Err(FULL.to_owned()));
    }

    /// Wrong compile: what a loop reads again is free at its end. The check over the finished
    /// routine finds it.
    #[test]
    fn a_register_freed_early_is_found() {
        // `r9` holds a number over the whole loop, and the last op of the loop takes a new one.
        let text = "LOAD r9, #3\nFOR_EACH_SEAT r8, #0, #8\nDRAW r8, r9\nLOAD r10, #1\n\
                    LOAD r11, #2\nDRAW r8, r10\nDRAW r8, r11\nNEXT #1\nRET";
        assert!(on_eight(text, 6).is_ok());
        crate::toggle::with(Some("loop-register-freed"), || {
            assert_eq!(on_eight(text, 6), Err(LOST.to_owned()));
        });
    }

    /// `FOLLOW` writes `dst` and (when non-`r0`) `Slot::Other`, leaves `r0` literal in
    /// `Slot::Other`, never assigns `r0` to a real second destination, and tracks an immediate pc.
    #[test]
    fn follow_fits_with_r0_second_dst_and_jump() {
        let text = "FOLLOW r8, #65534, r0\nMOVE r8, #2, #0\nRET";
        let done = on_eight(text, 1).expect("fits with r0 sentinel");
        assert!(done[0].ends_with(", #65534, r0"), "{done:?}");

        let text = "FOLLOW r8, #65534, r9\nMOVE r8, #2, #0\nMOVE r9, #2, #0\nRET";
        let done = on_eight(text, 0).expect("fits with two destinations");
        assert!(
            !done[0].ends_with(", r0"),
            "dst2 must never map to r0: {done:?}"
        );
        let parts: Vec<&str> = done[0].split(", ").collect();
        let d1 = parts[0].strip_prefix("FOLLOW ").expect("FOLLOW");
        assert_ne!(d1, parts[2], "dst and dst2 must be distinct: {done:?}");

        let text = "FOLLOW r8, #65534, #3\nMOVE r8, #2, #0\nRET\nFOLLOW r8, #65534, r9\nMOVE r8, #2, #0\nMOVE r9, #2, #0\nRET";
        let done = on_eight(text, 0).expect("fits with jump target");
        assert!(done[0].ends_with(", #3"), "{done:?}");
    }

    /// A count of what happened this turn shows both its registers.
    #[test]
    fn a_tally_moves_with_its_registers() {
        let done = on_eight(
            "FOR_EACH_SEAT r8, #0, #4\nGET_TALLY r9, r8, #1\nDRAW r8, r9\nNEXT #0\nRET",
            0,
        );
        let done = done.expect("fits");
        let at = done[0][14..16].to_owned();
        assert!(done[1].ends_with(&format!(", {at}, #1")), "{done:?}");
        assert!(
            !done[1].starts_with(&format!("GET_TALLY {at},")),
            "{done:?}"
        );
        assert!(done[2].starts_with(&format!("DRAW {at}, ")), "{done:?}");
    }

    /// The register the filter of a hand pick compares with moves in the filter's words too.
    #[test]
    fn the_filter_of_a_hand_pick_moves_with_its_register() {
        use super::{Filter, kind};
        let mut f = Filter::ANY;
        (f.ops_n, f.ops[0].kind, f.ops[0].reg) = (1, kind::REG, 9);
        let mut words = [0; 64];
        assert_ne!(f.encode(&mut words), 0);
        let text = [
            "LOAD r9, #3",
            "LOAD r8, #1",
            "CHOOSE_HAND r0, #2, r8",
            "RET",
        ];
        let mut lines = text.map(str::to_owned);
        fit(&mut lines, &mut words, 2, 0).expect("fits");
        let at: u8 = lines[0][6..7].parse().expect("a register");
        assert!(
            at < 8 && !lines[2].ends_with(&format!("r{at}")),
            "{lines:?}"
        );
        assert_eq!(Filter::decode(&words).map(|f| f.ops[0].reg), Some(at));
    }

    /// The number of a hand pick is a filter's while it is written as one, else maybe a rule's.
    #[test]
    fn a_hand_pick_by_a_rule_is_told_from_one_by_a_filter() {
        for (line, rule) in [
            ("CHOOSE_HAND r1, #@F0, r9", false),
            ("CHOOSE_HAND r1, #0, r9", false),
            ("CHOOSE_HAND r1, #156, r9", true),
            ("CHOOSE_OBJ r1, #156, r9", false),
        ] {
            assert_eq!(super::by_rule(line), rule, "{line}");
        }
    }

    /// The putting-seat register packed into `ADD_COUNTERS` moves with its register.
    #[test]
    fn add_counters_putter_register_moves_with_fit() {
        use gx_prog::op::{COUNTER_KIND_MASK, COUNTER_PUTTER_SHIFT, counter_putter};
        let imm = 1u16 | ((9u16 + 1) << COUNTER_PUTTER_SHIFT);
        let text =
            format!("LOAD r9, ctx.controller\nLOAD r8, #2\nADD_COUNTERS r0, #{imm}, r8\nRET");
        let done = on_eight(&text, 1).expect("fits");
        let seat: u8 = done[0]
            .strip_prefix("LOAD r")
            .and_then(|s| s.split_once(','))
            .and_then(|(r, _)| r.parse().ok())
            .expect("seat register");
        let moved: u16 = done[2]
            .split(", ")
            .nth(1)
            .and_then(|s| s.strip_prefix('#'))
            .and_then(|s| s.parse().ok())
            .expect("counter imm");
        assert!(seat < 8, "{done:?}");
        assert_eq!(counter_putter(moved), Some(seat), "{done:?}");
        assert_eq!(moved & COUNTER_KIND_MASK, 1, "{done:?}");
    }
}
