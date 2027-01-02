//! Steps that the records do not hold, made by somebody who knows them: the table without its marks.

use std::hash::{Hash, Hasher};

use gx_core::payment::board::Board;
use gx_core::payment::search::{
    Answer, Ask, Move, Next, Plan, Told, Use, search_next, search_real,
};
use gx_core::payment::table::{Made, Plain, Real, State, Step, flag, how};
use gx_state::event::mana;

use super::deal::{Deck, Table};
use super::replay;
use super::slow::{Slow, adds};

/// What the records do not say: of these rows anything, of these objects what a tap or a leaving does.
#[derive(Clone, Copy, Debug)]
pub struct Marks {
    rows: u64,
    tap: u32,
    go: u32,
}

/// Table `seed` with nothing open, and what of it is to be.
pub fn deal(seed: u64) -> (Table, Marks) {
    let mut t = Table::deal(seed, 5);
    (t.seat.tap_open, t.seat.go_open) = (0, 0);
    let d = &mut Deck::new(!seed);
    let mut some = |often| (0..32).fold(0, |s, i| s | u32::from(d.often(often)) << i);
    let marks = Marks {
        rows: some(20).into(),
        tap: some(5),
        go: some(5),
    };
    (t, marks)
}

/// `t` as the records say it.
fn marked(t: &Table, m: Marks) -> Table {
    let mut t = t.clone();
    (t.seat.tap_open, t.seat.go_open) = (m.tap, m.go);
    let all = t.seat;
    for (_, r) in (0..)
        .zip(&mut t.seat.row)
        .filter(|r| m.rows >> r.0 & 1 != 0)
    {
        let help = |y: &gx_core::payment::table::Yield| y.mask & how::BITS == how::HELP;
        if !all.adds(r).is_some_and(help) {
            (r.add, r.flags) = (0, r.flags | flag::OPEN);
        }
    }
    t
}

/// The table and its marks after each open step that still stands, and the objects that were on the
/// battlefield when the payment began: the table keeps those that have left.
struct Rules {
    at: Vec<(Table, Marks, u32)>,
    made: u32,
    /// Whether the search may remember its boards.
    remembers: bool,
}

impl Rules {
    /// Makes `path` on the last table.
    fn path(&self, (steps, uses): (&[Move], &[Use]), way: u16) -> Result<Option<Table>, String> {
        let (t, _, first) = &self.at[self.at.len() - 1];
        let mut plan = Plan::EMPTY;
        plan.uses[..uses.len()].copy_from_slice(uses);
        plan.m = uses.len() as u8;
        let (play, mut s, mut to) = (t.play(), t.state, t.clone());
        let ask = t.ask(&play);
        for (i, m) in steps.iter().enumerate() {
            let r = &t.seat.row[usize::from(m.row)];
            replay::units(&ask, &plan, i, &mut s)?;
            let can = t.seat.can(r, &s) || replay::late((&ask, *first), r, &s, &steps[..i]);
            if !can || m.picks & !t.seat.can_pick(r, &s) != 0 {
                return Err(format!("step {i} can't be made"));
            }
            t.seat.make(r, m.picks, &mut s);
            if i + 1 == steps.len() {
                // Each choice of its types is a way.
                match adds(&ask, s, r).get(usize::from(way)) {
                    Some(q) => s = *q,
                    None => return Ok(None),
                }
            } else {
                let y = t.seat.adds(r).copied().unwrap_or_default();
                let settled: u8 = m.types.iter().sum();
                let left = y.n - settled;
                let each = y.mask & how::BITS == how::EACH || y.n == 1;
                if left != 0 && !each {
                    return Err(format!("step {i} leaves its types open"));
                }
                for (t, &n) in m.types.iter().enumerate() {
                    assert!(s.add(mana::word(y.key | (t as u16) << 8, n)));
                }
                assert!(s.add(y.words[0]) && s.add(y.words[1]));
                if left != 0 {
                    to.plain.push(Plain {
                        key: y.key,
                        mask: y.mask & !how::BITS,
                        n: left,
                    });
                }
            }
        }
        to.state = State { ..s };
        Ok(Some(to))
    }
}

impl Real for Rules {
    fn make(&mut self, _: &Ask, path: (&[Move], &[Use]), way: u16, _: u8, to: &mut Board) -> Made {
        let made = self
            .path(path, way)
            .unwrap_or_else(|e| panic!("{e}: {path:x?}"));
        let Some(t) = made else { return Made::NoWay };
        self.made += 1;
        if t.plain.len() > to.plain.len() {
            return Made::Unseen;
        }
        let (_, m, first) = self.at[self.at.len() - 1];
        let set = |x: u32| x.reverse_bits() >> (32 - u32::from(t.seat.objs));
        let m = Marks {
            tap: set(m.tap),
            go: set(m.go),
            ..m
        };
        let t = t.turned();
        *to = marked(&t, m).board();
        self.at.push((t, m, set(first)));
        Made::Yes
    }

    fn back(&mut self) {
        self.at.pop();
    }

    /// The whole table: what the board leaves open is known here.
    fn mark(&mut self) -> u64 {
        if !self.remembers {
            return 0;
        }
        let (t, m, first) = &self.at[self.at.len() - 1];
        let mut h = std::hash::DefaultHasher::new();
        format!("{t:?} {m:?} {first}").hash(&mut h);
        h.finish().max(1)
    }

    /// Its steps make mana in numbers of their own, and each kind of plain mana may have sources.
    fn last(&self) -> Step {
        Step {
            fixed: true,
            ..Step::UNKNOWN
        }
    }
}

/// What was said, how many real steps were made and stand, and what is wrong with the plan.
pub struct Said {
    pub told: Told,
    pub made: u32,
    pub stands: usize,
    fails: Option<String>,
}

/// The answer for `t` with `m` left out of its records.
pub fn ask(t: &Table, m: Marks) -> Said {
    ask_as(t, m, true)
}

/// [`ask`]; `remembers`: whether the search may remember the boards that do not pay.
pub fn ask_as(t: &Table, m: Marks, remembers: bool) -> Said {
    let mut rules = Rules {
        at: vec![(t.clone(), m, t.state.field)],
        made: 0,
        remembers,
    };
    let (seen, mut plan) = (marked(t, m), Plan::EMPTY);
    let play = seen.play();
    let told = search_real(&seen.ask(&play), &mut plan, &mut rules);
    let stands = rules.at.len() - 1;
    let (last, _, first) = &rules.at[stands];
    let play = last.play();
    let paid = told.answer == Answer::Yes;
    let fails = paid
        .then(|| replay::replay(&last.ask(&play), *first, &plan).err())
        .flatten();
    Said {
        told,
        made: rules.made,
        stands,
        fails,
    }
}

/// The answer for `t` with `m` left out of its records and the abilities `begun` under way, the last of them
/// announced now if `fresh`; and how many real steps were made.
pub fn ask_next(t: &Table, m: Marks, begun: &[u64], fresh: bool) -> (Told, u32) {
    let mut rules = Rules {
        at: vec![(t.clone(), m, t.state.field)],
        made: 0,
        remembers: true,
    };
    let seen = marked(t, m);
    let next = Next {
        begun,
        fresh,
        ..Next::NONE
    };
    let told = search_next(&seen.ask(&seen.play()), &next, Some(&mut rules));
    (told, rules.made)
}

/// What is wrong with it in the light of `truth`, if anything.
pub fn wrong(truth: Slow, said: &Said) -> Option<String> {
    if let Some(e) = &said.fails {
        return Some(format!("the plan fails: {e}"));
    }
    match (truth, said.told.answer) {
        (Slow::Paid, Answer::Yes) | (Slow::Not, Answer::No) => None,
        (_, Answer::Limit(_)) if said.stands == 0 => None,
        (truth, told) => Some(format!(
            "slow {truth:?}, fast {told:?}, {} stand",
            said.stands
        )),
    }
}
