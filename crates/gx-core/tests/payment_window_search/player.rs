//! The player of `payment_window_search`: what the rules allow at each question of a payment, and
//! from which positions some way pays. It knows nothing of the engine.

use std::collections::BTreeMap;

use super::{Act, CARDS, CREATURE, Cost, Made, Mode, Pool, limits, ty};

/// A position of the player: a bit for each permanent tapped, tapped to help to pay (it can no
/// more be given up for mana, CR 601.2h) and gone; what else is left; and the generic pips due,
/// those that tapped creatures pay among them.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct At {
    pub tapped: u8,
    pub held: u8,
    pub gone: u8,
    pub hand: u8,
    pub yard: u8,
    pub life: u8,
    /// The counters on the source of [`super::counters`], of which a board has one, or the uses left of that of
    /// [`limits`].
    pub marks: u8,
    pub free: Pool,
    pub bound: Pool,
    pub due: u8,
    /// The coloured pips due.
    pub pips: [u8; 3],
    /// The mana abilities announced and not yet paid for (CR 602.2b, 605.3a), the last one last:
    /// [`mark`] of each, and 0 for none.
    pub under: [u8; UNDER],
}

/// So many mana abilities under way at once are played.
pub const UNDER: usize = 3;

/// Ability `i` of the permanent `p` as an entry of [`At::under`].
const fn mark(p: u8, i: u8) -> u8 {
    1 + p * 8 + i
}

impl At {
    /// How many abilities are under way: so many windows the player stands in, inside the first.
    pub fn deep(&self) -> usize {
        self.under.iter().filter(|u| **u != 0).count()
    }
    /// The ability announced last.
    fn top(&self) -> Option<(u8, u8)> {
        let u = self.under.iter().rfind(|u| **u != 0)?;
        Some(((u - 1) / 8, (u - 1) % 8))
    }
    /// The permanents whose ability is under way, a bit each: their `{T}` is not paid yet.
    pub fn waits(&self) -> u8 {
        self.under.iter().filter(|u| **u != 0).fold(0, |m, u| m | 1 << ((u - 1) / 8))
    }
}

/// The question a payment stands at. A mana ability is a permanent and its place there.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Ask {
    /// Which mana ability, whether to get help, or to pay now.
    Window,
    /// Which mana pays the ability's own cost.
    Unit(u8, u8),
    /// Which object pays it: so many are left to pick.
    Object(u8, u8, u8),
    /// Which colour the ability adds: so many are left to pick.
    Colour(u8, u8, u8),
    /// Which more creatures to tap to help to pay, these being picked.
    Convoke(u8),
    /// Which more cards to exile for it, so many being picked.
    Delve(u8),
    /// Which creature to sacrifice or tap for the rest of the cost.
    Leg,
    /// Which object pays this pick of an ability's own cost ([`super::own`]).
    Own(u8),
    Paid,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Move {
    Ability(u8, u8),
    /// The mana at this place, from the restricted half of the pool or not.
    Unit(bool, u8),
    Permanent(u8),
    /// A card in hand or in the graveyard: they are all alike.
    Card,
    Colour(u8),
    Help,
    Done,
    /// Give the payment up. No move of the player's: the way out of a window that cannot pay.
    Leave,
}

/// What is paid: the board's cards, and the mode.
pub struct Bill<'a> {
    pub cards: &'a [usize],
    pub mode: Mode,
    /// What tapped creatures pay is settled as they are tapped, as many coloured pips as they
    /// can, whatever else could pay ([`Bill::settled`]): one way to pay among others, and the
    /// engine's until #7012.
    pub fixed: bool,
}

impl Bill<'_> {
    pub fn all(&self) -> std::ops::Range<u8> {
        0..self.cards.len() as u8
    }
    /// Whether a mana ability on the board costs mana and nothing that runs out, or is one of [`limits`]:
    /// the engine picks that mana, and its window keeps the way out.
    pub fn circles(&self) -> bool {
        let limited = |c| matches!(c, Cost::Counters(_) | Cost::Untap(_) | Cost::Twice);
        let free = |c| matches!(c, Cost::None | Cost::Big) || limited(c);
        let acts = |&c: &usize| CARDS[c].acts.iter().any(|a| a.pay != 0 && !a.tap && free(a.cost));
        self.cards.iter().any(acts)
    }
    pub fn act(&self, p: u8, i: u8) -> &'static Act {
        &CARDS[self.cards[usize::from(p)]].acts[usize::from(i)]
    }
    pub fn is(&self, p: u8, types: u16) -> bool {
        CARDS[self.cards[usize::from(p)]].types & types != 0
    }
    /// Whether `pool` and the permanents `held` (a bit each), tapped to help, pay the coloured
    /// pips `pips` and `due` more: each permanent pays for one pip of a colour it has or one
    /// generic pip (CR 702.51a), whichever the player says as the total is paid (CR 601.2h).
    fn covers(&self, pool: Pool, held: u8, pips: [u8; 3], due: u8) -> bool {
        if held == 0 {
            let owed = pips.iter().sum::<u8>() + due;
            return (0..3).all(|k| pool[k] >= pips[k]) && pool.iter().sum::<u8>() >= owed;
        }
        let (p, rest) = (held.trailing_zeros() as u8, held & (held - 1));
        let hues = CARDS[self.cards[usize::from(p)]].hues();
        let coloured = |k: usize| {
            let mut left = pips;
            left[k] = left[k].wrapping_sub(1);
            hues & 1 << k != 0 && pips[k] > 0 && self.covers(pool, rest, left, due)
        };
        (0..3).any(coloured) || due > 0 && self.covers(pool, rest, pips, due - 1)
    }
    /// Whether the permanents `held` can all help to pay, whatever mana joins them.
    fn helps(&self, at: At, picked: u8) -> bool {
        self.covers([u8::MAX / 4; 4], self.owing(at) | picked, at.pips, at.due)
    }
    /// The permanents tapped to help whose pips are not settled.
    fn owing(&self, at: At) -> u8 {
        if self.mode == Mode::Convoke && !self.fixed {
            at.held
        } else {
            0
        }
    }
    /// `at` with what the creatures `picked` pay taken off: each in turn takes the first pip of
    /// a colour it has, one that another holds if that one can move, and else a generic pip.
    fn settled(&self, mut at: At, picked: u8) -> At {
        let who: Vec<u8> = self.all().filter(|p| picked & 1 << p != 0).collect();
        let hues = |i: usize| CARDS[self.cards[usize::from(who[i])]].hues();
        let mut takes = vec![None; who.len()];
        fn seat(
            i: usize,
            hues: &dyn Fn(usize) -> u8,
            left: &mut [u8; 3],
            takes: &mut [Option<usize>],
            seen: &mut u8,
        ) -> bool {
            for k in 0..3 {
                if hues(i) & 1 << k == 0 || *seen & 1 << k != 0 {
                    continue;
                }
                *seen |= 1 << k;
                let open = left[k] > 0;
                left[k] -= u8::from(open);
                if open
                    || (0..takes.len())
                        .any(|j| takes[j] == Some(k) && seat(j, hues, left, takes, seen))
                {
                    takes[i] = Some(k);
                    return true;
                }
            }
            false
        }
        for i in 0..who.len() {
            seat(i, &hues, &mut at.pips, &mut takes, &mut 0);
        }
        at.due -= takes.iter().filter(|t| t.is_none()).count() as u8;
        at
    }
    /// The permanents that pay `cost`, or one object of it, at `at`.
    pub fn payers(&self, at: At, cost: Cost) -> Vec<u8> {
        let fit = |&p: &u8| match cost {
            Cost::Sacrifice(t) => self.is(p, t) && (at.gone | at.held) & 1 << p == 0,
            Cost::Tap(_) => self.is(p, ty::CREATURE) && (at.gone | at.tapped) & 1 << p == 0,
            _ => false,
        };
        self.all().filter(fit).collect()
    }
    /// Whether a creature of the board has power 4 or more: a `WARDEN` that is untapped, an
    /// `ECHO` while no land is, or a `SWARM` while no two creatures are.
    fn big(&self, at: At) -> bool {
        let is = |p: u8, name| at.gone >> p & 1 == 0 && CARDS[self.cards[usize::from(p)]].name == name;
        let up = |p: u8| (at.gone | at.tapped) >> p & 1 == 0;
        let lands = self.all().any(|p| self.is(p, ty::LAND) && up(p));
        let many = self.all().filter(|&p| self.is(p, ty::CREATURE) && up(p)).count();
        self.all().any(|p| {
            is(p, "WARDEN") && up(p) || is(p, "ECHO") && !lands || is(p, "SWARM") && many < 2
        })
    }
    /// The position after ability `i` of `p` began and `{T}` is set aside for it, if every part of its
    /// cost but the mana can be paid (CR 118.3). That may be made later (CR 602.2b, 605.3a).
    pub fn begin(&self, at: At, p: u8, i: u8) -> Option<At> {
        let (a, me, mut s) = (self.act(p, i), 1 << p, at);
        if at.gone & me != 0 || a.tap && at.tapped & me != 0 {
            return None;
        }
        if a.tap {
            s.tapped |= me;
        }
        if a.cost == Cost::Twice {
            s.marks = s.marks.checked_sub(1)?;
        }
        self.can(s, p, i).then_some(s)
    }
    /// Whether the cost of ability `i` of `p` can be paid but for the mana, its `{T}` set aside.
    fn can(&self, at: At, p: u8, i: u8) -> bool {
        let (a, me) = (self.act(p, i), 1 << p);
        let there = at.gone & me == 0 || !a.tap && a.cost != Cost::Itself;
        there && match a.cost {
            Cost::None => true,
            Cost::Itself => at.held & me == 0,
            Cost::Sacrifice(_) => !self.payers(at, a.cost).is_empty(),
            Cost::Tap(n) => self.payers(at, a.cost).len() >= n.into(),
            Cost::Discard => at.hand > 0,
            Cost::Exile => at.yard > 0,
            Cost::TwoLife => at.life >= 2,
            Cost::Big => self.big(at),
            Cost::Counters(n) => at.marks >= n,
            Cost::Untap(_) => at.tapped & !at.gone & me != 0,
            // It counts as it is activated ([`Self::begin`]).
            Cost::Twice => true,
        }
    }
    /// Pays for the ability announced last, if the pool and the board can.
    fn paid(&self, mut at: At, (p, i): (u8, u8)) -> Option<(At, Ask)> {
        let mana: u8 = (0..4).filter(|&k| self.act(p, i).takes(k)).map(|k| at.free[k] + at.bound[k]).sum();
        if mana < self.act(p, i).pay || !self.can(at, p, i) {
            return None;
        }
        let last = at.deep() - 1;
        at.under[last] = 0;
        Some((at, Ask::Unit(p, i)))
    }
    /// `at` and the next question of ability `i` of `p`, whose mana and `{T}` are paid.
    pub fn costs(&self, mut at: At, p: u8, i: u8) -> (At, Ask) {
        match self.act(p, i).cost {
            Cost::Sacrifice(_) | Cost::Discard | Cost::Exile => return (at, Ask::Object(p, i, 1)),
            Cost::Tap(n) => return (at, Ask::Object(p, i, n)),
            Cost::None | Cost::Big | Cost::Twice => {}
            Cost::Untap(_) => at.tapped &= !(1 << p),
            Cost::Itself => (at.gone, at.yard) = (at.gone | 1 << p, at.yard + 1),
            Cost::TwoLife => at.life -= 2,
            Cost::Counters(n) => at.marks -= n,
        }
        self.adds(at, p, i)
    }
    /// The same with every cost paid: the ability adds its mana (CR 605.3b).
    pub fn adds(&self, mut at: At, p: u8, i: u8) -> (At, Ask) {
        let (pool, made) = match self.act(p, i).made {
            Made::Any(n) => return (at, Ask::Colour(p, i, n)),
            Made::Of(m) => (&mut at.free, m),
            // CR 119.3: a loss is no cost, so it needs no life to be there.
            Made::Hurts(m) => {
                at.life = at.life.saturating_sub(1);
                (&mut at.free, m)
            }
            Made::Bound(m) => (&mut at.bound, m),
            Made::None => return (at, Ask::Window),
        };
        (0..4).for_each(|k| pool[k] += made[k]);
        (at, Ask::Window)
    }
    /// Whether the pool pays what is due (CR 601.2h); restricted mana pays for an ability only.
    pub fn pays(&self, at: At) -> bool {
        let usable = |k: usize| {
            at.free[k]
                + if self.mode.ability() {
                    at.bound[k]
                } else {
                    0
                }
        };
        // CR 119.4: a cost of life needs that life to be there.
        (self.mode != Mode::Life || at.life >= 2)
            && self.covers(std::array::from_fn(usable), self.owing(at), at.pips, at.due)
    }
    /// Every legal answer to `ask` at `at`, and where it leads.
    pub fn moves(&self, at: At, ask: Ask) -> Vec<(Move, At, Ask)> {
        let creatures = |no: u8| {
            self.payers(
                At {
                    tapped: at.tapped | no,
                    ..at
                },
                Cost::Tap(1),
            )
        };
        let mut out = vec![];
        match ask {
            Ask::Paid => {}
            Ask::Window => {
                for p in self.all() {
                    for i in 0..CARDS[self.cards[usize::from(p)]].acts.len() as u8 {
                        // It is not announced again before it has resolved (CR 605.3c).
                        let one = limits::one(self.cards, p) && at.waits() >> p & 1 != 0;
                        if one || at.under.contains(&mark(p, i)) {
                            continue;
                        }
                        let Some(mut s) = self.begin(at, p, i) else {
                            continue;
                        };
                        let (s, next) = if self.act(p, i).pay == 0 {
                            self.costs(s, p, i)
                        } else if let Some(u) = s.under.get_mut(at.deep()) {
                            *u = mark(p, i);
                            (s, Ask::Window)
                        } else {
                            continue;
                        };
                        out.push((Move::Ability(p, i), s, next));
                    }
                }
                if let Some(last) = at.top() {
                    out.extend(self.paid(at, last).map(|(s, q)| (Move::Done, s, q)));
                    return out;
                }
                match self.mode {
                    Mode::Convoke if creatures(0).iter().any(|q| self.helps(at, 1 << q)) => {
                        out.push((Move::Help, at, Ask::Convoke(0)));
                    }
                    Mode::Delve if at.due > 0 && at.yard > 0 => {
                        out.push((Move::Help, at, Ask::Delve(0)));
                    }
                    _ => {}
                }
                // The source a cost gives up is still there to be given up (CR 118.3, 601.2h).
                let there = !matches!(self.mode, Mode::Given | Mode::Drum | Mode::DrumByHand) || at.gone >> (self.cards.len() - 1) & 1 == 0;
                if let (true, Mode::Own(o)) = (self.pays(at), self.mode) {
                    out.extend(self.own_begun(at, o).map(|(s, q)| (Move::Done, s, q)));
                } else if self.pays(at) && there {
                    let more = matches!(self.mode, Mode::Sacrifice | Mode::Relic | Mode::Drum | Mode::DrumByHand);
                    out.push((Move::Done, at, if more { Ask::Leg } else { Ask::Paid }));
                }
            }
            Ask::Unit(p, i) => {
                for (bound, k) in [false, true]
                    .iter()
                    .flat_map(|&b| (0..4).map(move |k| (b, k)))
                {
                    let mut s = at;
                    let pool = if bound { &mut s.bound } else { &mut s.free };
                    if pool[k] > 0 && self.act(p, i).takes(k) {
                        pool[k] -= 1;
                        let (s, next) = self.costs(s, p, i);
                        out.push((Move::Unit(bound, k as u8), s, next));
                    }
                }
            }
            Ask::Object(p, i, left) => {
                let cost = self.act(p, i).cost;
                let mut push = |m, s| {
                    let (s, next) = match left {
                        1 => self.adds(s, p, i),
                        n => (s, Ask::Object(p, i, n - 1)),
                    };
                    out.push((m, s, next));
                };
                match cost {
                    Cost::Discard => {
                        push(
                            Move::Card,
                            At {
                                hand: at.hand - 1,
                                yard: at.yard + 1,
                                ..at
                            },
                        );
                    }
                    Cost::Exile => push(
                        Move::Card,
                        At {
                            yard: at.yard - 1,
                            ..at
                        },
                    ),
                    _ => {
                        for q in self.payers(at, cost) {
                            push(
                                Move::Permanent(q),
                                match cost {
                                    Cost::Tap(_) => At {
                                        tapped: at.tapped | 1 << q,
                                        ..at
                                    },
                                    _ => At {
                                        gone: at.gone | 1 << q,
                                        yard: at.yard + 1,
                                        ..at
                                    },
                                },
                            );
                        }
                    }
                }
            }
            Ask::Colour(p, i, left) => {
                for k in 0..3 {
                    let mut s = at;
                    s.free[usize::from(k)] += 1;
                    let next = if left == 1 {
                        Ask::Window
                    } else {
                        Ask::Colour(p, i, left - 1)
                    };
                    out.push((Move::Colour(k), s, next));
                }
            }
            Ask::Convoke(picked) => {
                for q in creatures(picked) {
                    if self.helps(at, picked | 1 << q) {
                        out.push((Move::Permanent(q), at, Ask::Convoke(picked | 1 << q)));
                    }
                }
                if picked != 0 {
                    let s = At {
                        tapped: at.tapped | picked,
                        held: at.held | picked,
                        ..at
                    };
                    let s = if self.fixed {
                        self.settled(s, picked)
                    } else {
                        s
                    };
                    out.push((Move::Done, s, Ask::Window));
                }
            }
            Ask::Delve(n) => {
                if n < at.due.min(at.yard) {
                    out.push((Move::Card, at, Ask::Delve(n + 1)));
                }
                if n > 0 {
                    out.push((
                        Move::Done,
                        At {
                            yard: at.yard - n,
                            due: at.due - n,
                            ..at
                        },
                        Ask::Window,
                    ));
                }
            }
            Ask::Own(k) => out = self.own_moves(at, k),
            Ask::Leg if self.mode == Mode::Sacrifice => {
                for q in self.payers(at, CREATURE) {
                    let s = At {
                        gone: at.gone | 1 << q,
                        yard: at.yard + 1,
                        ..at
                    };
                    out.push((Move::Permanent(q), s, Ask::Paid));
                }
            }
            Ask::Leg => {
                for q in creatures(0) {
                    let s = At {
                        tapped: at.tapped | 1 << q,
                        ..at
                    };
                    out.push((Move::Permanent(q), s, Ask::Paid));
                }
            }
        }
        out
    }
    /// Every position the payment reaches from `start`, and whether some way from it pays.
    pub fn finishes(&self, start: At) -> BTreeMap<(At, Ask), bool> {
        let first = (start, Ask::Window);
        let mut from: BTreeMap<(At, Ask), Vec<(At, Ask)>> = BTreeMap::from([(first, vec![])]);
        let mut open = vec![first];
        while let Some(at) = open.pop() {
            for (_, s, ask) in self.moves(at.0, at.1) {
                let before = from.entry((s, ask)).or_insert_with(|| {
                    open.push((s, ask));
                    vec![]
                });
                before.push(at);
            }
        }
        let mut out: BTreeMap<_, _> = from.keys().map(|&k| (k, false)).collect();
        open = from.keys().copied().filter(|k| k.1 == Ask::Paid).collect();
        while let Some(at) = open.pop() {
            if !out.insert(at, true).unwrap() {
                open.extend(&from[&at]);
            }
        }
        out
    }
    /// Whether `a` and `b` are one answer: they name permanents that nothing tells apart.
    pub fn alike(&self, at: At, ask: Ask, a: Move, b: Move) -> bool {
        let same = |p: u8, q: u8| {
            let picked = if let Ask::Convoke(m) = ask { m } else { 0 };
            let asks = |x: u8| matches!(ask, Ask::Object(s, ..) if s == x);
            let bits = |x: u8| [at.tapped, at.held, at.gone, picked].map(|m| m >> x & 1);
            self.cards[usize::from(p)] == self.cards[usize::from(q)]
                && bits(p) == bits(q)
                && asks(p) == asks(q)
        };
        match (a, b) {
            (Move::Ability(p, i), Move::Ability(q, j)) => i == j && same(p, q),
            (Move::Permanent(p), Move::Permanent(q)) => same(p, q),
            _ => a == b,
        }
    }
    pub fn name(&self, p: u8) -> String {
        format!("{}@{p}", CARDS[self.cards[usize::from(p)]].name)
    }
    pub fn say(&self, m: Move) -> String {
        match m {
            Move::Ability(p, i) => format!("{}.{i}", self.name(p)),
            Move::Permanent(p) => self.name(p),
            Move::Unit(bound, k) => {
                format!(
                    "{}{}",
                    if bound { "bound " } else { "" },
                    "BRGC".as_bytes()[k as usize] as char
                )
            }
            Move::Colour(k) => ["B", "R", "G"][usize::from(k)].into(),
            m => format!("{m:?}").to_lowercase(),
        }
    }
    /// The question in words, for the reader and for the rows of [`known`]; in a window, what the
    /// answer `m` there is.
    pub fn question(&self, ask: Ask, m: Option<Move>) -> &'static str {
        match ask {
            Ask::Window => match m {
                None => "window",
                Some(Move::Ability(p, i)) => match self.act(p, i).cost {
                    Cost::Tap(_) => "tapping-source",
                    Cost::Sacrifice(_) => "sacrificing-source",
                    _ => "source",
                },
                Some(Move::Help) => "help",
                Some(_) => "pay-now",
            },
            Ask::Unit(..) => "unit",
            Ask::Object(p, i, _) => match self.act(p, i).cost {
                Cost::Tap(_) => "tap",
                Cost::Sacrifice(_) => "sacrifice",
                _ => "card",
            },
            Ask::Colour(..) => "colour",
            Ask::Convoke(_) => "convoke",
            Ask::Delve(_) => "delve",
            Ask::Leg | Ask::Own(_) => "leg",
            Ask::Paid => "play",
        }
    }
}
