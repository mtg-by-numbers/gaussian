//! The slow search: every order of every step, with every choice. An ability with a mana cost is also
//! begun and paid for later, with other steps between (CR 602.2b, 605.3a): that is played here as the
//! rules have it, one inside the other, and not read from the table's own words for it.

use std::collections::BTreeSet;

use gx_core::mana::admits as mana_admits;
use gx_core::payment::search::Ask;
use gx_core::payment::table::{Fee, Goes, Near, Own, Row, Seat, Set, State, Zone, flag, how};
use gx_state::event::mana;

use super::deal::{counted, meets};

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
    answer_from(ask, &[(*ask.state, Vec::new())], most)
}

/// [`answer`] from the places `from`, where the abilities under way are begun already.
pub fn answer_from(ask: &Ask, from: &[Place], most: usize) -> Option<Slow> {
    let mut t = Try {
        ask,
        given: from.iter().map(|p| p.1.len()).max().unwrap_or(0),
        seen: BTreeSet::new(),
        most,
        open: helps_open(ask),
        lost: false,
    };
    let paid = t.from(from);
    if t.lost {
        return None;
    }
    Some(match (paid, t.open) {
        (true, _) => Slow::Paid,
        (_, true) => Slow::Open,
        _ => Slow::Not,
    })
}

/// Whether the ability of `r` can be on its own while its mana cost is paid: nothing else of its cost
/// needs the source, as counters on it would (CR 122.2). An open row may have a mana cost that it doesn't say.
pub fn alone(seat: &Seat, r: &Row) -> bool {
    seat.field >> r.obj & 1 != 0
        && r.flags & flag::TAP == 0
        && r.own() == Goes::Stays
        && (!counts(r) || seat.turns >> (r.cell - 1) & 1 != 0)
        && (r.fee != 0 || r.flags & flag::OPEN != 0)
}

/// Whether `r` counts on something: uses left this turn, or counters on its source.
fn counts(r: &Row) -> bool {
    r.cell != 0 && r.flags & flag::ENERGY == 0
}

/// Whether there is what `r` costs besides mana, its source and what it takes from it.
pub fn affords(seat: &Seat, r: &Row, s: &State) -> bool {
    let life = r.flags & flag::HURTS != 0 || r.life == 0 || s.life >= r.life.into();
    let energy = r.flags & flag::ENERGY == 0 || s.energy >= r.uses.into();
    let left = !counts(r) || s.left[usize::from(r.cell) - 1] >= r.uses;
    life && energy && left && seat.can_pick(r, s).count_ones() >= r.n.into()
}

/// Whether some step can take the source of `r` away.
fn goes(seat: &Seat, r: &Row) -> bool {
    seat.rows().iter().any(|q| {
        let i = usize::from(q.pick).wrapping_sub(1);
        let picks = q.n != 0
            && q.picked() != Goes::Stays
            && seat.from[i] == Zone::Field as u8
            && seat.pick[i] >> r.obj & 1 != 0;
        picks || q.obj == r.obj && q.own() != Goes::Stays
    })
}

/// Whether an object could help whose tap does more than the records say.
fn helps_open(ask: &Ask) -> bool {
    let rows = ask.seat.rows().iter().enumerate();
    let mut help = rows.filter(|r| ask.play.help >> r.0 & 1 != 0);
    help.any(|(_, r)| {
        let y = ask.seat.adds(r).copied().unwrap_or_default();
        y.mask & how::BITS == how::HELP && ask.seat.can(r, ask.state) && ask.seat.open(r, 0)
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
    /// How many abilities were under way at the start.
    given: usize,
    seen: BTreeSet<Vec<u32>>,
    most: usize,
    open: bool,
    lost: bool,
}

/// A position and the abilities that are begun and not paid for yet, the last one inside the others.
pub type Place = (State, Vec<u8>);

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
    !helps(ask.seat, r)
        && (!ask.taps_only || r.only_taps())
        && ask.seat.can(r, s)
        && spend(ask, s, r, out)
}

/// Whether `r` is no mana ability but a way to help.
pub fn helps(seat: &Seat, r: &Row) -> bool {
    seat.adds(r)
        .is_some_and(|y| y.mask & how::BITS == how::HELP)
}

/// [`uses`] of a row that can be used.
fn spend(ask: &Ask, s: &State, r: &Row, out: &mut Vec<State>) -> bool {
    let (seat, mut open) = (ask.seat, false);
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
    /// Whether some position that one of `from` leads to is paid.
    fn from(&mut self, from: &[Place]) -> bool {
        let mut todo = from.to_vec();
        while let Some((s, begun)) = todo.pop() {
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
            key.extend(begun.iter().map(|&i| u32::from(i)));
            if !self.seen.insert(key) {
                continue;
            }
            if self.seen.len() > self.most {
                self.lost = true;
                return false;
            }
            // One that is begun is paid for, or it is taken back with all since then.
            if begun.is_empty() && self.end(&s) {
                return true;
            }
            self.steps(&(s, begun), &mut todo);
        }
        false
    }

    /// Every position one step from `s`.
    fn steps(&mut self, (s, begun): &Place, out: &mut Vec<Place>) {
        let (ask, seat) = (self.ask, self.ask.seat);
        let mut next = Vec::new();
        for i in 0..ask.play.plain.len() {
            taps(ask, s, i, &mut next);
        }
        for (i, r) in (0u8..).zip(seat.rows()) {
            // An ability is not begun again before it has resolved (CR 605.3c), whichever row it is.
            let of = |r: &Row| (r.obj, r.ability);
            let mut inside = begun.iter().map(|&b| &seat.rows()[usize::from(b)]);
            if inside.any(|b| of(b) == of(r)) {
                continue;
            }
            self.open |= uses(ask, s, r, &mut next);
            let there = s.field >> r.obj & 1 != 0;
            let once = !begun.contains(&i) || begun.len() < 3;
            if once && there && alone(seat, r) && goes(seat, r) && !ask.taps_only && !helps(seat, r) {
                out.push((*s, [&begun[..], &[i]].concat()));
            }
        }
        out.extend(next.drain(..).map(|q| (q, begun.clone())));
        let Some((&i, rest)) = begun.split_last() else {
            return;
        };
        let r = &seat.rows()[usize::from(i)];
        let there = seat.same(s) >> r.obj & 1 != 0;
        // With its source there it could as well be begun only now, if it was not already.
        let can = match there {
            true => begun.len() <= self.given && seat.can(r, s),
            false => alone(seat, r) && affords(seat, r, s),
        };
        if !can {
            return;
        }
        self.open |= spend(ask, s, r, &mut next);
        out.extend(next.into_iter().map(|q| (q, rest.to_vec())));
    }

    /// Whether the play is paid from the pool of `s`, with every choice of what its parts take.
    fn end(&self, s: &State) -> bool {
        let play = self.ask.play;
        // CR 701.26b: a part that untaps takes what is tapped, by a mana ability too (601.2g).
        let near = |n: Near| {
            let there = n.now & (s.field | s.hand) | n.tapped & s.field & s.tapped;
            there.count_ones() >= n.n.into()
        };
        let gone = play.keep & !s.field != 0 || !play.near.is_none_or(near);
        if gone || play.life != 0 && s.life < play.life.into() || s.energy < play.energy {
            return false;
        }
        self.parts(s, 0, 0, (0, 0))
    }

    /// Whether the parts from the `i`th on are paid beside what `taps` and what is `gone`. Those that take from the
    /// graveyard are paid last: what the others put there, `came`, is there for them (CR 601.2h).
    fn parts(&self, s: &State, i: usize, taps: Set, (gone, came): (Set, Set)) -> bool {
        let play = self.ask.play;
        if i == play.own.len()
            && let Some(p) = play.sum
        {
            if p.spares() {
                // They go before the object does, and it is tapped or not.
                return counted(p, s) && self.parts(s, i + 1, taps, (gone, came));
            }
            let left = p.there(s) & !if p.taps { taps } else { gone };
            let yard = matches!(p.from, Zone::Yard);
            let left = left | if yard { p.set & came } else { 0 };
            // Every set of them, the empty one too.
            let mut x = left;
            loop {
                let (t, g) = if p.taps { (x, 0) } else { (0, x) };
                if meets(p, x) && self.parts(s, i + 1, taps | t, (gone | g, came & !g)) {
                    return true;
                }
                if x == 0 {
                    return false;
                }
                x = (x - 1) & left;
            }
        }
        let yard = |p: &&Own| matches!(p.from, Zone::Yard);
        let first = play.own.iter().filter(|p| !yard(p));
        let Some(p) = first.chain(play.own.iter().filter(yard)).nth(i) else {
            let mut helpers = Vec::new();
            let rows = self.ask.seat.rows().iter().enumerate();
            for (_, r) in rows.filter(|r| play.help >> r.0 & 1 != 0) {
                let y = self.ask.seat.adds(r).copied().unwrap_or_default();
                let own = 1 << r.obj;
                let helps = y.mask & how::BITS == how::HELP && !self.ask.seat.open(r, 0);
                if helps && self.ask.seat.can(r, s) && taps & own == 0 {
                    helpers.push((own, y.mask & 63, y.key == how::CAPPED));
                }
            }
            // Delve comes last (CR 601.2h, 702.66a).
            let cards = (play.delve & (s.yard & !gone | came)).count_ones();
            return self.total(s, 0, 0, &helpers, (0, cards, play.most));
        };
        let there = p.set & s.there(p.from);
        if matches!(p.goes, Goes::Stays) {
            let sets = choices(there & !s.tapped & !taps, p.n.into());
            sets.iter()
                .any(|x| self.parts(s, i + 1, taps | x, (gone, came)))
        } else {
            let there = there & !gone;
            let last = matches!(p.from, Zone::Yard);
            let sets = choices(there | if last { p.set & came } else { 0 }, p.n.into());
            let puts = matches!(p.goes, Goes::Yard) && !last;
            let to = |x: Set| if puts { x & self.ask.seat.card } else { 0 };
            sets.iter()
                .any(|&x| self.parts(s, i + 1, taps, (gone | x, (came & !x) | to(x))))
        }
    }

    /// Whether the pips of the total from the `k`th of place `g` on are paid, with the helpers in `used` gone,
    /// `cards` left to pay a generic pip each, and room for `room` more of the helpers that are capped.
    fn total(
        &self,
        s: &State,
        g: usize,
        k: u8,
        help: &[(Set, u8, bool)],
        (used, cards, room): (Set, u32, u8),
    ) -> bool {
        let play = self.ask.play;
        if g == 8 {
            return true;
        }
        if k == play.total[g] {
            return self.total(s, g + 1, 0, help, (used, cards, room));
        }
        let cell = |i: usize| {
            let c = s.pool[i];
            c != 0
                && unit_pays(mana::key_of(c), g, play.admit)
                && self.total(&less(*s, i), g, k + 1, help, (used, cards, room))
        };
        g == 7 && cards != 0 && self.total(s, g, k + 1, help, (used, cards - 1, room))
            || (0..mana::CELLS).any(cell)
            || help.iter().any(|&(x, mask, capped)| {
                let n = u8::from(capped);
                used & x == 0
                    && n <= room
                    && (g == 7 || g < 6 && !capped && mask >> g & 1 != 0)
                    && self.total(s, g, k + 1, help, (used | x, cards, room - n))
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
