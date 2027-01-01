//! Hand-written rules model of the board and resolving abilities.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

mod act;
mod after;
mod ask;
mod library;
mod more;
mod pay;
mod step;

use super::text::{Aim, Cond, Filt, Kind, Num, Op, Sel, Target, Token, Who};
use crate::template::expand::units;
use crate::template::face::{Ab, Face, Sym, arr_at, at, str_at};
use gx_front::json::Value;
pub use more::{Before, More, Tape};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Zone {
    #[default]
    Field,
    Stack,
    Hand,
    Yard,
    Exile,
    Library,
    /// A token that left the battlefield ceases to exist (CR 111.7, 111.8).
    Gone,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub cost: Vec<Sym>,
    pub types: Vec<String>,
    pub subtypes: Vec<String>,
    pub supertypes: Vec<String>,
    pub colours: Vec<char>,
    pub keywords: Vec<String>,
    pub size: Option<(i64, i64)>,
    pub mana_value: i64,
    /// Its own text makes it enter tapped, however it is put there (CR 614.1c).
    pub enters_tapped: bool,
}

impl Facts {
    pub fn of(f: &Face) -> Facts {
        Facts {
            cost: f.cost.clone(),
            types: f.types.clone(),
            subtypes: f.subtypes.clone(),
            supertypes: f.supertypes.clone(),
            colours: f.colours.clone(),
            keywords: f.keywords.clone(),
            size: f.size,
            mana_value: i64::from(units(&f.cost, 0)),
            enters_tapped: f.abilities.iter().any(enters_tapped),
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
            ..Facts::default()
        }
    }

    pub(super) fn is(&self, t: &str) -> bool {
        self.types.iter().any(|x| x == t)
    }
}

/// Whether the ability says without a condition that its card enters tapped (CR 614.1c,
/// 614.1d): one of its own entry's instructions sets it tapped, whatever stands beside it. Read
/// from the release's form here and not by the compiler's reader, whose program it checks.
fn enters_tapped(a: &Ab) -> bool {
    let word = |p: &[&str]| str_at(&a.value, p);
    a.kind == "Replacement"
        && word(&["active"]) == Some("SourceEntering")
        && word(&["event", "Enter", "objects", "kind"]) == Some("SameObject")
        && word(&["event", "Enter", "objects", "args", "kind"]) == Some("Source")
        && arr_at(&a.value, &["body", "instructions"]).is_some_and(|all| {
            all.iter().any(|i| {
                let to = ["args", "operation", "args", "change", "SetTapped"];
                str_at(i, &["kind"]) == Some("Effect")
                    && match at(i, &to) {
                        Some(Value::Bool(set)) => *set,
                        Some(list) => list.arr() == Some(&[Value::Bool(true)]),
                        None => false,
                    }
            })
        })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing {
    pub tag: String,
    pub print: Facts,
    pub card: Facts,
    pub owner: usize,
    pub ctl: usize,
    pub zone: Zone,
    pub tapped: bool,
    pub damage: i64,
    pub counters: Vec<(String, i64)>,
    pub pump: (i64, i64),
    pub granted: Vec<String>,
    pub lost: Vec<String>,
    pub token: bool,
    pub moved: bool,
    pub sick: bool,
    pub last_zone: Zone,
    pub turns: u32,
    pub reverted: bool,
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
            last_zone: zone,
            ..Thing::default()
        }
    }

    pub fn creature(&self) -> bool {
        self.card.is("Creature")
    }

    /// Power and toughness: printed size, counters, and pumps (CR 613.4b, 613.4c).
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

    pub(in crate::proof) fn count(&self, k: Option<&str>) -> i64 {
        self.counters
            .iter()
            .filter(|c| k.is_none_or(|k| k == c.0))
            .map(|c| c.1)
            .sum()
    }

    pub(super) fn holder(&self) -> usize {
        if self.zone == Zone::Field {
            self.ctl
        } else {
            self.owner
        }
    }

    /// Untaps or removes a stun counter instead (CR 122.1d).
    pub(super) fn untap(&mut self) {
        if !self.tapped {
            return;
        }
        if let Some(k) = self.counters.iter().position(|c| c.0 == "stun" && c.1 > 0) {
            self.counters[k].1 -= 1;
            self.counters.retain(|c| c.1 > 0);
        } else {
            self.tapped = false;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Seat(usize),
    Thing(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    pub seat: usize,
    pub offered: Vec<String>,
    pub not: Vec<String>,
    pub answers: Vec<String>,
}

impl Ask {
    pub(super) fn say(seat: usize, word: &str) -> Ask {
        Ask {
            seat,
            offered: Vec::new(),
            not: Vec::new(),
            answers: vec![word.into()],
        }
    }
}

/// One prompt, or two legal prompt sequences allowed by the rules (CR 608.2d, 609.3, 118.12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Prompt {
    One(Ask),
    Either(Vec<Ask>, Vec<Ask>),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct World {
    pub step: &'static str,
    pub you: usize,
    pub this: usize,
    pub x: i64,
    pub things: Vec<Thing>,
    pub life: [i64; 5],
    pub hand: [i64; 5],
    pub library: [i64; 5],
    pub yard: [i64; 5],
    pub picks: Vec<Vec<Pick>>,
    pub deck: Vec<usize>,
    pub asks: Vec<Prompt>,
    pub more: More,
}

impl World {
    pub(in crate::proof) fn unclaim(&mut self, w: &'static str) {
        self.more
            .unclaimed
            .extend((!self.more.unclaimed.contains(&w)).then_some(w));
    }

    pub(super) fn non_zero(&mut self, n: i64) -> i64 {
        if n <= 0 {
            self.unclaim("zero-amount");
        }
        n
    }

    pub(super) fn push_ask(&mut self, a: Ask) {
        self.asks.push(Prompt::One(a));
    }

    pub(super) fn handles(&self, xs: &[usize]) -> Vec<String> {
        xs.iter().map(|i| self.handle(*i)).collect()
    }

    pub(super) fn not_offered(&self, zone: Zone, from: &[usize]) -> Vec<String> {
        (0..self.things.len())
            .filter(|i| self.things[*i].zone == zone && !from.contains(i))
            .map(|i| self.handle(i))
            .collect()
    }

    pub(in crate::proof) fn seats(&self, w: &Who) -> Option<Vec<usize>> {
        let thing = |n: &usize| match self.picks.get(*n)?.first()? {
            Pick::Thing(i) => self.things.get(*i),
            Pick::Seat(_) => None,
        };
        Some(match w {
            Who::You => vec![self.you],
            Who::Opponents | Who::Others => (1..=4).filter(|s| *s != self.you).collect(),
            Who::All => (1..=4).collect(),
            Who::Bound(k) => vec![*self.more.bound.get(k)?],
            Who::ControllerOf(n) => vec![thing(n)?.ctl],
            Who::OwnerOf(n) => vec![thing(n)?.owner],
            Who::Target(n) => (self.picks.get(*n)?.iter())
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
                let extra = match &**s {
                    Sel::Yard(w, f) if blank(f)? => self.total(&self.yard, w)?,
                    Sel::Hand(w, f) if blank(f)? => self.total(&self.hand, w)?,
                    Sel::Deck(w, f) if blank(f)? => self.total(&self.library, w)?,
                    _ => 0,
                };
                self.sel(s)?.len() as i64 + extra
            }
            Num::Of(m, s) => match self.sel_any(s)?[..] {
                [i] => self.measure(i, m)?,
                _ => return None,
            },
            Num::Over(most, m, s) => {
                let all = self
                    .sel(s)?
                    .into_iter()
                    .map(|i| self.measure(i, m).unwrap_or(0));
                if *most { all.max() } else { Some(all.sum()) }.unwrap_or(0)
            }
            n => self.other_number(n)?,
        })
    }

    fn total(&self, of: &[i64; 5], w: &Who) -> Option<i64> {
        Some(self.seats(w)?.into_iter().map(|s| of[s]).sum())
    }

    fn sel_any(&self, s: &Sel) -> Option<Vec<usize>> {
        let zone = |z: Zone, w: Option<&Who>, f: &Filt| {
            let seats = w.map(|w| self.seats(w));
            let mut out = Vec::new();
            for (i, t) in self.things.iter().enumerate() {
                let here = seats
                    .as_ref()
                    .map_or(Some(true), |s| Some(s.as_ref()?.contains(&t.owner)))?;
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
            s => self.list(s, more::How::Last),
        }
    }

    fn sel(&self, s: &Sel) -> Option<Vec<usize>> {
        use Sel::{Deck, Field, Hand, Host, Target, This, Yard};
        if !matches!(
            s,
            This | Host | Target(_) | Field(_) | Yard(..) | Hand(..) | Deck(..)
        ) {
            return self.list(s, more::How::Same);
        }
        let v = self.sel_any(s)?;
        (!matches!(s, This | Target(_)) || v.iter().all(|i| !self.things[*i].moved)).then_some(v)
    }

    /// "Each other" in an instant or sorcery is other than what it created: a spell is no
    /// permanent, so "not the source" would leave nothing out (CR 109.2, 608.2c).
    fn beside_made(&self, i: usize, f: &Filt) -> bool {
        let spell = || {
            let types = &self.things[self.this].card.types;
            types.iter().any(|t| t == "Instant" || t == "Sorcery")
        };
        matches!(f, Filt::Same(s) if **s == Sel::This) && self.more.born.contains(&i) && spell()
    }

    pub fn is(&self, i: usize, f: &Filt) -> Option<bool> {
        let t = &self.things[i];
        Some(match f {
            Filt::Any => true,
            Filt::All(fs) => fs.iter().try_fold(true, |a, f| Some(a && self.is(i, f)?))?,
            Filt::Some(fs) => fs
                .iter()
                .try_fold(false, |a, f| Some(a || self.is(i, f)?))?,
            Filt::Not(f) => !self.is(i, f)? && !self.beside_made(i, f),
            Filt::Type(x) => t.card.types.contains(x),
            Filt::Subtype(x) => t.card.subtypes.contains(x),
            Filt::Supertype(x) => t.card.supertypes.contains(x),
            Filt::Colour(c) => t.card.colours.contains(c),
            Filt::Colourless => t.card.colours.is_empty(),
            Filt::Keyword(k) => t.has(k),
            Filt::Controlled(w) => self.seats(w)?.contains(&t.ctl),
            Filt::Owned(w) | Filt::YardOf(w) => self.seats(w)?.contains(&t.owner),
            Filt::Same(s) => self.sel_any(s)?.contains(&i),
            Filt::Tapped => t.tapped,
            Filt::Attacking => self.more.attacking.contains(&(i, t.turns)),
            Filt::Blocking => self.more.blocking.contains(&(i, t.turns)),
            Filt::Counters(k, c, n) => compare(t.count(k.as_deref()), c, self.num(n)?)?,
            Filt::Token => t.token,
            Filt::Measure(m, c, n) => {
                let (Some(v), n) = (self.measure(i, m), self.num(n)?) else {
                    return Some(false);
                };
                compare(v, c, n)?
            }
        })
    }

    /// Legal choices of target word `t` (CR 115.1, 115.4, 115.5).
    pub fn legal(&self, t: &Target) -> Option<Vec<Pick>> {
        let zone = match t.kind {
            Kind::YardCard => Zone::Yard,
            Kind::Spell => Zone::Stack,
            _ => Zone::Field,
        };
        let mut out = Vec::new();
        if !matches!(t.kind, Kind::Player(_)) {
            for (i, x) in self.things.iter().enumerate() {
                if x.zone != zone
                    || (zone == Zone::Stack && i == self.this)
                    || !self.is(i, &t.filter)?
                {
                    continue;
                }
                if t.kind == Kind::Any && !x.card.is("Creature") && !x.card.is("Planeswalker") {
                    continue;
                }
                if i == self.this
                    && ["Shroud", "Protection", "Hexproof", "HexproofFrom"]
                        .iter()
                        .any(|k| x.has(k))
                {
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

    /// Follows `ops` in order (CR 608.2c).
    pub fn run(&mut self, ops: &[Op]) -> Option<()> {
        for (k, o) in ops.iter().enumerate() {
            if !matches!(o, Op::Choose(..)) {
                self.more.next = library::turned(o, &ops[k + 1..]);
            }
            self.step(o)?;
        }
        Some(())
    }

    /// Players in APNAP order from the active player (CR 101.4).
    fn turn_order(&self, w: &Who) -> Option<Vec<usize>> {
        let mut v = self.seats(w)?;
        v.sort_by_key(|s| (s + 4 - self.active()) % 4);
        Some(v)
    }

    fn active(&self) -> usize {
        self.more.active.unwrap_or(self.you)
    }

    pub fn so(&self, c: &Cond) -> Option<bool> {
        Some(match c {
            Cond::YourTurn => self.active() == self.you,
            Cond::Kicked => self.more.kicked,
            Cond::Paid(r) => *self.more.paid.get(r)?,
            Cond::Not(c) => !self.so(c)?,
            Cond::All(cs) => cs.iter().try_fold(true, |a, c| Some(a && self.so(c)?))?,
            Cond::Any(cs) => cs.iter().try_fold(false, |a, c| Some(a || self.so(c)?))?,
            Cond::Is(s, f) => {
                let [i] = self.sel(s)?[..] else { return None };
                self.is(i, f)?
            }
            Cond::Compare(a, c, b) => compare(self.num(a)?, c, self.num(b)?)?,
        })
    }

    fn top(&mut self, w: &Who, n: &Num, to: Zone) -> Option<()> {
        let n = self.non_zero(self.num(n)?).max(0);
        for s in self.seats(w)? {
            if s == self.you {
                let n = usize::try_from(n).ok()?;
                (self.deck.len() >= n).then_some(())?;
                (0..n).try_for_each(|_| self.put(self.deck[0], to))?;
                continue;
            }
            let named = |t: &Thing| t.zone == Zone::Library && t.owner == s;
            (self.library[s] >= n && !self.things.iter().any(named)).then_some(())?;
            self.library[s] -= n;
            *(if to == Zone::Hand {
                &mut self.hand[s]
            } else {
                &mut self.yard[s]
            }) += n;
        }
        Some(())
    }

    fn aimed(&self, to: &Aim) -> Option<Vec<Pick>> {
        Some(match to {
            Aim::Players(w) => self.seats(w)?.into_iter().map(Pick::Seat).collect(),
            Aim::Objects(s) => self.sel(s)?.into_iter().map(Pick::Thing).collect(),
            Aim::Target(k) => self.picks.get(*k)?.clone(),
            Aim::Several(all) => all
                .iter()
                .map(|a| self.aimed(a))
                .collect::<Option<Vec<_>>>()?
                .concat(),
        })
    }

    fn damage(&mut self, from: &Sel, to: &Aim, n: &Num) -> Option<()> {
        let n = self.non_zero(self.num(n)?).max(0);
        let [from] = self.sel_any(from)?[..] else {
            return None;
        };
        self.hurt(from, &self.aimed(to)?, n)
    }

    /// Damage from thing `from` (CR 120.3a-f, 702.2b, 702.15b).
    fn hurt(&mut self, from: usize, picks: &[Pick], n: i64) -> Option<()> {
        let src = &self.things[from];
        (!src.has("Infect") && !src.has("Wither")).then_some(())?;
        let (ctl, deadly, link) = (src.ctl, src.has("Deathtouch"), src.has("Lifelink"));
        for p in picks {
            match *p {
                Pick::Seat(s) => {
                    self.life[s] -= n;
                    self.more.lives.push((s, -n));
                }
                Pick::Thing(i) => {
                    let t = &mut self.things[i];
                    let ok = t.zone == Zone::Field
                        && !(deadly && n > 0)
                        && !t.has("Protection")
                        && !t.counters.iter().any(|c| c.0 == "shield");
                    ok.then_some(())?;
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

    /// Combat damage from `from` with infect, wither, deathtouch, and lifelink (CR 120.3, 702.2, 702.15, 702.80, 702.90).
    pub(super) fn combat_hit(&mut self, from: usize, to: Pick, n: i64) -> Option<()> {
        if n <= 0 {
            return Some(());
        }
        let s = &self.things[from];
        let (ctl, inf, with, dt, ll) = (
            s.ctl,
            s.has("Infect"),
            s.has("Wither"),
            s.has("Deathtouch"),
            s.has("Lifelink"),
        );
        match to {
            Pick::Seat(p) if inf => *self.more.own.entry((p, "poison".into())).or_insert(0) += n,
            Pick::Seat(p) => self.life[p] -= n,
            Pick::Thing(i) if self.things[i].zone == Zone::Field => {
                if inf || with {
                    self.add(i, "-1/-1", n)?;
                } else {
                    self.things[i].damage += n;
                }
                if dt && !self.things[i].has("Indestructible") {
                    self.put(i, Zone::Yard)?;
                }
            }
            Pick::Thing(_) => return Some(()),
        }
        if ll {
            self.life[ctl] += n;
        }
        Some(())
    }

    pub fn put(&mut self, i: usize, to: Zone) -> Option<()> {
        let t = &mut self.things[i];
        (t.zone != Zone::Stack && t.zone != to && t.zone != Zone::Gone).then_some(())?;
        // CR 614.6: replacement exile this turn.
        let instead = self.more.shields.contains(&after::Shield::Exile(i));
        let to = match to {
            _ if t.token => Zone::Gone,
            Zone::Yard if instead && t.zone == Zone::Field => Zone::Exile,
            to => to,
        };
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
        (!self.more.fog.contains(&i)).then_some(())
    }

    /// State-based actions (CR 704.5f, 704.5g, 704.5m, 704.5q).
    pub fn settle(&mut self) -> Option<()> {
        (1..=4).all(|s| self.life[s] > 0).then_some(())?;
        for i in 0..self.things.len() {
            let n = self.things[i]
                .count(Some("+1/+1"))
                .min(self.things[i].count(Some("-1/-1")));
            if n > 0 {
                let of = &mut self.things[i].counters;
                of.iter_mut()
                    .filter(|c| c.0 == "+1/+1" || c.0 == "-1/-1")
                    .for_each(|c| c.1 -= n);
                of.retain(|c| c.1 > 0);
            }
            let t = &self.things[i];
            if t.zone != Zone::Field {
                continue;
            }
            if t.card.is("Planeswalker")
                && t.counters
                    .iter()
                    .find(|c| c.0 == "loyalty")
                    .is_none_or(|c| c.1 < 1)
            {
                self.put(i, Zone::Yard)?;
            } else if t.creature() {
                let (_, h) = t.size()?;
                if h <= 0 || (t.damage >= h && !t.has("Indestructible")) {
                    self.put(i, Zone::Yard)?;
                }
            }
        }
        if let Some(h) = self.more.host
            && self.things[h].zone != Zone::Field
            && self.things[self.this].zone == Zone::Field
        {
            self.put(self.this, Zone::Yard)?;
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

pub fn blank(f: &Filt) -> Option<bool> {
    Some(match f {
        Filt::Any | Filt::Colourless => true,
        Filt::All(fs) => fs.iter().try_fold(true, |a, f| Some(a && blank(f)?))?,
        Filt::Some(fs) => fs.iter().try_fold(false, |a, f| Some(a || blank(f)?))?,
        Filt::Not(f) => !blank(f)?,
        Filt::Type(_)
        | Filt::Subtype(_)
        | Filt::Supertype(_)
        | Filt::Colour(_)
        | Filt::Keyword(_)
        | Filt::Token
        | Filt::Tapped => false,
        _ => return None,
    })
}
