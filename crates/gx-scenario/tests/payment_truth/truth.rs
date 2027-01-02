//! Can the play be paid for? Every order of activating mana abilities is tried.
//!
//! This is written from the rules (CR 118.3, 119.4, 601.2g, 601.2h, 602.2b, 605.3) and shares
//! nothing with the engine: not its payment judge, not its count of mana, not its reading of the
//! cards. It is slow and plain on purpose. Do not make it faster with what the engine knows.

use std::collections::BTreeSet;

use super::board::{Board, Paid, Play};
use super::cards::{self, ANY, Ability, Cards, Cost, Kind, Made, Perm, Pool, Power, UNITS, When};

/// Mana abilities that wait for their own mana at one time, at most.
const WAITING: usize = 4;
/// Permanents of a board, at most.
const PERMS: usize = 10;
/// Positions looked at before the search gives up.
const CAP: usize = 400_000;

/// One position while the play is being paid for. Sets are bit masks over the permanents.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct At {
    on: u16,
    tapped: u16,
    /// Permanents whose once-a-turn ability is used.
    used: u16,
    /// Cards from the battlefield that have left the graveyard again.
    exiled: u16,
    /// Cards that were in the graveyard before.
    yard: u8,
    /// Abilities announced whose mana is not paid yet, 1 and up, sorted; 0 is none. The player may
    /// activate others in between, even give up the permanent itself (CR 602.2b, 605.3a).
    waiting: [u8; WAITING],
    pool: Pool,
    life: i8,
    /// The counters on each permanent.
    marks: [u8; PERMS],
}

/// An ability on the board: of permanent `of`, there while permanent `by` is.
struct Here {
    of: usize,
    by: usize,
    a: Ability,
}

struct Table<'a> {
    perms: Vec<&'a Perm>,
    abilities: Vec<Here>,
    /// Life gained is multiplied by this.
    gain: i8,
    /// The ability that was announced before every other one: its number, 0 for none, and which of
    /// `abilities` it is with its colour picked.
    first: (u8, usize),
}

/// The mana abilities that may be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sources {
    /// Every one: the rules.
    All,
    /// Those whose whole cost is to tap their own permanent (the game option "taps only"). What
    /// such an ability does as it resolves, the life it takes too, is no part of its cost.
    TapsOnly,
    /// Those that only tap, and do nothing as they resolve but add mana: none of them is the player's
    /// to choose under automatic payment (docs/hld/05-cast-resolve.md, "Still asked").
    Plain,
}

impl Sources {
    fn allow(self, a: &Ability) -> bool {
        match self {
            Sources::All => true,
            Sources::TapsOnly => only_taps(&a.cost),
            Sources::Plain => only_taps(&a.cost) && a.life == 0 && !a.more,
        }
    }
}

fn only_taps(c: &Cost) -> bool {
    let more = !c.mana.is_empty() || c.life > 0 || c.sac_self || c.exile > 0 || c.marks > 0;
    c.tap && !more && c.sac.is_none() && c.tap_others.is_none()
}

fn has(set: u16, i: usize) -> bool {
    set >> i & 1 == 1
}

/// Every pool that can be left after paying `cost` from `p`. Small letters are not mana here:
/// [`ways`] has taken them out.
fn after(p: Pool, cost: &[u8]) -> BTreeSet<Pool> {
    let Some((&c, rest)) = cost.split_first() else {
        return BTreeSet::from([p]);
    };
    let mut out = BTreeSet::new();
    for (i, u) in UNITS.bytes().enumerate() {
        if p[i] > 0 && (c == b'1' || u == c || i == ANY) {
            let mut q = p;
            q[i] -= 1;
            out.append(&mut after(q, rest));
        }
    }
    out
}

/// Whether `p` pays `cost`: the coloured part first, then any mana for the rest.
fn pays(mut p: Pool, cost: &[u8]) -> bool {
    for &c in cost.iter().filter(|&&c| c != b'1') {
        let own = UNITS.bytes().position(|u| u == c).expect("a colour");
        let Some(i) = [own, ANY].into_iter().find(|&i| p[i] > 0) else {
            return false;
        };
        p[i] -= 1;
    }
    let generic = cost.iter().filter(|&&c| c == b'1').count();
    p.iter().map(|&n| usize::from(n)).sum::<usize>() >= generic
}

/// The mana and life of each way to choose between a colour and 2 life (CR 107.4f, 601.2b).
fn ways(cost: &Cost, more: usize) -> Vec<(Vec<u8>, i8)> {
    let mut out = vec![(vec![b'1'; more], cost.life)];
    for &c in &cost.mana {
        let mut next = Vec::new();
        for (m, l) in out {
            if c.is_ascii_lowercase() {
                next.push((m.clone(), l + 2));
            }
            let mut m = m;
            m.push(c.to_ascii_uppercase());
            next.push((m, l));
        }
        out = next;
    }
    out
}

/// `s` once ability `h`, number `tag`, is announced and waits for its mana at place `free`.
fn announced(s: At, h: &Here, (free, tag): (usize, u8)) -> At {
    let mut t = s;
    t.used |= u16::from(h.a.once) << h.of;
    t.waiting[free] = tag;
    t.waiting.sort_unstable_by(|a, b| b.cmp(a));
    t
}

impl Table<'_> {
    fn fits(&self, k: Kind, me: usize, j: usize) -> bool {
        self.perms[j].types.contains(&k.letter) && !(k.other && j == me)
    }

    /// Whether `j` is one only because another permanent makes it so.
    fn turned(&self, s: &At, j: usize, k: Kind) -> bool {
        let makes = |p: &Perm| p.turns.is_some_and(|(of, to)| to == k.letter && self.is(j, of));
        self.all().any(|i| has(s.on, i) && makes(self.perms[i]))
    }

    fn is(&self, j: usize, letter: u8) -> bool {
        self.perms[j].types.contains(&letter)
    }

    fn all(&self) -> std::ops::Range<usize> {
        0..self.perms.len()
    }

    fn power(&self, s: &At, i: usize) -> i32 {
        let count = |f: &dyn Fn(usize) -> bool| self.all().filter(|&j| f(j)).count() as i32;
        match self.perms[i].power {
            Power::Is(n) => n,
            Power::Yard(t, more) => {
                more + count(&|j| !has(s.on | s.exiled, j) && self.is(j, t))
            }
            Power::Untapped => count(&|j| {
                has(s.on & !s.tapped, j) && b"acl".iter().any(|&t| self.is(j, t))
            }),
        }
    }

    fn powers<'s>(&'s self, s: &'s At) -> impl Iterator<Item = i32> + 's {
        self.all()
            .filter(|&j| has(s.on, j) && self.is(j, b'c'))
            .map(|j| self.power(s, j))
    }

    fn allowed(&self, s: &At, h: &Here) -> bool {
        has(s.on, h.of)
            && has(s.on, h.by)
            && !(h.a.once && has(s.used, h.of))
            && match h.a.when {
                When::Always => true,
                When::TotalPower(n) => self.powers(s).sum::<i32>() >= n,
                When::OnePower(n) => self.powers(s).any(|p| p >= n),
            }
    }

    /// Every way to pay what `c` costs besides its mana, for permanent `me`.
    fn objects(&self, s: At, me: usize, c: &Cost) -> Vec<At> {
        if (c.tap && !has(s.on & !s.tapped, me)) || (c.life > 0 && s.life < c.life) || s.marks[me] < c.marks {
            return Vec::new();
        }
        let mut s = s;
        s.marks[me] -= c.marks;
        s.life -= c.life;
        s.tapped |= u16::from(c.tap) << me;
        let mut out = vec![s];
        if let Some((n, k)) = c.tap_others {
            for _ in 0..n {
                out = self.each(&out, |s, j| {
                    (has(s.on & !s.tapped, j) && self.fits(k, me, j)).then(|| At {
                        tapped: s.tapped | 1 << j,
                        ..*s
                    })
                });
            }
        }
        // What is exiled was in the graveyard before the sacrifice of the same cost: no card here
        // asks for both.
        for _ in 0..c.exile {
            let mut next = self.each(&out, |s, j| {
                (!has(s.on | s.exiled, j)).then(|| At {
                    exiled: s.exiled | 1 << j,
                    ..*s
                })
            });
            next.extend(out.iter().filter(|s| s.yard > 0).map(|s| At {
                yard: s.yard - 1,
                ..*s
            }));
            out = next;
        }
        if let Some(m) = c.marks_of {
            // CR 118.3, 122.1: those that are there now, and each of them once.
            let (times, n) = if m.one { (1, m.n) } else { (m.n, 1) };
            for _ in 0..times {
                out = self.each(&out, |s, j| {
                    let turned = self.turned(s, j, m.kind) && !(m.kind.other && j == me);
                    let fits = self.fits(m.kind, me, j) || turned;
                    let mut t = *s;
                    t.marks[j] = s.marks[j].checked_sub(n).filter(|_| has(s.on, j) && fits)?;
                    Some(t)
                });
            }
        }
        if let Some(k) = c.craft {
            // CR 702.167a: a card there was a permanent here that was given up for mana, or it is none of
            // the board's fillers.
            out = self.each(&out, |s, j| {
                (self.fits(k, me, j) && !has(s.exiled, j)).then(|| At {
                    on: s.on & !(1 << j),
                    tapped: s.tapped & !(1 << j),
                    exiled: s.exiled | 1 << j,
                    ..*s
                })
            });
        }
        if c.sac_self || c.sac.is_some() {
            out = self.each(&out, |s, j| {
                let it = if c.sac_self {
                    j == me
                } else {
                    c.sac.is_some_and(|k| self.fits(k, me, j))
                };
                (has(s.on, j) && it).then(|| At {
                    on: s.on & !(1 << j),
                    tapped: s.tapped & !(1 << j),
                    ..*s
                })
            });
        }
        out
    }

    fn each(&self, from: &[At], f: impl Fn(&At, usize) -> Option<At>) -> Vec<At> {
        from.iter()
            .flat_map(|s| self.all().filter_map(|j| f(s, j)).collect::<Vec<_>>())
            .collect()
    }

    /// The ability resolves at once (CR 605.3b).
    fn resolve(&self, s: At, h: &Here, out: &mut Vec<At>) {
        let mate = self
            .all()
            .any(|j| j != h.of && has(s.on, j) && self.is(j, b'm'));
        let life = match h.a.life {
            n if n > 0 && h.a.mate && !mate => 0,
            n if n > 0 => n * self.gain,
            n => n,
        };
        let greatest = || {
            let mut p = Pool::default();
            p[4] = self.powers(&s).max().unwrap_or(0).max(0) as u8;
            vec![p]
        };
        let made = match &h.a.made {
            Made::OneOf(all) => all.clone(),
            Made::GreatestPower => greatest(),
        };
        // CR 605.4a, 106.12a: what hears the tap adds its mana at once, if the cost has not taken it.
        let there = || self.all().filter(|&j| has(s.on, j)).map(|j| self.perms[j]);
        let is = |t: u8| {
            let turned = |p: &Perm| p.turns.is_some_and(|(of, to)| to == t && self.is(h.of, of));
            self.is(h.of, t) || there().any(turned)
        };
        let heard = there().filter_map(|p| p.hears).filter(|&(t, _)| h.a.cost.tap && is(t));
        let heard = heard.fold(Pool::default(), |a, (_, m)| std::array::from_fn(|i| a[i] + m[i]));
        for m in made {
            let mut t = s;
            t.life += life;
            for (p, n) in t.pool.iter_mut().zip(m.into_iter().zip(heard)) {
                *p += n.0 + n.1;
            }
            out.push(t);
        }
    }

    /// Every position one mana ability later.
    fn next(&self, s: At) -> Vec<At> {
        let mut out = Vec::new();
        for (n, h) in self.abilities.iter().enumerate() {
            let c = &h.a.cost;
            let tag = n as u8 + 1;
            // What is begun while it waits for its mana has resolved before it is paid for (CR 601.2g, 601.2h,
            // 602.2b, 605.3b).
            if tag == self.first.0 && s.waiting.iter().any(|&w| w != 0 && w != tag) {
                continue;
            }
            if let Some(at) = s.waiting.iter().position(|&w| w == tag) {
                let mut t = s;
                t.waiting[at] = 0;
                t.waiting.sort_unstable_by(|a, b| b.cmp(a));
                self.paid(t, h, &mut out);
            }
            // Only its mana (and life) is asked for: it can wait while others are activated.
            let waits = !c.mana.is_empty() && !c.tap && !c.sac_self && c.sac.is_none() && c.marks == 0;
            if waits {
                // It is not begun again before it has resolved (CR 605.3c).
                let same = |w: u8| w != 0 && (w == tag || (w, n) == self.first);
                if !s.waiting.into_iter().any(same)
                    && self.allowed(&s, h)
                    && let Some(free) = s.waiting.iter().position(|&w| w == 0)
                {
                    out.push(announced(s, h, (free, tag)));
                }
            } else if self.allowed(&s, h) {
                self.paid(s, h, &mut out);
            }
        }
        out
    }

    fn paid(&self, s: At, h: &Here, out: &mut Vec<At>) {
        for q in after(s.pool, &h.a.cost.mana) {
            for t in self.objects(At { pool: q, ..s }, h.of, &h.a.cost) {
                self.resolve(t, h, out);
            }
        }
    }
}

/// Whether some order of mana abilities pays for the board's play; `None` when there are too
/// many positions to say.
pub fn payable(cards: &Cards, b: &Board) -> Option<bool> {
    payable_from(cards, b, Sources::All)
}

/// [`payable`], with these mana abilities only.
pub fn payable_from(cards: &Cards, b: &Board, from: Sources) -> Option<bool> {
    let p = Payment::new(cards, b, from);
    p.can(vec![p.start])
}

/// Whether the mana of the board's play can be paid in one way only: a pip that takes 2 life in place of
/// its colour leaves the player a choice.
pub fn one_way(cards: &Cards, b: &Board) -> bool {
    Payment::new(cards, b, Sources::All).ways.len() == 1
}

/// One entry that a payment window may list: a mana ability, and the colour where it has a choice.
pub struct Entry {
    /// The permanent: its place in `perms`, or `None` for the one whose ability is paid for.
    pub of: Option<usize>,
    /// The engine numbers the abilities of a permanent from 0, one for each colour of a choice.
    pub index: usize,
    /// It can be announced now, and some order of mana abilities still pays for it and for the play. Its
    /// own mana may be made after that (CR 602.2b, 605.3a).
    pub leads: bool,
    /// The engine's design promises to list it only if it leads there: its permanent only taps for
    /// mana, and another of its abilities does lead there (docs/hld/05-cast-resolve.md, "A tap gives
    /// up the source's other abilities").
    pub promised: bool,
}

/// What the first payment window may list; empty where the pool pays already, and where the place
/// of an ability in the engine's numbers is not known here. `None`: too many positions.
pub fn window(cards: &Cards, b: &Board) -> Option<Vec<Entry>> {
    let mut p = Payment::new(cards, b, Sources::All);
    let mut out = Vec::new();
    if p.done(&p.start) {
        return Some(out);
    }
    let unknown = |p: &&Perm| {
        !p.grants.is_empty() || p.abilities.iter().any(|a| each_colour(&a.made).is_none())
    };
    if p.table.perms.iter().any(unknown) {
        return Some(out);
    }
    let first = usize::from(matches!(b.play, Play::Use(_)));
    let (perms, mut nth) = (p.table.perms.clone(), 0);
    for (of, perm) in perms.into_iter().enumerate() {
        let (mut index, before) = (0, out.len());
        for a in &perm.abilities {
            index += a.after;
            for made in each_colour(&a.made).into_iter().flatten() {
                let h = Here {
                    of,
                    by: of,
                    a: Ability { made, ..a.clone() },
                };
                out.push(Entry {
                    of: of.checked_sub(first),
                    index,
                    leads: p.leads(nth, h)?,
                    promised: false,
                });
                index += 1;
            }
            nth += 1;
        }
        let taps = perm.abilities.iter().all(|a| {
            only_taps(&Cost {
                life: 0,
                ..a.cost.clone()
            })
        });
        let leads = out[before..].iter().any(|e| e.leads);
        for e in &mut out[before..] {
            e.promised = taps && leads;
        }
    }
    Some(out)
}

/// The ability once for each colour that its player picks, in the order W, U, B, R, G, C; `None`
/// for a choice of more mana.
fn each_colour(made: &Made) -> Option<Vec<Made>> {
    let Made::OneOf(all) = made else {
        return Some(vec![made.clone()]);
    };
    let single = |m: &Pool| m.iter().sum::<u8>() == 1;
    if all.len() == 1 && all[0][ANY] == 0 {
        return Some(vec![made.clone()]);
    }
    if !all.iter().all(single) {
        return None;
    }
    let picks = (0..ANY).filter(|&c| all.iter().any(|m| m[c] == 1 || (m[ANY] == 1 && c < 5)));
    let one = |c: usize| {
        let mut one = Pool::default();
        one[c] = 1;
        Made::OneOf(vec![one])
    };
    Some(picks.map(one).collect())
}

/// The play of a board, to be paid for.
struct Payment<'a> {
    table: Table<'a>,
    /// Its mana and life, each way.
    ways: Vec<(Vec<u8>, i8)>,
    /// Its other costs.
    rest: Cost,
    start: At,
}

impl<'a> Payment<'a> {
fn new(cards: &'a Cards, b: &Board, from: Sources) -> Payment<'a> {
    let mut perms: Vec<&Perm> = Vec::new();
    let cost = match &b.play {
        Play::Cast(s) => &cards.spell(s).cost,
        Play::Use(h) => {
            let host = cards.host(h);
            perms.push(&host.perm);
            &host.cost
        }
    };
    perms.extend(b.perms.iter().map(|p| cards.perm(p)));
    let mut marks = [0; PERMS];
    let host = match &b.play {
        Play::Use(h) => Some(h),
        Play::Cast(_) => None,
    };
    for (n, word) in marks.iter_mut().zip(host.into_iter().chain(&b.perms)) {
        *n = cards::counters(word);
    }
    let life_mod = b.life_mod.as_ref().map(|m| cards.life_mod(m));
    perms.extend(life_mod.map(|m| &m.0));
    let mut abilities = Vec::new();
    for (of, p) in perms.iter().enumerate() {
        abilities.extend(p.abilities.iter().map(|a| Here {
            of,
            by: of,
            a: a.clone(),
        }));
        for (by, g) in perms.iter().enumerate() {
            let given = g.grants.iter().filter(|(t, _)| p.types.contains(t));
            abilities.extend(given.map(|(_, a)| Here {
                of,
                by,
                a: a.clone(),
            }));
        }
    }
    abilities.retain(|h: &Here| from.allow(&h.a));
    let table = Table {
        gain: life_mod.map_or(1, |m| m.1),
        first: (0, 0),
        perms,
        abilities,
    };
    let rest = Cost {
        life: 0,
        ..cost.clone()
    };
    let ways = ways(cost, if b.dear { 2 } else { 0 });
    let perms = table.perms.len();
    let start = At {
        on: ((1u32 << perms) - 1) as u16,
        tapped: 0,
        used: 0,
        exiled: 0,
        yard: b.yard,
        waiting: [0; WAITING],
        pool: super::cards::pool(&b.pool),
        life: b.life,
        marks,
    };
    Payment {
        table,
        ways,
        rest,
        start,
    }
}

    /// Whether the play is paid for as things stand.
    fn done(&self, s: &At) -> bool {
        let mana_and_life = |w: &(Vec<u8>, i8)| (w.1 == 0 || s.life >= w.1) && pays(s.pool, &w.0);
        s.waiting[0] == 0
            && self.ways.iter().any(mana_and_life)
            && !self.table.objects(*s, 0, &self.rest).is_empty()
    }

    /// Whether some order pays that begins with `h`, announced now.
    fn leads(&mut self, nth: usize, h: Here) -> Option<bool> {
        if !self.table.allowed(&self.start, &h) {
            return Some(false);
        }
        let mut after = Vec::new();
        if h.a.cost.mana.is_empty() {
            self.table.paid(self.start, &h, &mut after);
            return self.can(after);
        }
        // It is one more ability of the board as long as this is asked.
        let tag = self.table.abilities.len() as u8 + 1;
        after.push(announced(self.start, &h, (0, tag)));
        self.table.abilities.push(h);
        self.table.first = (tag, nth);
        let can = self.can(after);
        self.table.first = (0, 0);
        self.table.abilities.pop();
        can
    }

    /// Whether some order of mana abilities pays from one of these positions.
    fn can(&self, mut todo: Vec<At>) -> Option<bool> {
        let mut seen: BTreeSet<At> = todo.iter().copied().collect();
        while let Some(s) = todo.pop() {
            if self.done(&s) {
                return Some(true);
            }
            if seen.len() > CAP {
                return None;
            }
            let next = self.table.next(s).into_iter();
            todo.extend(next.filter(|t| seen.insert(*t)));
        }
        Some(false)
    }
}

/// What is so after the player taps every permanent of the board for mana, in order, while paying.
/// The board's mana abilities cost nothing but the tap and leave nothing to choose, and the mana
/// first suffices after the last one (`deal::pay` deals only such boards; `None` for another, and
/// where the player is left without life: the game ends).
///
/// Mana first: a cost that the life left cannot pay takes the whole play back (CR 118.3, 119.4,
/// 601.2h, 734.1), and then no question about the mana has a meaning. So the tap after which no order
/// pays any more, though legal (CR 605.3a), gives the player nothing but the same choice again: the
/// engine's design leaves it out while another answer pays (docs/hld/05-cast-resolve.md, "What the
/// window lists"). Else the player says which mana is spent wherever two ways leave different mana
/// (CR 118.3a).
pub fn paid(cards: &Cards, b: &Board) -> Option<Paid> {
    let cost = match &b.play {
        Play::Cast(s) => &cards.spell(s).cost,
        Play::Use(h) => &cards.host(h).cost,
    };
    let start = super::cards::pool(&b.pool);
    let (mut pool, mut life) = (start, b.life);
    for p in &b.perms {
        if pays(pool, &cost.mana) {
            return None;
        }
        let a = cards.perm(p).abilities.first()?;
        let plain = a.cost.tap && a.cost.mana.is_empty() && a.cost.life == 0 && !a.mate;
        let Made::OneOf(made) = &a.made else {
            return None;
        };
        if !plain || made.len() != 1 || made[0][ANY] > 0 {
            return None;
        }
        for (p, n) in pool.iter_mut().zip(made[0]) {
            *p += n;
        }
        life += a.life;
    }
    if !pays(pool, &cost.mana) || life == cost.life {
        return None;
    }
    let count = |p: &Pool| p.iter().sum::<u8>();
    if life < cost.life {
        let taken_back = Paid::Done {
            pool: count(&start),
            life: b.life,
        };
        return Some(lost_at(cards, b)?.map_or(taken_back, Paid::NotOffered));
    }
    let left = after(pool, &cost.mana);
    Some(if left.len() > 1 {
        Paid::Asked
    } else {
        Paid::Done {
            pool: left.iter().map(count).sum(),
            life: life - cost.life,
        }
    })
}

/// The first permanent of a `pay` board after whose tap no order of mana abilities pays, while one did
/// before it; `Some(None)` where none did from the start.
fn lost_at(cards: &Cards, b: &Board) -> Option<Option<usize>> {
    let p = Payment::new(cards, b, Sources::All);
    if !p.can(vec![p.start])? {
        return Some(None);
    }
    let first = usize::from(matches!(b.play, Play::Use(_)));
    let mut at = p.start;
    for i in 0..b.perms.len() {
        let mine = p.table.abilities.iter().find(|h| h.of == first + i)?;
        let mut after = Vec::new();
        p.table.paid(at, mine, &mut after);
        at = *after.first()?;
        if !p.can(after)? {
            return Some(Some(i));
        }
    }
    Some(None)
}
