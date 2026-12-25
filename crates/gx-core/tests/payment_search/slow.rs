//! The slow search: every order of every step, with every choice.

use std::collections::BTreeSet;

use gx_core::mana::admits as mana_admits;
use gx_core::payment::search::Ask;
use gx_core::payment::table::{Fee, Goes, Row, Set, State, how};
use gx_state::event::mana;

/// What trying everything shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slow {
    Paid,
    Not,
    /// Not without a step that the records do not hold, and one can be made.
    Open,
}

/// What trying everything says of `ask`; `None` where that takes more than `most` positions.
pub fn answer(ask: &Ask, most: usize) -> Option<Slow> {
    let mut t = Try {
        ask,
        seen: BTreeSet::new(),
        most,
        open: helps_open(ask),
        lost: false,
    };
    let paid = t.from(*ask.state);
    if t.lost {
        return None;
    }
    Some(match (paid, t.open) {
        (true, _) => Slow::Paid,
        (_, true) => Slow::Open,
        _ => Slow::Not,
    })
}

/// Whether an object could help whose tap does more than the records say.
fn helps_open(ask: &Ask) -> bool {
    let rows = ask.seat.rows().iter().enumerate();
    let mut help = rows.filter(|r| ask.play.help >> r.0 & 1 != 0);
    help.any(|(_, r)| {
        let y = ask.seat.adds(r).copied().unwrap_or_default();
        y.mask & how::BITS == how::HELP && ask.seat.may(r, ask.state) && ask.seat.open(r, 0)
    })
}

/// Whether a unit of `key` pays a pip of place `g` (types, snow, generic) where `admit` is let in.
pub fn unit_pays(key: u16, g: usize, admit: u128) -> bool {
    mana_admits(admit, key)
        && match g {
            6 => mana::attr(key) & mana::SNOW != 0,
            7 => mana::attr(key) & mana::GENERIC != 0,
            _ => usize::from(mana::ty(key)) == g,
        }
}

/// Every set of `n` of the bits of `set`.
pub fn choices(set: Set, n: u32) -> Vec<Set> {
    if n == 0 {
        return vec![0];
    }
    let mut out = Vec::new();
    let mut rest = set;
    while rest != 0 {
        let x = rest.isolate_lowest_one();
        rest &= rest - 1;
        out.extend(choices(rest, n - 1).into_iter().map(|c| c | x));
    }
    out
}

struct Try<'a> {
    ask: &'a Ask<'a>,
    seen: BTreeSet<Vec<u32>>,
    most: usize,
    open: bool,
    lost: bool,
}

/// `s` without one unit of pool cell `i`.
fn less(mut s: State, i: usize) -> State {
    let c = s.pool[i];
    s.pool[i] = if mana::count(c) == 1 {
        0
    } else {
        c - (1 << 16)
    };
    s
}

/// `s` with one plain source of the `i`th kind tapped, as each type.
pub fn taps(ask: &Ask, s: &State, i: usize, out: &mut Vec<State>) {
    let p = ask.play.plain[i];
    for t in (0..6).filter(|t| s.spent[i] < p.n && p.mask >> t & 1 != 0) {
        let mut q = *s;
        q.spent[i] += 1;
        // What the pool does not hold can't be made.
        if q.add(mana::word(p.key | t << 8, 1)) {
            out.push(q);
        }
    }
}

/// `s` after `r`, in every way; whether one of them is out of the records.
pub fn uses(ask: &Ask, s: &State, r: &Row, out: &mut Vec<State>) -> bool {
    let (seat, mut open) = (ask.seat, false);
    let help = seat
        .adds(r)
        .is_some_and(|y| y.mask & how::BITS == how::HELP);
    if help || ask.taps_only && !r.only_taps() || !seat.may(r, s) {
        return false;
    }
    let mut paid = Vec::new();
    match seat.costs(r) {
        Some(f) => fee(
            *s,
            f,
            ask.play.fees[usize::from(r.fee) - 1],
            0,
            0,
            &mut paid,
        ),
        None => paid.push(*s),
    }
    for picks in choices(seat.can_pick(r, s), r.n.into()) {
        if seat.open(r, picks) {
            open |= !paid.is_empty();
            continue;
        }
        for &(mut q) in &paid {
            seat.make(r, picks, &mut q);
            out.extend(adds(ask, q, r));
        }
    }
    open
}

/// `s` with the mana of `r`, for every choice of types.
pub fn adds(ask: &Ask, mut s: State, r: &Row) -> Vec<State> {
    let Some(y) = ask.seat.adds(r) else {
        return vec![s];
    };
    if !s.add(y.words[0]) || !s.add(y.words[1]) {
        return Vec::new();
    }
    let types: Vec<u16> = (0..6).filter(|t| y.mask >> t & 1 != 0).collect();
    let mut out = vec![(s, 0u8)];
    for i in 0..y.n {
        let mut next = Vec::new();
        for (s, had) in out {
            for &t in &types {
                let fits = match y.mask & how::BITS {
                    how::SAME => i == 0 || had == 1 << t,
                    how::DIFFERENT => had >> t & 1 == 0,
                    _ => true,
                };
                let mut q = s;
                if fits && q.add(mana::word(y.key | t << 8, 1)) {
                    next.push((q, had | 1 << t));
                }
            }
        }
        out = next;
    }
    out.into_iter().map(|o| o.0).collect()
}

impl Try<'_> {
    /// Whether some position that `s` leads to is paid.
    fn from(&mut self, s: State) -> bool {
        let mut todo = vec![s];
        while let Some(s) = todo.pop() {
            let sets = [
                s.tapped,
                s.field,
                s.hand,
                s.yard,
                s.life as u32,
                s.energy.into(),
            ];
            let bytes = [&s.spent[..], &s.left[..]].concat();
            let mut key = sets.to_vec();
            key.extend(
                bytes
                    .chunks(4)
                    .map(|c| c.iter().fold(0, |w, &b| w << 8 | u32::from(b))),
            );
            // The order in which the mana came is no part of a position.
            let mut pool = s.pool;
            pool.sort_unstable();
            key.extend(pool);
            if !self.seen.insert(key) {
                continue;
            }
            if self.seen.len() > self.most {
                self.lost = true;
                return false;
            }
            if self.end(&s) {
                return true;
            }
            self.steps(&s, &mut todo);
        }
        false
    }

    /// Every position one step from `s`.
    fn steps(&mut self, s: &State, out: &mut Vec<State>) {
        for i in 0..self.ask.play.plain.len() {
            taps(self.ask, s, i, out);
        }
        for r in self.ask.seat.rows() {
            self.open |= uses(self.ask, s, r, out);
        }
    }

    /// Whether the play is paid from the pool of `s`, with every choice of what its parts take.
    fn end(&self, s: &State) -> bool {
        let play = self.ask.play;
        let gone = play.keep & !s.field != 0;
        if gone || play.life != 0 && s.life < play.life.into() || s.energy < play.energy {
            return false;
        }
        self.parts(s, 0, 0, 0)
    }

    fn parts(&self, s: &State, i: usize, taps: Set, gone: Set) -> bool {
        let play = self.ask.play;
        let Some(p) = play.own.get(i) else {
            let mut helpers: Vec<(Set, u8)> = Vec::new();
            let rows = self.ask.seat.rows().iter().enumerate();
            for (_, r) in rows.filter(|r| play.help >> r.0 & 1 != 0) {
                let y = self.ask.seat.adds(r).copied().unwrap_or_default();
                let own = 1 << r.obj;
                let helps = y.mask & how::BITS == how::HELP && !self.ask.seat.open(r, 0);
                if helps && self.ask.seat.may(r, s) && taps & own == 0 {
                    helpers.push((own, y.mask & 63));
                }
            }
            let cards = (play.delve & s.yard & !gone).count_ones();
            return self.total(s, 0, 0, &helpers, (0, cards));
        };
        let there = p.set & s.there(p.from);
        if matches!(p.goes, Goes::Stays) {
            let sets = choices(there & !s.tapped & !taps, p.n.into());
            sets.iter().any(|x| self.parts(s, i + 1, taps | x, gone))
        } else {
            let sets = choices(there & !gone, p.n.into());
            sets.iter().any(|x| self.parts(s, i + 1, taps, gone | x))
        }
    }

    /// Whether the pips of the total from the `k`th of place `g` on are paid.
    fn total(
        &self,
        s: &State,
        g: usize,
        k: u8,
        help: &[(Set, u8)],
        (used, cards): (Set, u32),
    ) -> bool {
        let play = self.ask.play;
        if g == 8 {
            return true;
        }
        if k == play.total[g] {
            return self.total(s, g + 1, 0, help, (used, cards));
        }
        let cell = |i: usize| {
            let c = s.pool[i];
            c != 0
                && unit_pays(mana::key_of(c), g, play.admit)
                && self.total(&less(*s, i), g, k + 1, help, (used, cards))
        };
        g == 7 && cards != 0 && self.total(s, g, k + 1, help, (used, cards - 1))
            || (0..mana::CELLS).any(cell)
            || help.iter().any(|&(x, mask)| {
                used & x == 0
                    && (g == 7 || g < 6 && mask >> g & 1 != 0)
                    && self.total(s, g, k + 1, help, (used | x, cards))
            })
    }
}

/// `s` with the fee `f` paid, in every way: from the `k`th pip of place `g` on.
fn fee(s: State, f: &Fee, admit: u128, g: usize, k: u8, out: &mut Vec<State>) {
    if g == 9 {
        if !out.contains(&s) {
            out.push(s);
        }
        return;
    }
    let need = if g == 8 {
        u8::from(f.either != 0)
    } else {
        f.pips[g]
    };
    if k == need {
        return fee(s, f, admit, g + 1, 0, out);
    }
    for i in (0..mana::CELLS).filter(|&i| s.pool[i] != 0) {
        let key = mana::key_of(s.pool[i]);
        let pays = if g == 8 {
            (0..6).any(|t| f.either >> t & 1 != 0 && unit_pays(key, t, admit))
        } else {
            unit_pays(key, g, admit)
        };
        if pays {
            fee(less(s, i), f, admit, g, k + 1, out);
        }
    }
}
