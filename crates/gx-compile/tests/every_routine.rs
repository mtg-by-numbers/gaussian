//! Every compiled routine of the pinned release, walked along each of its paths. Two checks:
//!
//! - no register is read on a path that has not written it, unless it holds a target
//!   (`gx_compile::routine::fit`; CR 608.2h). A register that still holds an older value passes;
//! - a set that `COLLECT_NEXT` armed is not read once two batches may have passed: the first may
//!   have done nothing (a dead object, an empty set), and then the mark is still armed and takes in
//!   what the second one moves (CR 608.2c).
//!
//! The second check lets a loop pass that the ops show to run once: over a set that one pick of one
//! object filled, and over the one object an event names. Such a loop has no second batch.

gx_alloc::install!();

use gx_compile::layout::Row;
use gx_compile::routine::fit;
use gx_front::{lower, ogram};
use gx_prog::delayed;
use gx_prog::filter::{Filter, atom, values};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode, Slot, choose_hand};
use std::collections::BTreeSet;

/// A routine: its ops, how many constants stand before its filter words, those words, its targets.
struct Routine<'a> {
    ops: Vec<Instr>,
    base: usize,
    words: &'a [u32],
    targets: usize,
    /// It is a trigger's whose event names one object.
    one: bool,
}

impl<'a> Routine<'a> {
    fn new(ops: &[Op], base: usize, words: &'a [u32], targets: usize) -> Self {
        let ops = ops.iter().map(|&o| Instr::decode(o).expect("an op"));
        Routine {
            ops: ops.collect(),
            base,
            words,
            targets,
            one: false,
        }
    }

    /// The constant an operand names, past the mana words.
    fn word(&self, a: Arg) -> Option<u32> {
        match a {
            Arg::Const(k) => self.words.get(usize::from(k).checked_sub(self.base)?).copied(),
            Arg::Imm(n) => Some(u32::from(n)),
            _ => None,
        }
    }

    fn filter(&self, a: Arg) -> Option<Filter> {
        let Arg::Imm(n) = a else { return None };
        Filter::decode(self.words.get(usize::from(n).checked_sub(self.base)?..)?)
    }

    /// Whether the loop at `head` runs at most once.
    fn once(&self, head: usize) -> bool {
        let [_, over, _] = self.ops[head].args;
        match self.ops[head].op {
            // CR 603.2c: but for "one or more", a trigger's event names one object.
            Opcode::ForEachObj => {
                let named = |f: Filter| f.atoms.iter().any(|a| a.kind == atom::EVENT_GROUP);
                self.one && self.filter(over).is_some_and(named)
            }
            // CR 608.2d: the last op that filled the set is a pick of one object at most.
            Opcode::ForEachIn => {
                let Arg::Imm(set) = over else { return false };
                let into = (0..head).rev().find(|&p| self.fills(p, set));
                into.is_some_and(|p| self.picks_one(p))
            }
            _ => false,
        }
    }

    /// Whether op `pc` writes set `set`.
    fn fills(&self, pc: usize, set: u16) -> bool {
        let i = &self.ops[pc];
        match (i.op, i.args[0]) {
            (Opcode::ChooseObj | Opcode::ChooseHand, Arg::Reg(r)) => u16::from(r) == set,
            (Opcode::ChooseObjs | Opcode::Search | Opcode::Manifest, _) => true,
            (Opcode::ForEachIn | Opcode::MoveSet, _) => false,
            (Opcode::CollectNext, Arg::Imm(n)) => {
                n & 0x07 == set || n & 0x40 != 0 && (n & 0x07) + 1 == set
            }
            (op, Arg::Imm(n)) => op.info().slots[0] == Slot::Set && n == set,
            _ => false,
        }
    }

    /// Whether the pick at `pc` takes one object at most, from one player.
    fn picks_one(&self, pc: usize) -> bool {
        let i = &self.ops[pc];
        let who = i.args[2];
        match (i.op, who) {
            // The count is above the seat: a bare seat asks for one.
            (Opcode::ChooseObj, Arg::Ctx(_)) => true,
            (Opcode::ChooseHand, Arg::Reg(r)) => {
                let set = |k: &Instr| k.args[0] == Arg::Reg(r);
                let from = self.ops[..pc].iter().rev().find(|k| set(k));
                from.filter(|k| k.op == Opcode::Add)
                    .and_then(|k| self.word(k.args[2]))
                    .is_some_and(|w| choose_hand::unpack(w).2 <= 1)
            }
            _ => false,
        }
    }

    /// Where the routine goes after op `pc`.
    fn next(&self, pc: usize) -> Vec<usize> {
        let to = |a: Arg| match a {
            Arg::Imm(n) => usize::from(n),
            _ => panic!("a jump without a place"),
        };
        let i = &self.ops[pc];
        let mut out = match i.op {
            Opcode::Ret | Opcode::Return => vec![],
            Opcode::Jump => vec![to(i.args[0])],
            Opcode::JumpIf | Opcode::JumpIfNot => vec![pc + 1, to(i.args[1])],
            Opcode::ForEachObj | Opcode::ForEachSeat | Opcode::ForEachIn => {
                vec![pc + 1, to(i.args[2])]
            }
            Opcode::Next if self.once(to(i.args[0])) => vec![pc + 1],
            Opcode::Next => vec![pc + 1, to(i.args[0]) + 1],
            _ => vec![pc + 1],
        };
        out.retain(|&n| n < self.ops.len());
        out
    }

    /// Follows every path from op `from` with a state: `step` says which one may follow an op, and
    /// where.
    fn walk<S: Copy + Ord>(
        &self,
        from: usize,
        s: S,
        mut step: impl FnMut(usize, S) -> Vec<(usize, S)>,
    ) {
        let mut seen = BTreeSet::new();
        let mut todo = vec![(from, s)];
        while let Some((pc, s)) = todo.pop() {
            if pc < self.ops.len() && seen.insert((pc, s)) {
                todo.extend(step(pc, s));
            }
        }
    }

    /// `s` at every place after op `pc`.
    fn on<S: Copy>(&self, pc: usize, s: S) -> impl Iterator<Item = (usize, S)> {
        self.next(pc).into_iter().map(move |n| (n, s))
    }

    /// The first op that reads a register no op before it wrote, on some path. Such a register is 0
    /// (CR 608.2c: nothing was counted), so a comparison may read it, and `SUB r, r, r` is that 0.
    fn unwritten(&self) -> Option<usize> {
        let of = |i: &Instr| fit::uses(&i.to_string(), self.base, self.words);
        let all: Vec<(u16, u16)> = self.ops.iter().map(of).collect();
        let mut bad = None;
        let targets = (0..self.targets).fold(0u16, |s, r| s | 1 << r);
        // The registers written, and those known to hold 0.
        self.walk(0, (targets, !targets), |pc, (written, zero)| {
            let (reads, own) = all[pc];
            let i = &self.ops[pc];
            let nothing = match i.op {
                Opcode::Eq | Opcode::Ne | Opcode::Lt | Opcode::Le => true,
                Opcode::Sub => i.args[0] == i.args[1] && i.args[1] == i.args[2],
                _ => false,
            };
            if reads & !written != 0 && !nothing {
                bad = Some(bad.map_or(pc, |b: usize| b.min(pc)));
                return vec![];
            }
            let cleared = i.op == Opcode::Load && i.args[1] == Arg::Imm(0);
            let next = (written | own, if cleared { zero | own } else { zero & !own });
            let is_zero = matches!(i.args[0], Arg::Reg(r) if zero >> r & 1 != 0);
            let mut to: Vec<_> = self.on(pc, next).collect();
            match i.op {
                Opcode::JumpIf if is_zero => to.retain(|t| t.0 == pc + 1),
                Opcode::JumpIfNot if is_zero => {
                    to.remove(0);
                }
                _ => {}
            }
            to
        });
        bad
    }

    /// Whether op `pc` may read set `set`.
    fn reads_set(&self, pc: usize, set: u16) -> bool {
        let i = &self.ops[pc];
        let [a, b, c] = i.args.map(|a| match a {
            Arg::Imm(n) => Some(n),
            _ => None,
        });
        let is = |x: Option<u16>| x == Some(set);
        match i.op {
            Opcode::SetOp => is(b) && c != Some(0) || is(a) && !matches!(c, Some(0 | 1)),
            // Written, not read.
            Opcode::SetAdd | Opcode::TakeTop | Opcode::LinkedSet | Opcode::CollectNext => false,
            Opcode::AddEffect => {
                a.is_some_and(|a| a & gx_compile::effects::LIVE_SCOPE == 0 && a >> 8 & 0xF == set + 1)
            }
            // CR 603.7c: the objects a delayed trigger keeps, named in the key of a card's or of an
            // engine routine's (`gx-core` `exec::effect::delay::HELD_ENGINE`).
            Opcode::Delay if is_program(b) => c.is_some_and(|k| {
                let held = k & (delayed::HELD | delayed::NAMED) == delayed::HELD;
                held && k >> delayed::HELD_SHIFT & 7 == set
            }),
            Opcode::Delay => c.is_some_and(|k| k >> 15 != 0 && k >> 12 & 7 == set),
            Opcode::CountDistinct => c
                .and_then(values::read)
                .is_some_and(|v| v.set.map(u16::from) == Some(set)),
            // A pick among a set's objects.
            Opcode::ChooseHand => i.args[0] == Arg::Reg(set as u8),
            op => {
                let slots = op.info().slots;
                [a, b, c].iter().zip(slots).any(|(x, s)| s == Slot::Set && is(*x))
            }
        }
    }

    /// The first op that may read a set with the wrong objects in it, the op that armed it, and why.
    fn armed_wrong(&self) -> Option<(usize, usize, &'static str)> {
        let mut bad = None;
        for (arm, i) in self.ops.iter().enumerate() {
            let (Opcode::CollectNext, Arg::Imm(raw)) = (i.op, i.args[0]) else {
                continue;
            };
            // Bit 6: the tokens an effect adds go to the next set.
            let second = (raw & 0x40 != 0).then_some((raw & 0x07) + 1);
            for set in [Some(raw & 0x07), second].into_iter().flatten() {
                self.walk(arm + 1, Mark::default(), |pc, m| {
                    let why = match m {
                        _ if !self.reads_set(pc, set) => None,
                        Mark { moves: 2, .. } => Some("a second batch"),
                        Mark { lost: true, .. } => Some("a batch that moved nothing"),
                        _ => None,
                    };
                    if let Some(why) = why {
                        bad = bad.or(Some((pc, arm, why)));
                        return vec![];
                    }
                    let after = self.marked(pc, set, m);
                    after.into_iter().flat_map(|m| self.on(pc, m)).collect()
                });
            }
        }
        bad
    }

    /// The mark `m` of set `set` after op `pc`: what may follow, nothing once the set is new.
    fn marked(&self, pc: usize, set: u16, mut m: Mark) -> Vec<Mark> {
        use gx_prog::op::spec::EventKind as K;
        let i = &self.ops[pc];
        let op = i.op;
        let emits = op.info().emits;
        match (op, i.args) {
            (Opcode::CollectNext, [Arg::Imm(raw), ..]) => {
                let split = raw & 0x40 != 0;
                m.off = true;
                let own = raw & 0x07;
                return if set == own || split && set == own + 1 {
                    vec![]
                } else {
                    vec![m]
                };
            }
            // CR 608.2c: copied from another set, or emptied.
            (Opcode::SetOp, [Arg::Imm(to), _, Arg::Imm(0 | 1)]) if to == set => return vec![],
            // These arm a set of their own and take the mark back.
            (Opcode::MoveSet, [Arg::Imm(from), ..]) if from == set => return vec![],
            (Opcode::MoveSet, _) => {
                m.off = true;
                return vec![m];
            }
            // It speaks of what a later op puts onto the battlefield, and moves nothing itself.
            (Opcode::EnterAttacking, [_, _, Arg::Imm(_)]) => return vec![m],
            (Opcode::BatchOpen, _) => {
                (m.open, m.moved, m.other) = (true, false, false);
                return vec![m];
            }
            (Opcode::BatchClose, _) => {
                match (m.moved, m.other) {
                    (true, _) => m.mover(1),
                    (false, true) => m.idle(),
                    _ => {}
                }
                (m.open, m.moved, m.other) = (false, false, false);
                return vec![m];
            }
            _ => {}
        }
        let answers = K::FrameSet.mask() | K::ChoiceMade.mask();
        let moves = emits & (K::ZoneMove.mask() | K::Draw.mask()) != 0;
        let mut out = Vec::new();
        if moves && m.open {
            out.push(Mark { moved: true, ..m });
        } else if moves {
            // CR 121.2: cards are drawn one at a time, each in its own batch.
            let many = op == Opcode::Draw && i.args[1] != Arg::Imm(1);
            let mut n = m;
            n.mover(1 + u8::from(many));
            out.push(n);
        }
        // These may do something and move nothing.
        let may = [Opcode::Surveil, Opcode::PayCost, Opcode::Counter].contains(&op);
        if !moves || may {
            if emits & !answers != 0 && m.open {
                m.other = true;
            } else if emits & !answers != 0 {
                m.idle();
            }
            m.off |= op == Opcode::FightEach;
            out.push(m);
        }
        out
    }
}

/// What became of the mark `COLLECT_NEXT` left: the engine takes the objects the next batch moves
/// into the set, and the mark stays while no batch comes.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Mark {
    /// The batches that may have moved an object since (2: two or more).
    moves: u8,
    /// A batch that moves nothing may have used it up.
    spent: bool,
    /// Used up, and then objects moved that the set misses.
    lost: bool,
    /// Another op took it back.
    off: bool,
    /// Inside a batch, which so far may have moved an object, or done something else.
    open: bool,
    moved: bool,
    other: bool,
}

impl Mark {
    fn mover(&mut self, n: u8) {
        if !self.off {
            self.lost |= self.spent;
            self.moves = (self.moves + n).min(2);
        }
    }

    fn idle(&mut self) {
        self.spent |= self.moves == 0 && !self.off;
    }
}

/// One table for every card, holding every lowered card's name, as the
/// census's (CR 201.4).
fn names(lowered: &[lower::Lowered]) -> gx_compile::filter::Subtypes {
    let st = gx_compile::filter::Subtypes::default();
    st.set_card_names(lowered.iter().enumerate().map(|(i, l)| (l.name.as_str(), i as u16 + 1)));
    st
}

/// One lowered card through the census's compile path: every face, Class
/// levels, Case marks, the names in `st`.
fn rows_of(l: &lower::Lowered, st: &gx_compile::filter::Subtypes) -> Result<Vec<Row>, String> {
    let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let levels: Vec<gx_compile::class::ClassBar> = l
        .levels
        .iter()
        .map(|lv| gx_compile::class::ClassBar {
            cost: lv.cost,
            first: lv.first,
        })
        .collect();
    let case = l.case.map(|m| gx_compile::case::CaseBar {
        to_solve: m.to_solve,
        solved_first: m.solved_first,
    });
    gx_compile::layout::compile_lowered(&faces, l.layout, &levels, case, st)
        .map_err(|k| k.to_string())
}

/// Whether `DELAY`'s filter operand says that the row is the card's own.
fn is_program(filter: Option<u16>) -> bool {
    filter.is_some_and(delayed::is_program)
}

/// Every routine of a compiled face, with its name in it.
fn routines(row: &Row) -> Vec<(String, Routine<'_>)> {
    let mut all = vec![(
        "spell".to_owned(),
        Routine::new(&row.ops, row.adds.len(), &row.words, row.targets.len()),
    )];
    for (i, a) in row.abilities.iter().enumerate() {
        let r = Routine::new(&a.ops, a.adds.len(), &a.words, a.targets.len());
        all.push((format!("ability {i}"), r));
    }
    for (i, t) in row.triggers.iter().enumerate() {
        let mut r = Routine::new(&t.ops, t.adds.len(), &t.words, t.targets.len());
        r.one = !t.batch;
        all.push((format!("trigger {i}"), r));
    }
    all
}

#[test]
fn every_read_of_every_routine_has_its_write() {
    let Some(dir) = ogram::default_dir() else {
        println!("routines: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let lowered = lower::cached_shared(&rel).expect("the faces decode");
    let st = names(&lowered);
    let mut n = 0;
    let (mut unwritten, mut armed, mut lost) = (Vec::new(), Vec::new(), Vec::new());
    for l in lowered.iter() {
        st.next_judged();
        let id = &l.oracle_id;
        let rows = match rows_of(l, &st) {
            Ok(rows) => rows,
            Err(e) => {
                lost.extend((e == fit::LOST).then(|| id.clone()));
                continue;
            }
        };
        for (f, row) in rows.iter().enumerate() {
            for (at, r) in routines(row) {
                n += 1;
                if let Some(pc) = r.unwritten() {
                    unwritten.push(format!("{id} face {f} {at}, op {pc}: {}", r.ops[pc]));
                }
                if let Some((pc, arm, why)) = r.armed_wrong() {
                    let op = &r.ops[pc];
                    armed.push(format!("{id} face {f} {at}, op {pc}: {op}, armed at {arm}, {why}"));
                }
            }
        }
    }
    println!("routines: {n}");
    assert!(n > 0, "no routine compiled");
    assert!(lost.is_empty(), "registers mapped wrong: {lost:#?}");
    assert!(unwritten.is_empty(), "read before any write: {unwritten:#?}");
    assert!(armed.is_empty(), "a set read after the wrong batch: {armed:#?}");
}

/// The first check finds a register that only one of two paths writes, and one that a loop which
/// may run no turn writes; a target, a known 0 and a comparison with nothing counted pass.
#[test]
fn the_check_of_registers_can_fail() {
    let bad = |text: &str, targets: usize| {
        let ops = gx_compile::routine::assemble_text(text).expect("assembles");
        Routine::new(&ops, 0, &[], targets).unwritten()
    };
    let one = "JUMP_IF ctx.x, #2\nLOAD r1, #3\nDRAW ctx.controller, r1\nRET";
    assert_eq!(bad(one, 0), Some(2));
    let turn = "FOR_EACH_SEAT r0, #0, #3\nLOAD r1, #3\nNEXT #0\nDRAW ctx.controller, r1\nRET";
    assert_eq!(bad(turn, 0), Some(3));
    assert_eq!(bad("DESTROY r1\nRET", 1), Some(0));
    assert_eq!(bad("DESTROY r1\nRET", 2), None);
    let zero = "LOAD r0, #0\nJUMP_IF r0, #3\nLOAD r1, #1\nDRAW ctx.controller, r1\nRET";
    assert_eq!(bad(zero, 0), None);
    let none = "JUMP_IF ctx.x, #2\nLOAD r1, #3\nEQ r2, r1, #0\nRET";
    assert_eq!(bad(none, 0), None);
}

/// Seven small routines: the second check finds the five wrong ones and no other.
#[test]
fn the_check_of_armed_sets_can_fail() {
    let wrong = |text: &str| {
        let ops = gx_compile::routine::assemble_text(text).expect("assembles");
        Routine::new(&ops, 0, &[], 0).armed_wrong().map(|b| b.2)
    };
    let token = "CREATE_TOKEN r2, #0, ctx.controller\n";
    let (second, nothing) = (Some("a second batch"), Some("a batch that moved nothing"));
    let read = "COUNT_SET r2, #0, #0\nRET";
    let lost = "COLLECT_NEXT #0\nDEAL_DAMAGE ctx.self, r0, r2\nEXILE r0\n";
    assert_eq!(wrong(&format!("{lost}DELAY #8, #32768, #132\nRET")), nothing);
    let lost = "COLLECT_NEXT #0\nBATCH_OPEN\nADD_COUNTERS r0, #1, #1\nBATCH_CLOSE\nEXILE r0\n";
    assert_eq!(wrong(&format!("{lost}{read}")), nothing);
    let both = "COLLECT_NEXT #0\nBATCH_OPEN\nADD_COUNTERS r0, #1, #1\nEXILE r0\nBATCH_CLOSE\n";
    assert_eq!(wrong(&format!("{both}{read}")), None);
    assert_eq!(wrong(&format!("COLLECT_NEXT #0\nDRAW ctx.controller, #2\n{read}")), second);
    assert_eq!(wrong(&format!("COLLECT_NEXT #0\nMILL ctx.controller, #2\n{read}")), None);
    let extra = "COUNT_SET r2, #1, #0\nRET";
    assert_eq!(wrong(&format!("COLLECT_NEXT #64\n{token}{token}{extra}")), second);
    let gain = "GAIN_LIFE ctx.controller, #2\n";
    assert_eq!(wrong(&format!("COLLECT_NEXT #64\n{gain}{token}{extra}")), nothing);
}
