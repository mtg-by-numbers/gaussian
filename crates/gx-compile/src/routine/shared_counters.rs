//! `gx-compile::routine::counters_on::shared`: numbers of counters chosen for several objects, and then all of them
//! put on, or moved, in one event (`Effect::SharedCounters`, `Effect::PickedCounters` with several objects at one
//! end; CR 608.2d, 608.2f, 122.5).
//!
//! The numbers wait in set registers ([`Numbers`]): set `k` holds the objects whose number has bit `k`. They are part
//! of the `Resolve` frame, so an undo, a save and an object that leaves need nothing of their own (CR 400.7, 800.4a).
//!
//! | Step | Ops | CR |
//! |---|---|---|
//! | onto several: the objects first, of those a counter can be put on, at most one for each counter | `SET_OP s, s, #0x100 + kind`, `CHOOSE_HAND` among them | 608.2d, 122.5 |
//! | the number of each pick: of a total one at least, leaving one for each later pick, and the last takes the rest unasked; of "any number" from 0 to all there are | `COUNT_SET rest`, `SUB rest, rest, #1`, `SUB n, left, rest`, `CHOOSE_VALUE n, #CHOICE_NUMBER`, `SET_ADD picks, o, #1` | 107.1, 601.2d, 608.2d |
//! | the number of the last pick stays in a register, however large | `LOAD left, n` | 608.2d |
//! | off several: the number of each object with a counter, from 0 to all it has | `COUNT_COUNTERS n`, `CHOOSE_VALUE n` | 107.1, 122.5 |
//! | then one batch over the objects with a number | `ADD_COUNTERS` or `MOVE_COUNTERS` | 608.2f, 122.5 |
//!
//! Any other object holds at most 63 in six sets, 31 in five. More than that is never cut: a question that could be
//! answered with more is one the engine stops at (`ExecError::Number`, a counted stall).

use super::super::attach::members;
use super::super::sacrifice::{MAX_SET, free_set, names_set};
use super::super::{Compiled, Refusal, Text, amount, each_obj, mill_this_way};
use super::counter;
use gx_ir::effect::{Counter, SharedCounters};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_prog::op::{ANY_MOST, CHOICE_NUMBER, COUNT_IN, NUMBER_MOST, choose_hand};

/// The set registers that keep a number for each object, lowest bit first.
pub(in crate::routine) struct Numbers(Vec<u8>);

impl Numbers {
    /// Those no line names yet: six, or five beside the picks; emptied, since a step may run again.
    fn new(t: &mut Text<'_>) -> Result<Self, Refusal> {
        let free: Vec<u8> = (0..MAX_SET).filter(|&i| !names_set(t, i)).collect();
        if free.len() < 5 {
            return Err("engine:chosen numbers beside a set register".into());
        }
        for s in &free {
            t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        }
        Ok(Self(free))
    }

    /// The largest number of one object.
    fn most(&self) -> u16 {
        (1 << self.0.len()) - 1
    }

    /// Asks for a number from `lo` to the one in `r.n`, or stops the game at one that couldn't be kept: the
    /// word of a number past [`Self::most`] is more than 16 bits long. The last object's, when `rest`
    /// holds 0, is kept in a register, and may be any that a question offers.
    fn ask(&self, r: &Regs, (lo, rest): (u16, Option<u8>), lines: &mut Vec<String>) {
        let (n, b, most) = (r.n, r.bit, self.most());
        lines.push(format!("LE r{b}, r{n}, #{most}"));
        if let Some(rest) = rest {
            let asks = lines.len() + 6;
            lines.push(format!("JUMP_IF r{b}, #{asks}"));
            lines.push(format!("JUMP_IF r{rest}, #{}", asks - 2));
            lines.push(format!("LE r{b}, r{n}, #{ANY_MOST}"));
        }
        let at = lines.len();
        lines.push(format!("JUMP_IF r{b}, #{}", at + 3));
        lines.push(format!(
            "MUL r{n}, r{n}, #{}",
            0x1_0000_u32.div_ceil(u32::from(most) + 1)
        ));
        lines.push(format!("JUMP #{}", at + 5));
        lines.push(format!("MUL r{n}, r{n}, #256"));
        lines.push(format!("ADD r{n}, r{n}, #{lo}"));
        lines.push(format!(
            "CHOOSE_VALUE r{n}, #{CHOICE_NUMBER}, ctx.controller"
        ));
    }

    /// Keeps `r.n` for object `o`; `r.n` is used up.
    fn keep(&self, o: &str, r: &Regs, lines: &mut Vec<String>) {
        let (n, b) = (r.n, r.bit);
        for (k, s) in self.0.iter().enumerate().rev() {
            let end = lines.len() + if k == 0 { 2 } else { 4 };
            if k == 0 {
                lines.push(format!("JUMP_IF_NOT r{n}, #{end}"));
                lines.push(format!("SET_ADD s{s}, {o}, #0"));
            } else {
                lines.push(format!("LE r{b}, #{}, r{n}", 1 << k));
                lines.push(format!("JUMP_IF_NOT r{b}, #{end}"));
                lines.push(format!("SET_ADD s{s}, {o}, #0"));
                lines.push(format!("SUB r{n}, r{n}, #{}", 1 << k));
            }
        }
    }

    /// Reads the number of `o` back into `r.n`.
    fn read(&self, o: &str, r: &Regs, lines: &mut Vec<String>) {
        let (n, b) = (r.n, r.bit);
        lines.push(format!("LOAD r{n}, #0"));
        for (k, s) in self.0.iter().enumerate() {
            lines.push(format!("IN_SET r{b}, s{s}, {o}"));
            if k > 0 {
                lines.push(format!("MUL r{b}, r{b}, #{}", 1 << k));
            }
            lines.push(format!("ADD r{n}, r{n}, r{b}"));
        }
    }
}

/// The votes for objects, one number each (CR 701.38a): each pass of a loop over the votes adds one.
impl Numbers {
    /// No votes yet. A player may have more votes than one (CR 701.38d); a number has room for 31, and a vote past
    /// them stops the game. The registers are side by side up to the last, for [`Self::told`].
    pub(in crate::routine) fn votes(t: &mut Text<'_>) -> Result<Self, Refusal> {
        let all = Self::new(t)?;
        if all
            .0
            .first()
            .is_none_or(|&first| !(first..MAX_SET).eq(all.0.iter().copied()))
        {
            return Err("engine:votes beside a set register".into());
        }
        Ok(all)
    }

    /// `mode` of the pick that is a vote: its player is told the votes so far (CR 101.4b).
    pub(in crate::routine) fn told(&self, mode: u8) -> u8 {
        choose_hand::counted(mode, self.0.first().copied().unwrap_or(0))
    }

    /// One more vote for each object of set register `s`.
    pub(in crate::routine) fn vote(
        &self,
        s: u8,
        c: &mut Compiled,
        t: &mut Text<'_>,
    ) -> Result<(), Refusal> {
        let mark = t.next;
        let r = regs(t)?;
        mill_this_way::each_in(s, None, false, c, t, |o, lines| {
            self.read(o, &r, lines);
            lines.push(format!("ADD r{0}, r{0}, #1", r.n));
            for s in &self.0 {
                lines.push(format!("SET_ADD s{s}, {o}, #1"));
            }
            self.keep(o, &r, lines);
        })?;
        t.release(mark, c);
        Ok(())
    }

    /// Set register `s` becomes the objects with the most votes, none without a vote.
    pub(in crate::routine) fn most_votes(
        &self,
        s: u8,
        c: &mut Compiled,
        t: &mut Text<'_>,
    ) -> Result<(), Refusal> {
        let mark = t.next;
        let r = regs(t)?;
        let best = t.reg()?;
        t.lines.push(format!("LOAD r{best}, #0"));
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        for one in &self.0 {
            t.lines.push(format!("SET_OP s{s}, s{one}, #2"));
        }
        // Wrong compile (scenario mutant `ObjectVotesNotCounted`): whatever got a vote is kept.
        if !crate::toggle::on("object-votes-not-counted") {
            mill_this_way::each_in(s, None, false, c, t, |o, lines| {
                self.read(o, &r, lines);
                lines.push(format!("MAX r{best}, r{best}, r{}", r.n));
            })?;
            mill_this_way::each_in(s, None, false, c, t, |o, lines| {
                self.read(o, &r, lines);
                lines.push(format!("LT r{}, r{}, r{best}", r.bit, r.n));
                lines.push(format!("JUMP_IF_NOT r{}, #{}", r.bit, lines.len() + 2));
                lines.push(format!("SET_ADD s{s}, {o}, #1"));
                // Wrong compile (scenario mutant `ObjectVoteTieIsBroken`): the first of a tie is kept alone.
                if crate::toggle::on("object-vote-tie-is-broken") {
                    lines.push(format!("LE r{0}, r{best}, r{1}", r.bit, r.n));
                    lines.push(format!("ADD r{best}, r{best}, r{}", r.bit));
                }
            })?;
        }
        t.release(mark, c);
        Ok(())
    }
}

/// The registers of a body: the number of one object, and one bit of it.
struct Regs {
    n: u8,
    bit: u8,
}

fn regs(t: &mut Text<'_>) -> Result<Regs, Refusal> {
    Ok(Regs {
        n: t.reg()?,
        bit: t.reg()?,
    })
}

fn moves(from: &str, to: &str, id: u8, n: u8) -> String {
    let word = (COUNT_IN + u16::from(n)) << 8 | u16::from(id);
    format!("MOVE_COUNTERS {from}, {to}, #{word}")
}

/// Keeps the members of set register `s` that a counter of kind `id` can be put on: a player can't choose what is
/// impossible (CR 608.2d; `gx-core::exec::sets::set_op::TAKES`).
fn takes(s: u8, id: u8, t: &mut Text<'_>) {
    // Scoped wrong compile (CR 608.2d): asked though no counter can be put there, or be taken from what has gone.
    if !asks_in_vain() {
        t.lines
            .push(format!("SET_OP s{s}, s{s}, #{}", 0x100 + u16::from(id)));
    }
}

fn asks_in_vain() -> bool {
    crate::toggle::on("shared-counters-asked-in-vain")
}

/// "Distribute that many counters among any number of" objects (module docs).
pub(super) fn line(x: &SharedCounters, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let mark = t.next;
    let total = amount(&x.total, c, t)?;
    let left = t.reg()?;
    t.lines.push(format!("LOAD r{left}, {total}"));
    let id = counter::of(x.kind, t.st)?;
    let picks = free_set(t, "shared counters")?;
    onto(&x.on, (left, true, picks), (x.always, id), c, t, |o, n| {
        format!("ADD_COUNTERS {o}, #{id}, r{n}")
    })?;
    t.next = mark;
    Ok(())
}

/// "Move any number of counters from it onto" several objects: `from` is an operand.
pub(super) fn from_one(
    from: &str,
    on: &ObjSet,
    kind: Counter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let id = counter::of(kind, t.st)?;
    let left = t.reg()?;
    t.lines
        .push(format!("COUNT_COUNTERS r{left}, {from}, #{id}"));
    let s = free_set(t, "shared counters")?;
    // CR 122.5: none moves from an object that has gone, whatever it last had.
    if !asks_in_vain() {
        let there = t.reg()?;
        t.lines.push(format!("SET_ADD s{s}, {from}, #0"));
        t.lines.push(format!("COUNT_SET r{there}, s{s}, #0"));
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        t.lines.push(format!("MUL r{left}, r{left}, r{there}"));
        c.regs = c.regs.max(t.next);
        t.next = there;
    }
    onto(on, (left, false, s), (None, id), c, t, |o, n| {
        moves(from, o, id, n)
    })?;
    t.next = mark;
    Ok(())
}

/// "Move any number of counters from" several objects "onto it": `to` is an operand.
pub(super) fn onto_one(
    from: &ObjSet,
    to: &str,
    kind: Counter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let id = counter::of(kind, t.st)?;
    let r = regs(t)?;
    let numbers = Numbers::new(t)?;
    // CR 122.5, 608.2d: nobody is asked for what can't move onto it.
    if asks_in_vain() {
        t.lines.push(format!("LOAD r{}, #1", r.n));
    } else {
        let s = numbers.0[0];
        t.lines.push(format!("SET_ADD s{s}, {to}, #0"));
        takes(s, id, t);
        t.lines.push(format!("COUNT_SET r{}, s{s}, #0", r.n));
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
    }
    let none = super::super::flow::hole(t);
    // Each question waits for its answer: no batch yet.
    each_obj::each_obj_ops(from, (true, false, false), t, c, |o, lines| {
        lines.push(format!("COUNT_COUNTERS r{}, {o}, #{id}", r.n));
        numbers.ask(&r, (0, None), lines);
        numbers.keep(o, &r, lines);
    })?;
    each_obj::each_obj_ops(from, (false, false, false), t, c, |o, lines| {
        numbers.read(o, &r, lines);
        lines.push(moves(o, to, id, r.n));
    })?;
    let end = t.pc();
    super::super::flow::fill(t, none, format!("JUMP_IF_NOT r{}, #{end}", r.n));
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}

/// Shares register `left` out among objects of `on` the controller picks, `all` of it or any part, and puts each
/// share on with `put` in one batch. `always` is among them if it is there. The set register `picks`
/// holds them, empty until then.
fn onto(
    on: &ObjSet,
    (left, all, picks): (u8, bool, u8),
    (always, id): (Option<ObjRef>, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
    put: impl Fn(&str, u8) -> String,
) -> Result<(), Refusal> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = on
    else {
        return Err("engine:counters shared among these objects".into());
    };
    let none = super::super::flow::hole(t);
    choose(filter, (picks, left), (always, id), c, t)?;
    let numbers = Numbers::new(t)?;
    let r = regs(t)?;
    let rest = t.reg()?;
    mill_this_way::each_in(picks, None, false, c, t, |o, lines| {
        lines.push(format!("COUNT_SET r{rest}, s{picks}, #0"));
        lines.push(format!("SUB r{rest}, r{rest}, #1"));
        if all {
            share(&numbers, &r, (left, rest), lines);
        } else {
            lines.push(format!("LOAD r{}, r{left}", r.n));
            numbers.ask(&r, (0, Some(rest)), lines);
        }
        // CR 800.4a: one that left with its owner meanwhile takes no share.
        lines.push(format!("IN_SET r{}, s{picks}, {o}", r.bit));
        lines.push(format!("MUL r{0}, r{0}, r{1}", r.n, r.bit));
        lines.push(format!("SET_ADD s{picks}, {o}, #1"));
        lines.push(format!("SUB r{left}, r{left}, r{}", r.n));
        // The last is a pick again: `rest` holds it now, and `left` its number.
        lines.push(format!("JUMP_IF r{rest}, #{}", lines.len() + 5));
        lines.push(format!("SET_ADD s{picks}, {o}, #0"));
        lines.push(format!("LOAD r{rest}, {o}"));
        lines.push(format!("LOAD r{left}, r{}", r.n));
        lines.push(format!("LOAD r{}, #0", r.n));
        numbers.keep(o, &r, lines);
    })?;
    // CR 800.4a: with the last of the picks gone, `picks` is empty and no number is in `left`.
    t.lines.push(format!("COUNT_SET r{}, s{picks}, #0", r.bit));
    t.lines.push(format!("MUL r{left}, r{left}, r{}", r.bit));
    for s in &numbers.0 {
        t.lines.push(format!("SET_OP s{picks}, s{s}, #2"));
    }
    mill_this_way::each_in(picks, None, true, c, t, |o, lines| {
        numbers.read(o, &r, lines);
        lines.push(format!("EQ r{}, r{rest}, {o}", r.bit));
        lines.push(format!("MUL r{0}, r{0}, r{left}", r.bit));
        lines.push(format!("ADD r{0}, r{0}, r{1}", r.n, r.bit));
        lines.push(put(o, r.n));
    })?;
    let end = t.pc();
    super::super::flow::fill(t, none, format!("JUMP_IF_NOT r{left}, #{end}"));
    Ok(())
}

/// The share of one object of the total `left`: from 1 to what leaves one for each of the `rest` after it. The one
/// number there is, and what is left for the last of all, are not asked for.
fn share(numbers: &Numbers, r: &Regs, (left, rest): (u8, u8), lines: &mut Vec<String>) {
    lines.push(format!("SUB r{}, r{left}, r{rest}", r.n));
    let at = lines.len();
    lines.push(format!("EQ r{}, r{}, #1", r.bit, r.n));
    lines.push(String::new());
    // Scoped wrong compile (CR 601.2d): the last may be given less, and the rest is lost.
    if !crate::toggle::on("shared-counters-may-be-left-over") {
        lines.push(format!("EQ r{}, r{rest}, #0", r.bit));
        lines.push(String::new());
    }
    // Scoped wrong compile (CR 601.2d): one that was chosen may be given none.
    let least = u16::from(!crate::toggle::on("shared-counters-may-be-none"));
    numbers.ask(r, (least, None), lines);
    let end = lines.len();
    for l in lines.iter_mut().skip(at).filter(|l| l.is_empty()) {
        *l = format!("JUMP_IF r{}, #{end}", r.bit);
    }
}

/// The objects that pass `filter` and can have a counter of kind `id` that the controller picks, one at most for each
/// of `left`, in set register `s` (CR 608.2d); `always` is one of them unasked.
fn choose(
    filter: &Filter,
    (s, left): (u8, u8),
    (always, id): (Option<ObjRef>, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let k = t.reg()?;
    let yes = match always {
        None => None,
        Some(ObjRef::Source) => Some(t.reg()?),
        Some(_) => return Err("engine:counters shared with this object".into()),
    };
    members(filter, s, c, t)?;
    takes(s, id, t);
    t.lines.push(format!("MIN r{k}, r{left}, #{}", u8::MAX));
    if let Some(yes) = yes {
        t.lines.push(format!("IN_SET r{yes}, s{s}, ctx.self"));
        t.lines.push(format!("SET_ADD s{s}, ctx.self, #1"));
        t.lines.push(format!("SUB r{k}, r{k}, r{yes}"));
    }
    // With nothing to pick, or none to pick for, the set is empty and nobody is asked.
    let n = t.reg()?;
    t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
    t.lines.push(format!("MIN r{k}, r{k}, r{n}"));
    let ask = t.pc() + 3;
    t.lines.push(format!("JUMP_IF r{k}, #{ask}"));
    t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
    let none = super::super::flow::hole(t);
    // `choose_hand::pack(0, k, AMONG)` for the controller.
    c.words.push(choose_hand::pack(0, 0, choose_hand::AMONG));
    let word = c.words.len() - 1;
    t.lines.push(format!("MUL r{k}, r{k}, #256"));
    t.lines.push(format!("MUL r{k}, r{k}, #256"));
    t.lines.push(format!("ADD r{k}, r{k}, k@F{word}"));
    t.lines.push(format!("ADD r{k}, r{k}, ctx.controller"));
    t.lines.push(format!("CHOOSE_HAND r{s}, #0, r{k}"));
    let end = t.pc();
    super::super::flow::fill(t, none, format!("JUMP #{end}"));
    if let Some(yes) = yes {
        t.lines.push(format!("JUMP_IF_NOT r{yes}, #{}", end + 2));
        t.lines.push(format!("SET_ADD s{s}, ctx.self, #0"));
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}

const _: () = assert!(
    NUMBER_MOST == 31,
    "five sets keep every number a question from 1 offers"
);
