//! A small board and what a resolving ability does to it, worked out by hand-written rules.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".
//! This is the expected side of every proof case: it reads [`super::text`] and the comprehensive
//! rules, and never the engine, the compiled program or a run. Where a text needs a rule that is
//! not written here, the answer is `None` and the card gets no case.

mod act;
mod after;
mod ask;
mod library;
mod more;
mod pay;
mod step;

use super::text::{Aim, Cond, Filt, Kind, Num, Op, Sel, Target, Token, Who};
use crate::template::expand::units;
use crate::template::face::{Face, Sym};
pub use more::{Before, More};

/// Where a thing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Field,
    Stack,
    Hand,
    Yard,
    Exile,
    Library,
    /// A token that left the battlefield is nowhere (CR 111.7, 111.8).
    Gone,
}

/// What is printed on a card, or defined for a token.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// Tells cards of one name from others: a name is never written here.
    pub name: String,
    pub cost: Vec<Sym>,
    pub types: Vec<String>,
    pub subtypes: Vec<String>,
    pub supertypes: Vec<String>,
    pub colours: Vec<char>,
    pub keywords: Vec<String>,
    pub size: Option<(i64, i64)>,
    pub mana_value: i64,
}

impl Facts {
    pub fn of(f: &Face) -> Facts {
        Facts {
            name: f.oracle_id.clone(),
            cost: f.cost.clone(),
            types: f.types.clone(),
            subtypes: f.subtypes.clone(),
            supertypes: f.supertypes.clone(),
            colours: f.colours.clone(),
            keywords: f.keywords.clone(),
            size: f.size,
            mana_value: i64::from(units(&f.cost, 0)),
        }
    }

    fn token(t: &Token) -> Facts {
        Facts {
            name: format!("token {}", t.subtypes.join(" ")),
            cost: Vec::new(),
            types: t.types.clone(),
            subtypes: t.subtypes.clone(),
            supertypes: t.supertypes.clone(),
            colours: t.colours.clone(),
            keywords: t.keywords.clone(),
            size: t.size,
            mana_value: 0,
        }
    }

    pub(super) fn is(&self, t: &str) -> bool {
        self.types.iter().any(|x| x == t)
    }
}

/// One named object of the board.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    /// Its handle, without the `@`.
    pub tag: String,
    /// What is printed on it.
    pub print: Facts,
    /// What it is now: effects may change that.
    pub card: Facts,
    pub owner: usize,
    /// Its controller; its last one once it left the battlefield (CR 608.2h).
    pub ctl: usize,
    pub zone: Zone,
    pub tapped: bool,
    pub damage: i64,
    pub counters: Vec<(String, i64)>,
    pub pump: (i64, i64),
    pub granted: Vec<String>,
    /// Keywords an effect took from it.
    pub lost: Vec<String>,
    pub token: bool,
    /// It changed zones while the ability resolved, so it is a new object (CR 400.7).
    pub moved: bool,
    /// Entered the battlefield this turn (CR 302.6).
    pub sick: bool,
    /// The zone it moved from on its last zone change (CR 610.3).
    pub last_zone: Zone,
    /// How many times it did.
    pub turns: u32,
    /// Its size as it last was on the battlefield (CR 608.2h).
    last: Option<(i64, i64)>,
}

impl Thing {
    pub fn new(tag: &str, card: Facts, owner: usize, zone: Zone) -> Thing {
        Thing {
            tag: tag.into(),
            print: card.clone(),
            card,
            owner,
            ctl: owner,
            zone,
            tapped: false,
            damage: 0,
            counters: Vec::new(),
            pump: (0, 0),
            granted: Vec::new(),
            lost: Vec::new(),
            token: false,
            moved: false,
            sick: false,
            last_zone: zone,
            turns: 0,
            last: None,
        }
    }

    pub fn creature(&self) -> bool {
        self.card.is("Creature")
    }

    /// Power and toughness: the printed size, then counters and pumps (CR 613.4b, 613.4c).
    pub fn size(&self) -> Option<(i64, i64)> {
        let (mut p, mut t) = self.card.size?;
        for (k, n) in &self.counters {
            let Some((a, b)) = k.split_once('/') else {
                continue;
            };
            p += n * a.parse::<i64>().ok()?;
            t += n * b.parse::<i64>().ok()?;
        }
        Some((p + self.pump.0, t + self.pump.1))
    }

    /// Whether it has a keyword: printed, given, or from a counter (CR 122.1b).
    pub fn has(&self, k: &str) -> bool {
        let same = |c: &(String, i64)| c.0.replace('-', "").eq_ignore_ascii_case(k);
        self.counters.iter().any(same)
            || self
                .card
                .keywords
                .iter()
                .chain(&self.granted)
                .any(|x| x == k)
    }
}

/// What a target word chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Seat(usize),
    Thing(usize),
}

/// A question a resolving ability asks: who answers, what is and is not offered, the answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub seat: usize,
    pub offered: Vec<String>,
    pub not: Vec<String>,
    pub answers: Vec<String>,
}

/// The board: seats 1 to 4 (index 0 unused), named things, and blank cards by count.
#[derive(Clone, Debug, PartialEq)]
pub struct World {
    /// The step its facts are stated in, when the ability's controller has priority again.
    pub step: &'static str,
    /// The ability's controller.
    pub you: usize,
    /// The ability's source among `things`.
    pub this: usize,
    pub x: i64,
    pub things: Vec<Thing>,
    pub life: [i64; 5],
    pub hand: [i64; 5],
    pub library: [i64; 5],
    pub yard: [i64; 5],
    /// The choices of each target word.
    pub picks: Vec<Vec<Pick>>,
    /// The named cards on top of the caster's library, from the top.
    pub deck: Vec<usize>,
    /// The questions asked so far, in order.
    pub asks: Vec<Ask>,
    /// Results, names, payments and players' counters.
    pub more: More,
}

impl World {
    fn seats(&self, w: &Who) -> Option<Vec<usize>> {
        let all = 1..=4;
        let picked = |n: &usize| self.picks.get(*n);
        let thing = |n: &usize| match picked(n)?.first()? {
            Pick::Thing(i) => self.things.get(*i),
            Pick::Seat(_) => None,
        };
        Some(match w {
            Who::You => vec![self.you],
            Who::Opponents | Who::Others => all.filter(|s| *s != self.you).collect(),
            Who::All => all.collect(),
            Who::Bound(k) => vec![*self.more.bound.get(k)?],
            Who::ControllerOf(n) => vec![thing(n)?.ctl],
            Who::OwnerOf(n) => vec![thing(n)?.owner],
            Who::Target(n) => (picked(n)?.iter())
                .map(|p| match p {
                    Pick::Seat(s) => Some(*s),
                    Pick::Thing(_) => None,
                })
                .collect::<Option<_>>()?,
        })
    }

    fn measure(&self, i: usize, what: &str) -> Option<i64> {
        let t = &self.things[i];
        if what == "ManaValue" {
            return Some(t.card.mana_value + if t.zone == Zone::Stack { self.x } else { 0 });
        }
        let now = if t.zone == Zone::Field {
            t.size()
        } else {
            t.last.or(t.card.size)
        };
        now.map(|(p, h)| if what == "Power" { p } else { h })
    }

    fn num(&self, n: &Num) -> Option<i64> {
        let sum = |ns: &[Num]| ns.iter().map(|n| self.num(n)).collect::<Option<Vec<_>>>();
        Some(match n {
            Num::Is(n) => *n,
            Num::X => self.x,
            Num::Times(ns) => sum(ns)?.iter().product(),
            Num::Plus(ns) => sum(ns)?.iter().sum(),
            Num::Count(s) => {
                let blank = match &**s {
                    Sel::Yard(w, f) if blank(f)? => self.total(&self.yard, w)?,
                    Sel::Hand(w, f) if blank(f)? => self.total(&self.hand, w)?,
                    Sel::Deck(w, f) if blank(f)? => self.total(&self.library, w)?,
                    _ => 0,
                };
                self.sel(s)?.len() as i64 + blank
            }
            Num::Of(m, s) => {
                let [i] = self.sel_any(s)?[..] else {
                    return None;
                };
                self.measure(i, m)?
            }
            Num::Over(most, m, s) => {
                let all = self
                    .sel(s)?
                    .into_iter()
                    .map(|i| self.measure(i, m).unwrap_or(0));
                if *most {
                    all.max().unwrap_or(0)
                } else {
                    all.sum()
                }
            }
            n => self.other_number(n)?,
        })
    }

    fn total(&self, of: &[i64; 5], w: &Who) -> Option<i64> {
        Some(self.seats(w)?.into_iter().map(|s| of[s]).sum())
    }

    /// The objects a word names, wherever they are now.
    fn sel_any(&self, s: &Sel) -> Option<Vec<usize>> {
        let zone = |z: Zone, w: Option<&Who>, f: &Filt| {
            let seats = w.map(|w| self.seats(w));
            let mut out = Vec::new();
            for (i, t) in self.things.iter().enumerate() {
                let here = match &seats {
                    Some(s) => s.as_ref()?.contains(&t.owner),
                    None => true,
                };
                if t.zone == z && here && self.is(i, f)? {
                    out.push(i);
                }
            }
            Some(out)
        };
        match s {
            Sel::This => Some(vec![self.this]),
            Sel::Host => Some(vec![self.more.host?]),
            Sel::Target(n) => (self.picks.get(*n)?.iter())
                .map(|p| match p {
                    Pick::Thing(i) => Some(*i),
                    Pick::Seat(_) => None,
                })
                .collect(),
            Sel::Field(f) => zone(Zone::Field, None, f),
            Sel::Yard(w, f) => zone(Zone::Yard, Some(w), f),
            Sel::Hand(w, f) => zone(Zone::Hand, Some(w), f),
            Sel::Deck(w, f) => zone(Zone::Library, Some(w), f),
            s => self.last_known(s),
        }
    }

    /// The objects an operation acts on. One that already changed zones is a new object, which
    /// most words no longer find (CR 400.7), so a text that acts on one is not read here.
    fn sel(&self, s: &Sel) -> Option<Vec<usize>> {
        use Sel::{Deck, Field, Hand, Host, Target, This, Yard};
        if !matches!(
            s,
            This | Host | Target(_) | Field(_) | Yard(..) | Hand(..) | Deck(..)
        ) {
            return self.named(s);
        }
        let v = self.sel_any(s)?;
        let fixed = matches!(s, Sel::This | Sel::Target(_));
        (!fixed || v.iter().all(|i| !self.things[*i].moved)).then_some(v)
    }

    /// Whether thing `i` is what `f` asks for.
    pub fn is(&self, i: usize, f: &Filt) -> Option<bool> {
        let t = &self.things[i];
        let any = |v: &[String], x: &String| v.contains(x);
        Some(match f {
            Filt::Any => true,
            Filt::All(fs) => {
                for f in fs {
                    if !self.is(i, f)? {
                        return Some(false);
                    }
                }
                true
            }
            Filt::Some(fs) => {
                for f in fs {
                    if self.is(i, f)? {
                        return Some(true);
                    }
                }
                false
            }
            Filt::Not(f) => !self.is(i, f)?,
            Filt::Type(x) => any(&t.card.types, x),
            Filt::Subtype(x) => any(&t.card.subtypes, x),
            Filt::Supertype(x) => any(&t.card.supertypes, x),
            Filt::Colour(c) => t.card.colours.contains(c),
            Filt::Colourless => t.card.colours.is_empty(),
            Filt::Keyword(k) => t.has(k),
            Filt::Controlled(w) => self.seats(w)?.contains(&t.ctl),
            Filt::Owned(w) | Filt::YardOf(w) => self.seats(w)?.contains(&t.owner),
            Filt::Same(s) => self.sel_any(s)?.contains(&i),
            Filt::Tapped => t.tapped,
            Filt::Attacking => self.more.attacking.contains(&(i, t.turns)),
            Filt::Blocking => self.more.blocking.contains(&(i, t.turns)),
            Filt::Counters(k, c, n) => {
                let of = t.counters.iter();
                let mine = of.filter(|x| k.as_ref().is_none_or(|k| *k == x.0));
                compare(mine.map(|x| x.1).sum(), c, self.num(n)?)?
            }
            Filt::Token => t.token,
            Filt::Measure(m, c, n) => {
                let (Some(v), n) = (self.measure(i, m), self.num(n)?) else {
                    return Some(false);
                };
                compare(v, c, n)?
            }
        })
    }

    /// Every legal choice of target word `t` (CR 115.1, 115.4, 115.5): things in board order,
    /// then seats.
    pub fn legal(&self, t: &Target) -> Option<Vec<Pick>> {
        let zone = match t.kind {
            Kind::YardCard => Zone::Yard,
            Kind::Spell => Zone::Stack,
            _ => Zone::Field,
        };
        let mut out = Vec::new();
        if !matches!(t.kind, Kind::Player(_)) {
            for (i, x) in self.things.iter().enumerate() {
                // A spell cannot target itself (CR 115.5).
                if x.zone != zone
                    || (zone == Zone::Stack && i == self.this)
                    || !self.is(i, &t.filter)?
                {
                    continue;
                }
                if t.kind == Kind::Any && !["Creature", "Planeswalker"].iter().any(|k| x.card.is(k))
                {
                    continue;
                }
                // Its own shroud, hexproof or protection may forbid it: a rule not written here.
                let guard = ["Shroud", "Protection", "Hexproof", "HexproofFrom"];
                if i == self.this && guard.iter().any(|k| x.has(k)) {
                    return None;
                }
                out.push(Pick::Thing(i));
            }
        }
        let seats = match &t.kind {
            Kind::Player(w) => self.seats(w)?,
            Kind::Any => (1..=4).collect(),
            _ => return Some(out),
        };
        (t.filter == Filt::Any).then_some(())?;
        out.extend(seats.into_iter().map(Pick::Seat));
        Some(out)
    }

    /// Does `ops` in order (CR 608.2c).
    pub fn run(&mut self, ops: &[Op]) -> Option<()> {
        for (k, o) in ops.iter().enumerate() {
            // The choice itself is one level further in.
            if !matches!(o, Op::Choose(..)) {
                self.more.next = library::turned(o, &ops[k + 1..]);
            }
            self.step(o)?;
        }
        Some(())
    }

    /// The players of `w` in turn order from the active one, the caster (CR 101.4).
    fn turn_order(&self, w: &Who) -> Option<Vec<usize>> {
        let mut v = self.seats(w)?;
        v.sort_by_key(|s| (s + 4 - self.active()) % 4);
        Some(v)
    }

    /// Whose turn it is.
    fn active(&self) -> usize {
        self.more.active.unwrap_or(self.you)
    }

    /// Whether a condition holds.
    pub fn so(&self, c: &Cond) -> Option<bool> {
        let list = |cs: &[Cond]| cs.iter().map(|c| self.so(c)).collect::<Option<Vec<_>>>();
        Some(match c {
            Cond::YourTurn => self.active() == self.you,
            Cond::Kicked => self.more.kicked,
            Cond::Paid(r) => *self.more.paid.get(r)?,
            Cond::Not(c) => !self.so(c)?,
            Cond::All(cs) => list(cs)?.iter().all(|b| *b),
            Cond::Any(cs) => list(cs)?.iter().any(|b| *b),
            Cond::Is(s, f) => {
                let [i] = self.sel(s)?[..] else { return None };
                self.is(i, f)?
            }
            Cond::Compare(a, c, b) => compare(self.num(a)?, c, self.num(b)?)?,
        })
    }

    /// Moves the top `n` cards of each library, blank ones, to `to`.
    fn top(&mut self, w: &Who, n: &Num, to: Zone) -> Option<()> {
        let n = self.num(n)?.max(0);
        for s in self.seats(w)? {
            if s == self.you {
                let n = usize::try_from(n).ok()?;
                (self.deck.len() >= n).then_some(())?;
                let taken: Vec<usize> = self.deck[..n].to_vec();
                taken.into_iter().try_for_each(|i| self.put(i, to))?;
                continue;
            }
            let named = |t: &Thing| t.zone == Zone::Library && t.owner == s;
            (self.library[s] >= n && !self.things.iter().any(named)).then_some(())?;
            self.library[s] -= n;
            if to == Zone::Hand {
                self.hand[s] += n;
            } else {
                self.yard[s] += n;
            }
        }
        Some(())
    }

    /// What damage is dealt to.
    fn aimed(&self, to: &Aim) -> Option<Vec<Pick>> {
        Some(match to {
            Aim::Players(w) => self.seats(w)?.into_iter().map(Pick::Seat).collect(),
            Aim::Objects(s) => self.sel(s)?.into_iter().map(Pick::Thing).collect(),
            Aim::Target(k) => self.picks.get(*k)?.clone(),
            Aim::Several(all) => {
                let all = all.iter().map(|a| self.aimed(a));
                all.collect::<Option<Vec<_>>>()?.concat()
            }
        })
    }

    fn damage(&mut self, from: &Sel, to: &Aim, n: &Num) -> Option<()> {
        let n = self.num(n)?.max(0);
        let [from] = self.sel_any(from)?[..] else {
            return None;
        };
        let picks = self.aimed(to)?;
        self.hurt(from, &picks, n)
    }

    /// Damage from thing `from` (CR 120.3a, 120.3c, 120.3e, 120.3f, 702.2b, 702.15b).
    fn hurt(&mut self, from: usize, picks: &[Pick], n: i64) -> Option<()> {
        let src = &self.things[from];
        let ctl = src.ctl;
        (!src.has("Infect") && !src.has("Wither")).then_some(())?;
        let (deadly, link) = (src.has("Deathtouch"), src.has("Lifelink"));
        for p in picks {
            match *p {
                Pick::Seat(s) => {
                    self.life[s] -= n;
                    self.more.lives.push((s, -n));
                }
                Pick::Thing(i) => {
                    let t = &mut self.things[i];
                    (t.zone == Zone::Field && !(deadly && n > 0)).then_some(())?;
                    // It may be damage of that very quality (CR 702.16e): a rule not written here.
                    (!t.has("Protection")).then_some(())?;
                    // A shield counter would prevent it (CR 122.1c).
                    (!t.counters.iter().any(|c| c.0 == "shield")).then_some(())?;
                    if let (false, Some(c)) = (
                        t.creature(),
                        t.counters.iter_mut().find(|c| c.0 == "loyalty"),
                    ) {
                        c.1 = (c.1 - n).max(0);
                        continue;
                    }
                    t.creature().then_some(())?;
                    t.damage += n;
                }
            }
        }
        if link {
            let n = n * picks.len() as i64;
            self.life[ctl] += n;
            self.more.lives.push((ctl, n));
        }
        Some(())
    }

    /// Puts thing `i` into another zone of its owner, as a new object there.
    pub fn put(&mut self, i: usize, to: Zone) -> Option<()> {
        let t = &mut self.things[i];
        (t.zone != Zone::Stack && t.zone != to && t.zone != Zone::Gone).then_some(())?;
        // CR 614.6: a replacement of this turn changes where it goes.
        let instead = self.more.shields.contains(&after::Shield::Exile(i));
        let to = match to {
            _ if t.token => Zone::Gone,
            Zone::Yard if instead && t.zone == Zone::Field => Zone::Exile,
            to => to,
        };
        // A finality counter sends it to exile instead (CR 122.1h): not read here.
        (!t.counters.iter().any(|c| c.0 == "finality")).then_some(())?;
        t.last_zone = t.zone;
        if t.zone == Zone::Field {
            t.last = t.size();
            self.more.left.push((i, t.ctl, to == Zone::Yard));
        }
        (t.zone, t.tapped, t.damage, t.pump) = (to, false, 0, (0, 0));
        (t.moved, t.sick, t.counters, t.granted) =
            (true, to == Zone::Field, Vec::new(), Vec::new());
        (t.card, t.lost) = (t.print.clone(), Vec::new());
        t.turns += 1;
        self.more.went.push((i, t.turns));
        self.deck.retain(|k| *k != i);
        // Blank cards of an order only chance knows stay unknown.
        (!self.more.fog.contains(&i)).then_some(())
    }

    /// State-based actions once the ability is done (CR 704.5f, 704.5g). `None` when a player
    /// is out of life: the case would end the game.
    pub fn settle(&mut self) -> Option<()> {
        (1..=4).all(|s| self.life[s] > 0).then_some(())?;
        // Ten poison counters lose the game (CR 704.5c).
        let poison = |((_, k), n): (&(usize, String), &i64)| k == "poison" && *n >= 10;
        (!self.more.own.iter().any(poison)).then_some(())?;
        for i in 0..self.things.len() {
            self.cancel(i);
            let t = &self.things[i];
            let loyalty = t.counters.iter().find(|c| c.0 == "loyalty");
            if t.zone == Zone::Field && t.card.is("Planeswalker") && loyalty.is_none_or(|c| c.1 < 1)
            {
                self.put(i, Zone::Yard)?;
                continue;
            }
            if t.zone != Zone::Field || !t.creature() {
                continue;
            }
            let (_, h) = t.size()?;
            if h <= 0 || (t.damage >= h && !t.has("Indestructible")) {
                self.put(i, Zone::Yard)?;
            }
        }
        // CR 704.5m: an Aura not attached to a permanent on the battlefield goes to its owner's
        // graveyard.
        if let Some(h) = self.more.host
            && self.things[h].zone != Zone::Field
            && self.things[self.this].zone == Zone::Field
        {
            self.put(self.this, Zone::Yard)?;
        }
        Some(())
    }

    /// Pairs of +1/+1 and -1/-1 counters go (CR 704.5q).
    fn cancel(&mut self, i: usize) {
        let of = &mut self.things[i].counters;
        let have = |k: &str| of.iter().find(|c| c.0 == k).map_or(0, |c| c.1);
        let n = have("+1/+1").min(have("-1/-1"));
        if n > 0 {
            for c in of.iter_mut().filter(|c| c.0 == "+1/+1" || c.0 == "-1/-1") {
                c.1 -= n;
            }
            of.retain(|c| c.1 > 0);
        }
    }
}

fn compare(a: i64, c: &str, b: i64) -> Option<bool> {
    Some(match c {
        "GreaterOrEqual" => a >= b,
        "LessOrEqual" => a <= b,
        "Greater" => a > b,
        "Less" => a < b,
        "Equal" => a == b,
        _ => return None,
    })
}

/// Whether a card with no characteristics at all is what `f` asks for; `None` when that hangs on
/// something else.
pub fn blank(f: &Filt) -> Option<bool> {
    let list = |fs: &[Filt]| fs.iter().map(blank).collect::<Option<Vec<_>>>();
    Some(match f {
        Filt::Any | Filt::Colourless => true,
        Filt::All(fs) => list(fs)?.iter().all(|b| *b),
        Filt::Some(fs) => list(fs)?.iter().any(|b| *b),
        Filt::Not(f) => !blank(f)?,
        Filt::Type(_) | Filt::Subtype(_) | Filt::Supertype(_) | Filt::Colour(_) => false,
        Filt::Keyword(_) | Filt::Token | Filt::Tapped => false,
        _ => return None,
    })
}
