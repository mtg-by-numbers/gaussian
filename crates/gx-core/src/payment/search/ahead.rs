//! `gx-core::payment::search::ahead`: what can still come of a position, at most.
//!
//! [`Ahead::hope`] is a proven bound: a no is a no whatever is done. Every use of a row is counted
//! with one thing it uses up: its source's one tap, its source, or an object that it picks. Of all
//! rows counted with one thing only the best one counts, once, for each group of pips by itself.
//! What else a use needs is left out, its fee too, but for the count of all units.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use gx_prog::spell::GENERIC;
use gx_state::event::mana;

use super::end::End;
use super::fit::{There, serves};
use super::unit::{Bill, at, bits, mask_of};
use crate::payment::step::{May, bit};
use crate::payment::table::{Goes, OBJS, Own, ROWS, Row, Set, State, YIELDS, Zone, flag, how};

/// More uses than any payment has.
const MANY: u32 = 1 << 12;
/// Different groups of things that rows use up, and rows that are counted by themselves.
const THINGS: usize = 24;

/// What a use of a row is counted with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum By {
    /// Its uses: nothing else limits it, or they are fewer.
    #[default]
    Uses,
    /// The tap of its source.
    Tap,
    /// Its source.
    Source,
    /// The taps of what it picks.
    PickTap,
    /// What it picks.
    Pick,
}

/// What one use of a row gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Gives {
    /// Its units: the pips of the total they pay, and how many.
    units: [(u16, u8); 3],
    /// Units more than its fee takes.
    net: u16,
    /// Among how many things it is shared: what it picks, where it is counted with that.
    among: u8,
}

impl Gives {
    /// The units that serve a want of `group`.
    fn serves(&self, group: u16) -> u32 {
        let serve = |u: &(u16, u8)| u32::from(u.0 & group != 0) * u32::from(u.1);
        self.units.iter().map(serve).sum()
    }
}

/// What the rows of a table can do for a play. It doesn't depend on the position.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ahead {
    /// The rows that may be used, a bit each.
    pub rows: u64,
    /// What the rows give, each only once.
    gives: [Gives; ROWS],
    /// The place of what each row gives.
    of: [u8; ROWS],
    by: [By; ROWS],
    /// The wants that every unit of the rows serves, if it serves any.
    wide: u16,
    /// The cards that some row can put into the hand.
    to_hand: Set,
    /// Those that some row can put into the graveyard.
    to_yard: Set,
    /// The rows that give life, a bit each.
    cures: u64,
}

/// Things that the same rows use up.
#[derive(Clone, Copy, Debug, Default)]
struct Thing {
    /// What they give, a bit for each place in [`Ahead::gives`].
    rows: u64,
    /// The wants that it serves by itself instead.
    helps: u16,
    /// Whether a part of the play's own cost can take it away instead.
    away: bool,
    n: u16,
}

/// The things that the rows of a table use up from a position on.
#[derive(Clone, Copy, Debug)]
struct Things {
    thing: [Thing; THINGS],
    /// How many of those with [`Thing::away`] the play itself takes.
    away: u32,
    /// Rows counted by themselves: what they give, and their uses.
    alone: [(u8, u32); THINGS],
}

impl Things {
    /// The wants that all of it serves, `rows` those that all rows serve.
    fn wide(&self, rows: u16) -> u16 {
        let helps = self.thing.iter().filter(|t| t.helps != 0);
        helps.fold(rows, |a, t| a & t.helps)
    }

    /// Adds one thing that `rows` use up; `None` when there is no room.
    fn add(&mut self, rows: u64, helps: u16, away: bool) -> Option<()> {
        if rows == 0 && helps == 0 {
            return Some(());
        }
        let same = |t: &&mut Thing| t.n == 0 || (t.rows, t.helps, t.away) == (rows, helps, away);
        let t = self.thing.iter_mut().find(same)?;
        *t = Thing {
            rows,
            helps,
            away,
            n: t.n + 1,
        };
        Some(())
    }

    /// The most that all of it gives: `each` for one use of a row, and 1 for a thing that helps with a
    /// want of `group`.
    fn sum(&self, group: u16, gives: &[Gives], each: impl Fn(&Gives) -> u32) -> u32 {
        let mut worth = [0u32; ROWS];
        let used = || self.thing.iter().take_while(|t| t.n != 0);
        for i in bits(used().fold(0, |r, t| r | t.rows)) {
            if let (Some(w), Some(g)) = (worth.get_mut(i), gives.get(i)) {
                *w = match g.among {
                    0 | 1 => each(g),
                    n => each(g).div_ceil(n.into()),
                };
            }
        }
        let best = |t: &Thing| {
            let rows = bits(t.rows).map(|i| at(&worth, i)).max().unwrap_or(0);
            rows.max((t.helps & group != 0).into())
        };
        let mut sum = 0;
        for t in used() {
            sum += u32::from(t.n) * best(t);
        }
        for &(i, uses) in self.alone.iter().take_while(|a| a.1 != 0) {
            sum += uses * each(&at(gives, i.into()));
        }
        // What the play takes gives nothing: at least the things worth least.
        let (mut left, mut above) = (self.away, 0);
        while left != 0 {
            let more = used().filter(|t| t.away && best(t) >= above);
            let Some(worst) = more.map(best).min() else {
                break;
            };
            let same = used().filter(|t| t.away && best(t) == worst);
            let n = same.map(|t| u32::from(t.n)).sum::<u32>().min(left);
            sum -= n * worst;
            (left, above) = (left - n, worst + 1);
        }
        sum
    }
}

impl Ahead {
    pub fn new(end: &End, rows: u64) -> Self {
        let seat = end.seat;
        let mut out = Self {
            rows,
            gives: [Gives::default(); ROWS],
            of: [0; ROWS],
            by: [By::Uses; ROWS],
            wide: u16::MAX,
            to_hand: 0,
            to_yard: 0,
            cures: 0,
        };
        let mut gone = 0;
        for r in bits(rows).map(|i| at(&seat.row, i)) {
            let picks = at(&seat.pick, usize::from(r.pick).wrapping_sub(1));
            for (goes, set) in [(r.own(), bit(r.obj)), (r.picked(), picks)] {
                match goes {
                    Goes::Hand => out.to_hand |= set & seat.card,
                    Goes::Yard => out.to_yard |= set & seat.card,
                    _ => {}
                }
            }
            if !matches!(r.picked(), Goes::Stays) {
                gone |= picks;
            }
        }
        let bill = Bill::new(end.play.total, 0, end.play.admit);
        let mut adds = [[(0, 0); 3]; YIELDS];
        for (o, y) in adds.iter_mut().zip(&seat.add).take(seat.yields.into()) {
            let word = |w: u32| {
                (
                    serves(bill.reach(mana::key_of(w), mask_of(w))),
                    mana::count(w).min(255) as u8,
                )
            };
            let [a, b] = y.words.map(word);
            *o = [a, b, (serves(bill.reach(y.key, y.mask & !how::BITS)), y.n)];
        }
        for i in bits(rows) {
            let r = at(&seat.row, i);
            out.cures |= u64::from(r.takes() < 0) << i;
            let by = out.counted(end, &r, gone);
            let gives = gives(end, &r, by, &adds);
            let of = out.gives.iter().take(i).position(|&g| g == gives);
            let of = of.unwrap_or(i);
            if let (Some(b), Some(o), Some(g)) =
                (out.by.get_mut(i), out.of.get_mut(i), out.gives.get_mut(of))
            {
                (*b, *o, *g) = (by, of as u8, gives);
                out.wide &= gives
                    .units
                    .iter()
                    .filter(|u| u.0 != 0 && u.1 != 0)
                    .fold(u16::MAX, |a, u| a & u.0);
            }
        }
        out
    }

    /// What `r` is counted with; `gone`: the objects that some row gives up as a pick.
    fn counted(&self, end: &End, r: &Row, gone: Set) -> By {
        let (seat, own) = (end.seat, bit(r.obj));
        let back = seat.hand & self.to_hand | seat.yard & self.to_yard;
        let leaves = !matches!(r.own(), Goes::Stays) && back & own == 0;
        if leaves && (!r.has(flag::TAP) || gone & own != 0) {
            return By::Source;
        }
        if r.has(flag::TAP) {
            return By::Tap;
        }
        let Some(i) = usize::from(r.pick).checked_sub(1).filter(|_| r.n != 0) else {
            return By::Uses;
        };
        let again = match at(&seat.from, i) {
            1 => self.to_hand,
            2 => self.to_yard,
            _ => 0,
        };
        match r.picked() {
            _ if again & at(&seat.pick, i) != 0 => By::Uses,
            Goes::Stays => By::PickTap,
            _ => By::Pick,
        }
    }

    /// The most that can be in each zone from `s` on. What is on the battlefield does not come
    /// back; a hand and a graveyard can gain.
    fn zones(&self, s: &State) -> State {
        State {
            hand: s.hand | self.to_hand,
            yard: s.yard | self.to_yard,
            ..*s
        }
    }

    /// What `r` can pick from `s` on.
    fn picks(&self, end: &End, r: &Row, s: &State) -> Set {
        let i = usize::from(r.pick).wrapping_sub(1);
        let from = match at(&end.seat.from, i) {
            1 => s.hand | self.to_hand,
            2 => s.yard | self.to_yard,
            _ if matches!(r.picked(), Goes::Stays) => s.field & !s.tapped,
            _ => s.field,
        };
        at(&end.seat.pick, i) & from
    }

    /// The most life that there can be from `s` on.
    fn life(&self, end: &End, s: &State) -> i32 {
        bits(self.cures & self.rows).fold(s.life, |n, i| {
            let r = at(&end.seat.row, i);
            // Such a row costs no life, so this asks nothing about life again.
            let uses = self.uses(end, &r, s).min(MANY) as i32;
            n.saturating_add(uses.saturating_mul(-r.takes()))
        })
    }

    /// How often row `r` can be used from `s` on, at most.
    pub fn uses(&self, end: &End, r: &Row, s: &State) -> u32 {
        let (own, seat) = (bit(r.obj), end.seat);
        let mut n = MANY;
        let mut most = |k: u32| n = n.min(k);
        if seat.field & own != 0 && s.field & own == 0 {
            if seat.late(r, s, end.first) == May::No {
                return 0;
            }
            // Begun before that, and each ability only once (CR 605.3c).
            most(1);
        }
        // A card that leaves a hand or a graveyard can come back there.
        let back = seat.hand & self.to_hand | seat.yard & self.to_yard;
        if r.has(flag::TAP) {
            most(u32::from(s.tapped & own == 0));
        }
        if !matches!(r.own(), Goes::Stays) && back & own == 0 {
            most(1);
        }
        if r.life != 0 && !r.has(flag::HURTS) {
            most(self.life(end, s).max(0) as u32 / u32::from(r.life));
        }
        if r.uses != 0 {
            let left = match usize::from(r.cell).checked_sub(1) {
                _ if r.has(flag::ENERGY) => Some(s.energy.into()),
                // The most a cell holds is no limit: it never grows less.
                Some(i) => Some(at(&s.left, i))
                    .filter(|&n| n != u8::MAX)
                    .map(u32::from),
                None => None,
            };
            if let Some(left) = left {
                most(left / u32::from(r.uses));
            }
        }
        if r.pick != 0 && r.n != 0 {
            let times = self.picks(end, r, s).count_ones() / u32::from(r.n);
            let field = at(&seat.from, usize::from(r.pick) - 1) == Zone::Field as u8;
            // What is on the battlefield does not come back; a card can come to the others again.
            most(if times == 0 || field { times } else { MANY });
        }
        n
    }

    /// Whether something may still come of `s` with the mana `there`, `units` in all.
    pub fn hope(&self, end: &End, s: &State, mut there: There, mut units: u32) -> bool {
        // Energy, the battlefield and what is untapped only grow less.
        let zones = self.zones(s);
        // Whatever is still there can get tapped.
        if !end.owed(&zones, self.life(end, s), Set::MAX) || !end.leave(&zones, 0).met() {
            return false;
        }
        let cards = (end.play.delve & zones.yard).count_ones() + end.gives();
        there.add(serves(1 << GENERIC), cards as u16);
        units += cards;
        let Some(things) = self.things(end, s) else {
            return true;
        };
        let need: u32 = end.want.iter().map(|&w| u32::from(w)).sum();
        let sum = |group, each: fn(&Gives, u16) -> u32| {
            things.sum(group, &self.gives, |g| each(g, group))
        };
        need <= units + sum(u16::MAX, |g, _| g.net.into())
            && there.covers(&end.want, things.wide(self.wide), |group| {
                sum(group, Gives::serves)
            })
    }

    /// The objects whose tap a use of row `i` can use up, and those it can use up themselves; `None`
    /// where its uses are what counts.
    fn uses_up(&self, end: &End, s: &State, i: usize, uses: u32) -> Option<(Set, Set)> {
        let r = at(&end.seat.row, i);
        let picks = self.picks(end, &r, s);
        let fewer = uses < picks.count_ones() / u32::from(r.n.max(1));
        match at(&self.by, i) {
            By::Tap => Some((bit(r.obj), 0)),
            By::Source => Some((0, bit(r.obj))),
            By::PickTap if !fewer => Some((picks, 0)),
            By::Pick if !fewer => Some((0, picks)),
            _ => None,
        }
    }

    /// The things there are in `s`, those that the same rows use up together, and the rows counted by
    /// themselves. `None` when they do not fit.
    fn things(&self, end: &End, s: &State) -> Option<Things> {
        let mut out = Things {
            thing: [Thing::default(); THINGS],
            away: 0,
            alone: [(0, 0); THINGS],
        };
        // The rows that use up each object's tap, and the object.
        let (mut tap, mut here, mut touched) = ([0u64; OBJS], [0u64; OBJS], 0);
        let mut free = out.alone.iter_mut();
        for i in bits(self.rows) {
            let r = at(&end.seat.row, i);
            let uses = self.uses(end, &r, s);
            if r.add == 0 || uses == 0 {
                continue;
            }
            let Some((taps, goes)) = self.uses_up(end, s, i, uses) else {
                *free.next()? = (at(&self.of, i), uses);
                continue;
            };
            let row = 1u64 << at(&self.of, i);
            touched |= taps | goes;
            for (of, set) in [(&mut tap, taps), (&mut here, goes)] {
                for x in bits(set.into()) {
                    if let Some(t) = of.get_mut(x) {
                        *t |= row;
                    }
                }
            }
        }
        let mut away = 0;
        for p in end.play.own.iter().filter(|p| takes(p)) {
            away |= p.set & s.field;
            out.away += u32::from(p.n);
        }
        for (x, w) in end.tappers(s) {
            out.add(at(&tap, x), w, false)?;
            if let Some(t) = tap.get_mut(x) {
                *t = 0;
            }
        }
        for x in bits(touched.into()) {
            let (t, h) = (at(&tap, x), at(&here, x));
            out.add(t, 0, false)?;
            out.add(h, 0, h != 0 && away >> x & 1 != 0)?;
            away &= !(Set::from(h != 0) << x);
        }
        // Objects of no other use are what the play takes first.
        out.away = out.away.saturating_sub(away.count_ones());
        Some(out)
    }
}

/// What one use of `r` gives, `adds` what each yield does.
fn gives(end: &End, r: &Row, by: By, adds: &[[(u16, u8); 3]; YIELDS]) -> Gives {
    let units = at(adds, usize::from(r.add).wrapping_sub(1));
    let fee = end.seat.costs(r).map_or(0, |f| {
        let pips: u32 = f.pips.iter().map(|&p| u32::from(p)).sum();
        pips + u32::from(f.either != 0)
    });
    let all: u32 = units.iter().map(|u| u32::from(u.1)).sum();
    let among = match by {
        By::Pick | By::PickTap => r.n,
        _ => 1,
    };
    Gives {
        units,
        net: all.saturating_sub(fee) as u16,
        among,
    }
}

/// Whether `p` takes objects of the battlefield away: they are given up once.
const fn takes(p: &Own) -> bool {
    !matches!(p.goes, Goes::Stays) && matches!(p.from, Zone::Field)
}
