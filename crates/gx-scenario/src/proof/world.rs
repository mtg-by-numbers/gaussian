//! A small board and what a resolving ability does to it, worked out by hand-written rules.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".
//! This is the expected side of every proof case: it reads [`super::text`] and the comprehensive
//! rules, and never the engine, the compiled program or a run. Where a text needs a rule that is
//! not written here, the answer is `None` and the card gets no case.

mod ask;
mod step;

use super::text::{Aim, Cond, Filt, Kind, Num, Op, Sel, Target, Token, Who};
use crate::template::expand::units;
use crate::template::face::Face;

/// Where a thing is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Field,
    Stack,
    Hand,
    Yard,
    Exile,
    Library,
}

/// What is printed on a card, or defined for a token.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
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
            types: t.types.clone(),
            subtypes: t.subtypes.clone(),
            supertypes: t.supertypes.clone(),
            colours: t.colours.clone(),
            keywords: t.keywords.clone(),
            size: t.size,
            mana_value: 0,
        }
    }

    fn is(&self, t: &str) -> bool {
        self.types.iter().any(|x| x == t)
    }
}

/// One named object of the board.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    /// Its handle, without the `@`.
    pub tag: String,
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
    pub token: bool,
    /// It changed zones while the ability resolved, so it is a new object (CR 400.7).
    pub moved: bool,
    /// Its size as it last was on the battlefield (CR 608.2h).
    last: Option<(i64, i64)>,
}

impl Thing {
    pub fn new(tag: &str, card: Facts, owner: usize, zone: Zone) -> Thing {
        Thing {
            tag: tag.into(),
            card,
            owner,
            ctl: owner,
            zone,
            tapped: false,
            damage: 0,
            counters: Vec::new(),
            pump: (0, 0),
            granted: Vec::new(),
            token: false,
            moved: false,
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
            let (a, b) = k.split_once('/')?;
            p += n * a.parse::<i64>().ok()?;
            t += n * b.parse::<i64>().ok()?;
        }
        Some((p + self.pump.0, t + self.pump.1))
    }

    pub fn has(&self, k: &str) -> bool {
        self.card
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
            Num::Opponents => 3,
            Num::Times(ns) => sum(ns)?.iter().product(),
            Num::Plus(ns) => sum(ns)?.iter().sum(),
            Num::Count(s) => {
                let blank = match &**s {
                    Sel::Yard(w, f) if blank(f)? => self.total(&self.yard, w)?,
                    Sel::Hand(w, f) if blank(f)? => self.total(&self.hand, w)?,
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
            Sel::Target(n) => (self.picks.get(*n)?.iter())
                .map(|p| match p {
                    Pick::Thing(i) => Some(*i),
                    Pick::Seat(_) => None,
                })
                .collect(),
            Sel::Field(f) => zone(Zone::Field, None, f),
            Sel::Yard(w, f) => zone(Zone::Yard, Some(w), f),
            Sel::Hand(w, f) => zone(Zone::Hand, Some(w), f),
        }
    }

    /// The objects an operation acts on. One that already changed zones is a new object, which
    /// most words no longer find (CR 400.7), so a text that acts on one is not read here.
    fn sel(&self, s: &Sel) -> Option<Vec<usize>> {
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
            Filt::Fighting => false,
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
        ops.iter().try_for_each(|o| self.step(o))
    }

    /// The players of `w` in turn order from the active one, the caster (CR 101.4).
    fn turn_order(&self, w: &Who) -> Option<Vec<usize>> {
        let mut v = self.seats(w)?;
        v.sort_by_key(|s| (s + 4 - self.you) % 4);
        Some(v)
    }

    /// Whether a condition holds.
    pub fn so(&self, c: &Cond) -> Option<bool> {
        let list = |cs: &[Cond]| cs.iter().map(|c| self.so(c)).collect::<Option<Vec<_>>>();
        Some(match c {
            Cond::YourTurn => true,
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
                let taken: Vec<usize> = self.deck.drain(..n).collect();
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

    /// Damage from the source (CR 120.3a, 120.3e, 120.3f, 702.2b, 702.15b).
    fn damage(&mut self, from: &Sel, to: &Aim, n: &Num) -> Option<()> {
        let n = self.num(n)?.max(0);
        let [from] = self.sel_any(from)?[..] else {
            return None;
        };
        let src = &self.things[from];
        let ctl = src.ctl;
        (!src.has("Infect") && !src.has("Wither")).then_some(())?;
        let (deadly, link) = (src.has("Deathtouch"), src.has("Lifelink"));
        let picks = match to {
            Aim::Players(w) => self.seats(w)?.into_iter().map(Pick::Seat).collect(),
            Aim::Objects(s) => self.sel(s)?.into_iter().map(Pick::Thing).collect(),
            Aim::Target(k) => self.picks.get(*k)?.clone(),
        };
        for p in &picks {
            match *p {
                Pick::Seat(s) => self.life[s] -= n,
                Pick::Thing(i) => {
                    let t = &mut self.things[i];
                    (t.zone == Zone::Field && t.creature() && !(deadly && n > 0)).then_some(())?;
                    // It may be damage of that very quality (CR 702.16e): a rule not written here.
                    (!t.has("Protection")).then_some(())?;
                    t.damage += n;
                }
            }
        }
        if link {
            self.life[ctl] += n * picks.len() as i64;
        }
        Some(())
    }

    /// Puts thing `i` into another zone of its owner, as a new object there.
    pub fn put(&mut self, i: usize, to: Zone) -> Option<()> {
        let t = &mut self.things[i];
        // A token that leaves ceases to exist (CR 111.7): not read here.
        (!t.token && t.zone != Zone::Stack && t.zone != to).then_some(())?;
        if t.zone == Zone::Field {
            t.last = t.size();
        }
        (t.zone, t.tapped, t.damage, t.pump) = (to, false, 0, (0, 0));
        (t.moved, t.counters, t.granted) = (true, Vec::new(), Vec::new());
        Some(())
    }

    /// State-based actions once the ability is done (CR 704.5f, 704.5g). `None` when a player
    /// is out of life: the case would end the game.
    pub fn settle(&mut self) -> Option<()> {
        (1..=4).all(|s| self.life[s] > 0).then_some(())?;
        for i in 0..self.things.len() {
            let t = &self.things[i];
            if t.zone != Zone::Field || !t.creature() {
                continue;
            }
            let (_, h) = t.size()?;
            if h <= 0 || (t.damage >= h && !t.has("Indestructible")) {
                self.put(i, Zone::Yard)?;
            }
        }
        Some(())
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
        Filt::Keyword(_) | Filt::Token => false,
        _ => return None,
    })
}
