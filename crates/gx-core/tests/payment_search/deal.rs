//! Small tables dealt from a number, and the least of them that still shows a fault.

use std::fmt;

use gx_core::mana::typed;
use gx_core::payment::board::Board;
use gx_core::payment::search::Ask;
use gx_core::payment::table::{
    FEES, Fee, Goes, Near, OBJS, Own, Plain, Play, Row, Seat, Set, State, Sum, Yield, Zone, flag, how,
};
use gx_prog::spell::Pips;
use gx_state::event::mana;

use super::slow;

/// A question that owns its parts.
#[derive(Clone, Debug)]
pub struct Table {
    pub seat: Seat,
    pub state: State,
    pub total: Pips,
    admit: u128,
    fees: [u128; FEES],
    pub plain: Vec<Plain>,
    pub life: u16,
    pub energy: u16,
    pub own: Vec<Own>,
    pub sum: Option<Sum>,
    pub near: Option<Near>,
    pub delve: u32,
    help: u64,
    most: u8,
    pub keep: u32,
    pub taps_only: bool,
}

/// Whether the objects `set` go together for `p` and pay it.
pub fn meets(p: &Sum, set: Set) -> bool {
    let beside = |x: usize| set >> x & 1 == 0 || set & !p.with[x] & !(1 << x) == 0;
    p.pays(set) && (0..OBJS).all(beside)
}

/// Whether the counters that `p` asks for can be taken in `s`, one by one: any object can give the next one that goes
/// together with all that gave one before.
pub fn counted(p: &Sum, s: &State) -> bool {
    let has = |x: usize| {
        let cell = usize::from(p.cell[x]);
        let spent = if cell == 0 { 0 } else { s.left[cell - 1] };
        p.of[x].saturating_add(spent)
    };
    let there = |x: usize| (p.set & s.field) >> x & 1 != 0;
    let mut have = std::array::from_fn(|x| if there(x) { has(x) } else { 0 });
    take(p, p.need, &mut have, (0, 0))
}

/// [`counted`] for `need` more, where the objects `gave` have given and the next one is `from` or one after it: in
/// which order they give is the same.
fn take(p: &Sum, need: u16, have: &mut [u8; OBJS], (gave, from): (Set, usize)) -> bool {
    need == 0
        || (from..OBJS).any(|x| {
            if have[x] == 0 || gave & !(1 << x) & !p.with[x] != 0 {
                return false;
            }
            have[x] -= 1;
            let paid = take(p, need - 1, have, (gave | 1 << x, x));
            have[x] += 1;
            paid
        })
}

/// Whether some of the objects `set` pay `p`.
fn can(p: &Sum, set: Set) -> bool {
    let mut x = set;
    while !meets(p, x) {
        if x == 0 {
            return false;
        }
        x = (x - 1) & set;
    }
    true
}

/// Numbers from a seed (splitmix64).
pub struct Deck {
    n: u64,
    /// The types of a table: more would rarely meet.
    types: [u8; 3],
    /// It deals what is rare in a game too ([`Table::rare`]).
    rare: bool,
}

impl Deck {
    pub fn new(seed: u64) -> Self {
        Self {
            n: seed.wrapping_mul(0x2545_f491_4f6c_dd1d) ^ 0x5eed,
            types: [0, 4, 5],
            rare: false,
        }
    }
    fn next(&mut self) -> u64 {
        self.n = self.n.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.n ^ self.n >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ z >> 31
    }
    /// 0 to `n` - 1.
    pub fn below(&mut self, n: u64) -> u8 {
        (self.next() % n) as u8
    }
    /// True `n` times in 100.
    pub fn often(&mut self, n: u64) -> bool {
        self.next() % 100 < n
    }
    /// Some of the lowest `n` bits.
    fn some(&mut self, n: u8) -> u32 {
        self.next() as u32 & ((1 << n) - 1)
    }
    /// True `n` times in 100 where rare things are dealt.
    fn rarely(&mut self, n: u64) -> bool {
        self.rare && self.often(n)
    }
    /// One of the three types.
    fn ty(&mut self) -> u8 {
        self.types[usize::from(self.below(3))]
    }
    fn types(&mut self) -> u8 {
        1 << self.ty() | 1 << self.ty()
    }
    /// Class and attributes of a unit.
    fn key(&mut self) -> u16 {
        let class = if self.often(10) { 1 + self.below(2) } else { 0 };
        let snow = if self.often(15) { mana::SNOW } else { 0 };
        let generic = if self.often(95) { mana::GENERIC } else { 0 };
        if self.rarely(10) {
            // Classes further up, one that rides on a unit, and one of a creature type.
            let rank = [mana::OF_TYPE, mana::OF_TYPE_ABILITY][usize::from(self.below(2))];
            let (class, of) = [(3, 0), (77, 0), (128, 0), (7, rank)][usize::from(self.below(4))];
            return mana::key(class, 0, snow | generic | of);
        }
        mana::key(class, 0, snow | generic)
    }
    fn admit(&mut self) -> u128 {
        if self.rarely(15) {
            let kind = if self.often(50) { typed::ABILITY } else { typed::SPELL };
            typed::bits([7 + self.below(2)], false, Some(kind)).expect("one rank")
        } else if self.rarely(15) {
            1 << 3 | 1 << 77
        } else if self.often(40) {
            u128::from(self.below(4)) << 1
        } else {
            0
        }
    }
    fn goes(&mut self) -> Goes {
        [Goes::Yard, Goes::Yard, Goes::Away, Goes::Hand][usize::from(self.below(4))]
    }
}

impl Table {
    pub fn play(&self) -> Play<'_> {
        Play {
            total: self.total,
            admit: self.admit,
            fees: self.fees,
            plain: &self.plain,
            life: self.life,
            energy: self.energy,
            own: &self.own,
            sum: self.sum.as_ref(),
            near: self.near,
            split: None,
            delve: self.delve,
            late: true,
            help: self.help,
            most: self.most,
            keep: self.keep,
        }
    }

    /// Whether little room is left in the pool.
    pub fn crowded(&self) -> bool {
        self.state.pool.iter().filter(|&&c| c != 0).count() >= mana::CELLS - 4
    }

    /// It as a board.
    pub fn board(&self) -> Board {
        let mut b = Board {
            seat: self.seat,
            state: self.state,
            total: self.total,
            admit: self.admit,
            fees: self.fees,
            plains: self.plain.len() as u8,
            life: self.life,
            energy: self.energy,
            owns: self.own.len() as u8,
            sum: self.sum,
            near: self.near,
            delve: self.delve,
            late: true,
            help: self.help,
            most: self.most,
            keep: self.keep,
            ..Board::NONE
        };
        b.plain[..self.plain.len()].copy_from_slice(&self.plain);
        b.own[..self.own.len()].copy_from_slice(&self.own);
        b
    }

    /// The same table with its objects numbered the other way round.
    pub fn turned(&self) -> Self {
        let n = u32::from(self.seat.objs);
        let set = |x: u32| x.reverse_bits() >> (32 - n);
        let mut t = self.clone();
        let (a, s) = (&mut t.seat, &mut t.state);
        for x in [
            &mut a.field,
            &mut a.hand,
            &mut a.yard,
            &mut a.card,
            &mut a.tap_open,
            &mut a.go_open,
            &mut s.tapped,
            &mut s.field,
            &mut s.hand,
            &mut s.yard,
            &mut t.delve,
            &mut t.keep,
        ] {
            *x = set(*x);
        }
        a.pick.iter_mut().for_each(|p| *p = set(*p));
        t.own.iter_mut().for_each(|p| p.set = set(p.set));
        if let Some(p) = &mut t.sum {
            p.set = set(p.set);
            p.of[..n as usize].reverse();
            p.with[..n as usize].reverse();
            p.with.iter_mut().for_each(|w| *w = set(*w));
            p.cell[..n as usize].reverse();
        }
        t.near = t.near.map(|p| Near {
            now: set(p.now),
            tapped: set(p.tapped),
            ..p
        });
        a.slots[..n as usize].reverse();
        let rows = usize::from(a.rows);
        a.row[..rows]
            .iter_mut()
            .for_each(|r| r.obj = n as u8 - 1 - r.obj);
        t
    }

    pub fn ask<'a>(&'a self, play: &'a Play<'a>) -> Ask<'a> {
        Ask {
            seat: &self.seat,
            state: &self.state,
            play,
            taps_only: self.taps_only,
        }
    }

    /// Table `seed`, of at most `objs` objects.
    pub fn deal(seed: u64, objs: u8) -> Self {
        Self::of(&mut Deck::new(seed), objs)
    }

    /// Table `seed` with what [`Self::deal`] never has: all five colours, every class of mana, a pool
    /// that is nearly full, cells with no end, open rows and helpers, two parts from the graveyard
    /// beside the cards that pay generic pips, three rows and more on an object, and rows with a life
    /// cost and a limit.
    pub fn rare(seed: u64, objs: u8) -> Self {
        let mut d = Deck::new(!seed);
        d.rare = true;
        d.types = [0, 1, 2].map(|_| d.below(6));
        Self::of(&mut d, objs)
    }

    fn of(d: &mut Deck, objs: u8) -> Self {
        let mut t = Self {
            seat: Seat::NONE,
            state: State::default(),
            total: [0; 8],
            admit: d.admit(),
            fees: [0; FEES].map(|_| d.admit()),
            plain: Vec::new(),
            life: 0,
            energy: 0,
            own: Vec::new(),
            sum: None,
            near: None,
            delve: 0,
            help: if d.often(90) { !0 } else { !1 },
            most: u8::MAX,
            keep: 0,
            taps_only: d.often(15),
        };
        t.shared(d, objs);
        let dig = d.rarely(12);
        t.objects(d, dig);
        t.position(d);
        t.price(d);
        if dig {
            t.dig(d);
        }
        t.cap(d);
        // Last, so that it changes no other table.
        if t.sum.is_none() && d.often(15) {
            t.uncount(d);
        }
        t
    }

    /// Counters as the play's own cost, off one object or from among several, beside rows that spend some of them.
    /// What no row can spend, as a counter of another kind where any kind will do, is a number.
    fn uncount(&mut self, d: &mut Deck) {
        let n = self.seat.objs;
        let (mut of, mut cell) = ([0; OBJS], [0; OBJS]);
        let any = d.often(30);
        let field = self.seat.field;
        for x in (0..n).filter(|x| field >> x & 1 != 0) {
            let (i, mine) = (usize::from(x), |r: &Row| r.obj == x && r.flags & flag::ENERGY == 0);
            let help = |r: &Row| self.seat.adds(r).is_some_and(|y| y.mask & how::BITS == how::HELP);
            let rows = self.seat.rows();
            let spends = |r: &Row| r.cell != 0 && self.seat.turns >> (r.cell - 1) & 1 == 0;
            let old = rows.iter().find(|r| mine(r) && spends(r)).map(|r| r.cell);
            let new = rows.iter().position(|r| mine(r) && r.cell == 0 && !help(r));
            cell[i] = match (old, new) {
                (Some(c), _) => c,
                (None, Some(r)) if d.often(70) && usize::from(self.seat.cells) < self.state.left.len() => {
                    let c = self.cell(1 + d.below(3));
                    self.seat.turns &= !(1 << (c - 1));
                    let r = &mut self.seat.row[r];
                    (r.cell, r.uses) = (c, 1 + d.below(4) / 3);
                    if d.often(60) {
                        // The counter is the whole cost, or all but the mana.
                        r.flags &= !(flag::TAP | 3 << flag::OWN);
                    }
                    c
                }
                _ => 0,
            };
            if cell[i] == 0 || any {
                of[i] = d.below(3);
            }
        }
        if d.often(70) {
            // A small price and little other mana: then the counters are needed for both.
            self.total = [0; 8];
            self.total[7] = 1 + d.below(3);
            self.plain.truncate(d.below(2).into());
            self.state.pool = [0; mana::CELLS];
            self.own.clear();
        }
        let sum = Sum {
            set: field & (d.some(n) | d.some(n) | d.some(n)),
            from: Zone::Field,
            goes: Goes::Stays,
            taps: false,
            need: 1 + u16::from(d.below(3)),
            of,
            with: if d.often(50) {
                [Set::MAX; OBJS]
            } else {
                std::array::from_fn(|x| 1 << x)
            },
            cell,
        };
        // Mostly all that are there or all but one: then it matters that the mana takes one.
        let all = (2..=6).rev().find(|&need| counted(&Sum { need, ..sum }, &self.state));
        let near = all.map_or(sum.need, |n| n - u16::from(d.below(3) / 2));
        let need = if d.often(70) { near } else { sum.need };
        self.sum = Some(Sum { need, ..sum });
    }

    /// The same table as an engine has it that counts the counters once, before the mana is made; `None` where no
    /// part takes some that a row can spend.
    pub fn read_once(&self) -> Option<Self> {
        let mut t = self.clone();
        let p = t.sum.as_mut().filter(|p| p.cell != [0; OBJS])?;
        for (n, cell) in p.of.iter_mut().zip(&mut p.cell) {
            if let Some(c) = usize::from(std::mem::take(cell)).checked_sub(1) {
                *n = n.saturating_add(self.state.left[c]);
            }
        }
        Some(t)
    }

    /// Some of what helps pays a generic pip of so many alone (CR 701.67a, 701.67b).
    fn cap(&mut self, d: &mut Deck) {
        let seat = &mut self.seat;
        if seat.add[3].mask & how::BITS != how::HELP || d.often(50) {
            return;
        }
        seat.add[4] = Yield {
            key: how::CAPPED,
            n: 1,
            mask: how::HELP,
            ..Yield::default()
        };
        seat.yields = 5;
        for r in seat.row.iter_mut().filter(|r| r.add == 4) {
            r.add += d.below(3).min(1);
        }
        self.most = d.below(4);
        self.total[7] += d.below(4);
    }

    /// Cards in the graveyard that pay generic pips, and two parts that take from there too.
    fn dig(&mut self, d: &mut Deck) {
        let (all, seat) = ((1 << self.seat.objs) - 1, &self.seat);
        self.delve = seat.yard & seat.card & (d.some(seat.objs) | d.some(seat.objs));
        self.own = [0; 2]
            .map(|_| Own {
                set: all & (d.some(seat.objs) | d.some(seat.objs)),
                from: Zone::Yard,
                n: 1 + d.below(3) / 2,
                goes: Goes::Away,
            })
            .into();
        self.total = [0; 8];
        self.total[7] = 1 + d.below(3);
    }

    /// What rows pick, add and cost.
    fn shared(&mut self, d: &mut Deck, objs: u8) {
        let seat = &mut self.seat;
        seat.key = 1;
        seat.objs = 1 + d.below(objs.into());
        (0..).zip(&mut seat.slots).for_each(|(i, s)| *s = 100 + i);
        seat.yields = 4;
        for y in seat.add.iter_mut().take(4) {
            y.key = d.key();
            if d.often(60) {
                y.words[0] = mana::word(d.key() | u16::from(d.ty()) << 8, 1 + d.below(2));
                if d.often(25) {
                    y.words[1] = mana::word(d.key() | u16::from(d.ty()) << 8, 1);
                }
            }
            if y.words[0] == 0 || d.often(10) {
                let way = [how::EACH, how::EACH, how::SAME, how::DIFFERENT];
                y.n = 1 + d.below(if y.words[0] == 0 { 3 } else { 1 });
                y.mask = d.types() | d.types() | way[usize::from(d.below(4))];
                if y.mask & how::BITS == how::DIFFERENT {
                    y.n = y.n.min((y.mask & !how::BITS).count_ones() as u8);
                }
            }
        }
        // The last one helps to pay the total.
        if d.often(25) {
            let types = if d.often(30) { 0 } else { d.types() };
            seat.add[3] = Yield {
                n: 1,
                mask: types | how::HELP,
                ..Yield::default()
            };
        }
        seat.fees = 3;
        for f in seat.fee.iter_mut().take(3) {
            match d.below(4) {
                0 => f.either = 1 << d.ty() | 1 << d.ty(),
                1 => f.pips[usize::from(d.ty())] = 1,
                _ => f.pips[7] = 1,
            }
            if d.often(25) {
                f.pips[usize::from([7, 6, d.ty()][usize::from(d.below(3))])] += 1;
            }
        }
        seat.picks = 3;
        for (p, z) in seat.pick.iter_mut().zip(&mut seat.from).take(3) {
            *p = d.some(seat.objs);
            *z = [0, 0, 0, 1, 2][usize::from(d.below(5))];
        }
    }

    /// The objects and their rows; `dig`: most of them cards in the graveyard.
    fn objects(&mut self, d: &mut Deck, dig: bool) {
        let n = self.seat.objs;
        for x in 0..n {
            let zone = if dig && d.often(60) { 1 } else { d.below(8) };
            let set = match zone {
                0 => &mut self.seat.hand,
                1 => &mut self.seat.yard,
                _ => &mut self.seat.field,
            };
            *set |= 1 << x;
            if zone < 2 || d.often(75) {
                self.seat.card |= 1 << x;
            }
            if x > 0 && d.often(35) {
                self.twin(x - 1, x, d.often(15));
                continue;
            }
            let rows = [0, 1, 1, 1, 2, 2][usize::from(d.below(6))];
            for ability in 0..rows + if d.rarely(10) { 2 } else { 0 } {
                let r = self.row(x, ability, d);
                self.push(r);
            }
            if d.often(4) {
                self.seat.tap_open |= 1 << x;
            }
            if d.often(4) {
                self.seat.go_open |= 1 << x;
            }
        }
    }

    fn push(&mut self, r: Row) {
        if let Some(place) = self.seat.row.get_mut(usize::from(self.seat.rows)) {
            *place = r;
            self.seat.rows += 1;
        }
    }

    fn cell(&mut self, left: u8) -> u8 {
        if usize::from(self.seat.cells) == self.state.left.len() {
            return 1;
        }
        self.state.left[usize::from(self.seat.cells)] = left;
        // Every other one is a limit on the turn.
        self.seat.turns |= u32::from(self.seat.cells & 1) << self.seat.cells;
        self.seat.cells += 1;
        self.seat.cells
    }

    fn row(&mut self, obj: u8, ability: u8, d: &mut Deck) -> Row {
        let mut r = Row {
            obj,
            ability,
            add: if d.often(92) { 1 + d.below(4) } else { 0 },
            ..Row::default()
        };
        let field = self.seat.field >> obj & 1 != 0;
        let help = usize::from(r.add)
            .checked_sub(1)
            .map(|i| self.seat.add[i].mask & how::BITS);
        if help == Some(how::HELP) {
            r.add = if field { r.add } else { 0 };
            r.flags = flag::TAP;
            if d.rarely(10) {
                r.flags |= flag::OPEN;
            }
            return r;
        }
        if d.rarely(4) {
            (r.add, r.flags) = (0, r.flags | flag::OPEN);
        }
        if field && d.often(65) {
            r.flags |= flag::TAP;
        }
        if d.often(30) {
            r.fee = 1 + d.below(3);
        }
        if d.often(if field { 20 } else { 90 }) {
            r.flags |= (d.goes() as u8) << flag::OWN;
        }
        // A card that goes where it is would be used without end.
        let there = match r.own() {
            Goes::Yard => self.seat.yard,
            Goes::Hand => self.seat.hand,
            _ => 0,
        };
        if there >> obj & 1 != 0 {
            r.flags = (Goes::Away as u8) << flag::OWN;
        }
        if d.often(30) {
            r.pick = 1 + d.below(3);
            r.n = [1, 1, 2, 2, 3][usize::from(d.below(5))];
            let place = usize::from(r.pick) - 1;
            if self.seat.from[place] != 0 || d.often(70) {
                r.flags |= (d.goes() as u8) << flag::PICKED;
            }
            // "Another": a set of its own without the source.
            if self.seat.pick[place] >> obj & 1 != 0 && d.often(50) {
                r.pick = self.set(self.seat.pick[place] & !(1 << obj), self.seat.from[place]);
            }
        }
        match d.below(8) {
            0 => r.life = 1 + d.below(2),
            1 => {
                // Every other object gives it.
                let n = 1 + d.below(2);
                r.life = if obj & 1 == 0 { n } else { n.wrapping_neg() };
                r.flags |= flag::HURTS;
            }
            2 => {
                r.uses = 1 + d.below(2);
                let before = self
                    .seat
                    .rows()
                    .iter()
                    .rfind(|b| b.obj == obj && b.cell != 0);
                r.cell = match before {
                    Some(b) if d.often(60) => b.cell,
                    _ => self.cell(d.below(4)),
                };
            }
            3 => {
                r.uses = 1 + d.below(2);
                r.flags |= flag::ENERGY;
            }
            _ => {}
        }
        if r.life != 0 && d.rarely(30) {
            r.uses = 1 + d.below(2);
            r.cell = self.cell(d.below(4));
        }
        // The most that a cell holds is no limit.
        if r.cell != 0 && d.rarely(30) {
            self.state.left[usize::from(r.cell) - 1] = u8::MAX;
            r.uses = [1, 200][usize::from(d.below(2))];
            if field && d.often(80) {
                r.flags |= flag::TAP;
            }
        }
        // Something has to end, or the mana has none.
        let life = r.life != 0 && !r.has(flag::HURTS);
        let free = r.flags & (flag::TAP | 3 << flag::OWN) == 0 && r.uses == 0 && !life;
        if free && r.pick == 0 {
            r.flags |= if field {
                flag::TAP
            } else {
                (Goes::Away as u8) << flag::OWN
            };
        }
        r
    }

    /// The place, counted from 1, of a new pick set; the first one's when there is no room.
    fn set(&mut self, set: u32, from: u8) -> u8 {
        let i = usize::from(self.seat.picks);
        if i >= self.seat.pick.len() {
            return 1;
        }
        (self.seat.pick[i], self.seat.from[i]) = (set, from);
        self.seat.picks += 1;
        self.seat.picks
    }

    /// Makes `y` as `x` is: its rows, and what takes it; `near`: but for one thing.
    fn twin(&mut self, x: u8, y: u8, near: bool) {
        let bits = |set: u32| set & !(1 << y) | (set >> x & 1) << y;
        let s = &mut self.seat;
        for set in [
            &mut s.field,
            &mut s.hand,
            &mut s.yard,
            &mut s.card,
            &mut s.tap_open,
            &mut s.go_open,
        ] {
            *set = bits(*set);
        }
        let mine: Vec<Row> = s.rows().iter().filter(|r| r.obj == x).copied().collect();
        for (i, p) in s.pick.iter_mut().enumerate() {
            let another = mine.iter().any(|r| usize::from(r.pick) == i + 1) && *p >> x & 1 == 0;
            // The set of a source that leaves itself out has the other.
            *p = if another { *p | 1 << y } else { bits(*p) };
        }
        let mut cells = [0; 256];
        for mut r in mine {
            r.obj = y;
            if let Some(i) = usize::from(r.pick).checked_sub(1)
                && self.seat.pick[i] >> x & 1 == 0
            {
                let set = self.seat.pick[i] & !(1 << y) | 1 << x;
                r.pick = self.set(set, self.seat.from[i]);
            }
            if r.cell != 0 {
                let own = usize::from(r.cell);
                if cells[own] == 0 {
                    cells[own] = self.cell(self.state.left[own - 1]);
                    let kind = self.seat.turns >> (own - 1) & 1;
                    let at = cells[own] - 1;
                    self.seat.turns = self.seat.turns & !(1 << at) | kind << at;
                }
                r.cell = cells[own];
            }
            let help = self
                .seat
                .adds(&r)
                .is_some_and(|y| y.mask & how::BITS == how::HELP);
            if near && !help {
                r.life ^= 1;
            }
            self.push(r);
        }
    }

    /// The position the question starts from.
    fn position(&mut self, d: &mut Deck) {
        let (s, seat) = (&mut self.state, &self.seat);
        (s.field, s.hand, s.yard) = (seat.field, seat.hand, seat.yard);
        if d.often(25) {
            s.tapped = d.some(seat.objs) & d.some(seat.objs) & s.field;
        }
        s.life = d.below(6).into();
        s.energy = d.below(4).into();
        for _ in 0..d.below(3) {
            let w = mana::word(d.key() | u16::from(d.ty()) << 8, 1);
            assert!(s.add(w));
        }
        if d.rarely(12) {
            // Little of it is of any use here.
            for i in 0..8 + d.below(5) {
                let w = mana::word(mana::key(20 + i, i % 6, mana::GENERIC), 1);
                if !s.add(w) {
                    break;
                }
            }
        }
        for _ in 0..d.below(4) {
            self.plain.push(Plain {
                key: d.key(),
                mask: if d.often(70) { 1 << d.ty() } else { d.types() },
                n: 1,
            });
        }
    }

    /// The play.
    fn price(&mut self, d: &mut Deck) {
        for _ in 0..1 + d.below(6) {
            let g = [7, 7, d.ty(), d.ty()][usize::from(d.below(4))];
            let g = if d.often(4) { 6 } else { g };
            self.total[usize::from(g)] += 1;
        }
        if d.often(15) {
            self.life = u16::from(d.below(4));
        }
        if d.often(5) {
            self.energy = 1;
        }
        for _ in 0..[0, 0, 0, 1, 1, 2][usize::from(d.below(6))] {
            let from = [
                Zone::Field,
                Zone::Field,
                Zone::Field,
                Zone::Hand,
                Zone::Yard,
            ][usize::from(d.below(5))];
            let stays = from == Zone::Field && d.often(40);
            self.own.push(Own {
                set: d.some(self.seat.objs) | d.some(self.seat.objs),
                from,
                n: 1 + d.below(3) / 2,
                goes: if stays { Goes::Stays } else { d.goes() },
            });
        }
        if d.often(15) {
            self.delve = self.seat.card & (d.some(self.seat.objs) | d.some(self.seat.objs));
        }
        if d.often(10) {
            self.keep = self.seat.field & 1 << d.below(self.seat.objs.into());
        }
        if d.often(8) {
            let taps = d.often(50);
            self.sum = Some(Sum {
                set: d.some(self.seat.objs) | d.some(self.seat.objs),
                from: if taps { Zone::Field } else { Zone::Yard },
                goes: if taps { Goes::Stays } else { Goes::Away },
                taps: taps && d.often(60),
                need: 1 + u16::from(d.below(5)),
                of: [(); OBJS].map(|()| d.below(4)),
                with: [Set::MAX; OBJS],
                cell: [0; OBJS],
            });
        } else if d.often(8) {
            // So many that go together, as cards with different names do.
            let mut with = [0; OBJS];
            for (x, y) in (0..OBJS).flat_map(|x| (0..x).map(move |y| (x, y))) {
                if d.often(55) {
                    with[x] |= 1 << y;
                    with[y] |= 1 << x;
                }
            }
            self.sum = Some(Sum {
                set: d.some(self.seat.objs) | d.some(self.seat.objs),
                from: [Zone::Field, Zone::Hand, Zone::Yard][usize::from(d.below(3))],
                goes: Goes::Away,
                taps: false,
                need: 2 + u16::from(d.below(2)),
                of: [1; OBJS],
                with,
                cell: [0; OBJS],
            });
        }
        if d.often(6) {
            let now = d.some(self.seat.objs);
            // Some parts untap what they pick: those take a permanent that is tapped, then or now.
            let untaps = d.often(2);
            let tapped = self.seat.field & !self.state.tapped;
            self.near = Some(Near {
                now: if untaps { now & self.state.tapped } else { now },
                tapped: if untaps { d.some(self.seat.objs) & tapped } else { 0 },
                n: 1 + d.below(2),
            });
        }
    }

    /// Uses rows at will and then asks for exactly what is there: it can be paid. `None` where a
    /// step was out of the records or nothing came of it.
    pub fn played(mut self, d: &mut Deck) -> Option<Self> {
        let (at, mut s) = (self.state, self.state);
        for _ in 0..4 + d.below(12) {
            let mut next = Vec::new();
            let play = self.play();
            let ask = self.ask(&play);
            let kinds = self.plain.len() as u64;
            let i = usize::from(d.below((kinds + u64::from(self.seat.rows)).max(1)));
            if i >= self.plain.len() + usize::from(self.seat.rows) {
                break;
            }
            match i.checked_sub(self.plain.len()) {
                None => slow::taps(&ask, &s, i, &mut next),
                Some(r) => drop(slow::uses(&ask, &s, &self.seat.row[r], &mut next)),
            }
            if !next.is_empty() {
                s = next[d.next() as usize % next.len()];
            }
        }
        self.total = [0; 8];
        for &c in s.pool.iter().filter(|&&c| c != 0) {
            let fits = |&g: &usize| slow::unit_pays(mana::key_of(c), g, self.admit);
            let g: Vec<usize> = (0..8).filter(fits).collect();
            for _ in 0..mana::count(c) {
                if !g.is_empty() && !d.often(5) {
                    self.total[g[usize::from(d.below(g.len() as u64))]] += 1;
                }
            }
        }
        self.life = u16::try_from(s.life).unwrap_or(0) * u16::from(self.life != 0);
        self.energy = s.energy;
        self.keep &= self.seat.same(&s);
        // Its own parts take what is left.
        let (mut taps, mut gone) = (0, 0);
        self.own.retain_mut(|p| {
            let stays = matches!(p.goes, Goes::Stays);
            let used = if stays { taps | s.tapped } else { gone };
            let there = p.set & s.there(p.from) & !used;
            p.n = (there.count_ones() as u8).min(p.n + 1);
            let mut take = there;
            while take.count_ones() > p.n.into() {
                take &= take - 1;
            }
            *(if stays { &mut taps } else { &mut gone }) |= take;
            p.n != 0
        });
        // Of counters all that are left, at most six.
        self.sum = (self.sum)
            .and_then(|p| match p.spares() {
                true => (1..=6).rev().map(|need| Sum { need, ..p }).find(|p| counted(p, &s)),
                false => Some(p),
            })
            .filter(|p| p.spares() || can(p, p.there(&s) & !if p.taps { taps } else { gone }));
        let near = |n: &Near| {
            let there = n.now & (s.field | s.hand) | n.tapped & s.field & s.tapped;
            there.count_ones() >= n.n.into()
        };
        self.near = self.near.filter(near);
        self.state = at;
        (self.total != [0; 8]).then_some(self)
    }

    /// The least table that is as `bad`: whatever can go or be plain, goes.
    pub fn least(self, bad: impl Fn(&Self) -> bool) -> Self {
        let mut t = self;
        while let Some(less) = t.lesser().into_iter().find(&bad) {
            t = less;
        }
        t
    }

    fn lesser(&self) -> Vec<Self> {
        let mut out = Vec::new();
        let mut with = |f: &dyn Fn(&mut Self)| {
            let mut t = self.clone();
            f(&mut t);
            if t != *self {
                out.push(t);
            }
        };
        for i in 0..usize::from(self.seat.rows) {
            with(&|t| {
                t.seat.row.copy_within(i + 1.., i);
                t.seat.rows -= 1;
                let low = (1 << i) - 1;
                t.help = t.help & low | t.help >> 1 & !low;
            });
            for f in 0..5 {
                with(&|t| {
                    let r = &mut t.seat.row[i];
                    match f {
                        0 => r.fee = 0,
                        1 => r.life = 0,
                        2 => (r.cell, r.uses) = (0, 0),
                        3 if r.has(flag::TAP) => (r.pick, r.n) = (0, 0),
                        4 if r.has(flag::TAP) => r.flags &= !(3 << flag::OWN),
                        _ => {}
                    }
                });
            }
        }
        for i in 0..self.plain.len() {
            with(&|t| t.plain.truncate(i));
        }
        for i in 0..self.own.len() {
            with(&|t| t.own.truncate(i));
        }
        for g in 0..8 {
            with(&|t| t.total[g] = t.total[g].saturating_sub(1));
        }
        for i in 0..12 {
            with(&|t| t.state.pool[i] = 0);
        }
        with(&|t| (t.life, t.energy) = (0, 0));
        with(&|t| t.delve = 0);
        with(&|t| t.keep = 0);
        with(&|t| t.most = u8::MAX);
        with(&|t| t.sum = None);
        with(&|t| t.near = None);
        with(&|t| (t.seat.tap_open, t.seat.go_open) = (0, 0));
        with(&|t| t.state.tapped = 0);
        with(&|t| (t.admit, t.fees) = (0, [0; FEES]));
        for x in 0..self.seat.objs {
            with(&|t| {
                for p in &mut t.seat.pick {
                    *p &= !(1 << x);
                }
            });
        }
        out
    }
}

impl PartialEq for Table {
    fn eq(&self, o: &Self) -> bool {
        self.to_string() == o.to_string()
    }
}

impl fmt::Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let s = &self.seat;
        for r in s.rows() {
            let fee: Option<&Fee> = s.costs(r);
            let pick = usize::from(r.pick)
                .checked_sub(1)
                .map(|i| (s.pick[i], s.from[i], r.n, r.picked()));
            writeln!(
                f,
                "object {} open {} tap {} own {:?} life {} hurts {} energy {} uses {} cell {}\n    fee {fee:x?}\n    picks {pick:?}\n    adds {:x?}",
                r.obj,
                r.has(flag::OPEN),
                r.has(flag::TAP),
                r.own(),
                r.life,
                r.has(flag::HURTS),
                r.has(flag::ENERGY),
                r.uses,
                r.cell,
                s.adds(r),
            )?;
        }
        writeln!(
            f,
            "field {:b} hand {:b} yard {:b} card {:b} open {:b} {:b}",
            s.field, s.hand, s.yard, s.card, s.tap_open, s.go_open
        )?;
        writeln!(f, "{:x?}", self.state)?;
        writeln!(
            f,
            "total {:?} admit {:x} fees {:x?} plain {:x?} life {} energy {} own {:?} sum {:?} near {:?} delve {:b} help {:x} most {} keep {:b} taps only {}",
            self.total,
            self.admit,
            self.fees,
            self.plain,
            self.life,
            self.energy,
            self.own,
            self.sum,
            self.near,
            self.delve,
            self.help,
            self.most,
            self.keep,
            self.taps_only
        )
    }
}
