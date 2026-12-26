//! What the model remembers while an ability is followed besides the board: results that later
//! instructions refer to, names, payments, counters of players and what chance gave.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{World, Zone};
use crate::proof::text::{Note, Num, Past, Sel, Who};
use crate::template::face::Sym;
use std::collections::BTreeMap;

/// The model's memory of one resolution, and the counters of the players.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct More {
    /// The objects of each result, each with the number of zone changes it had then.
    pub notes: BTreeMap<(Note, u32), Vec<(usize, u32)>>,
    pub values: BTreeMap<usize, i64>,
    /// The player each `for each player` is at.
    pub bound: BTreeMap<usize, usize>,
    pub paid: BTreeMap<u32, bool>,
    /// The counters of each seat, by kind, once a text has touched them.
    pub own: BTreeMap<(usize, String), i64>,
    /// Cards at the bottom of the caster's library in an order only chance knows.
    pub fog: Vec<usize>,
    /// The results of chance, as the scenario's tape gives them.
    pub tape: Vec<String>,
    /// Whether a player pays when an effect lets them.
    pub wish: bool,
    /// The mana a player has for the payments an effect asks for.
    pub purse: Option<(usize, Vec<Sym>)>,
    pub monarch: Option<usize>,
    /// The seat that attacks, in a case that starts in the declare blockers step, and the
    /// creatures in combat, each as the object it was then.
    pub brawl: Option<usize>,
    pub attacking: Vec<(usize, u32)>,
    pub blocking: Vec<(usize, u32)>,
    /// Whether what is chosen now will only be tapped (`true`) or untapped.
    pub next: Option<bool>,
    /// Whether the source was kicked.
    pub kicked: bool,
    /// What the source is attached to.
    pub host: Option<usize>,
    /// Whose turn it is, once it is no longer the turn the case began in.
    pub active: Option<usize>,
    pub monstrous: bool,
    /// Life gained or lost this turn, and what left the battlefield: its controller, and whether
    /// it went to a graveyard.
    pub(super) lives: Vec<(usize, i64)>,
    pub(super) left: Vec<(usize, usize, bool)>,
    /// What happens before the card is played, for a text that asks whether it did: the line
    /// that does it, and how the board was before.
    pub prior: Vec<(String, Before)>,
    /// What waits for an event of this turn.
    pub shields: Vec<super::after::Shield>,
    /// The number of the result that is being made.
    pub(super) now: Option<u32>,
    /// Zone changes since that instruction began, and tokens made.
    pub(super) went: Vec<(usize, u32)>,
    pub(super) made: Vec<(usize, u32)>,
}

/// How to take back something that happened before the case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Before {
    /// The thing was on the battlefield.
    Here(usize),
    /// The seat had that much more life.
    Life(usize, i64),
    /// These were untapped: they attacked.
    Upright(Vec<usize>),
}

/// How strictly a list of objects is taken.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    /// Every object must be the one it was (CR 400.7), or the text is not followed here.
    Same,
    /// Objects that changed zones since are left out.
    Rest,
    /// Whatever became of them, for what was true of them last (CR 608.2h).
    Last,
}

impl World {
    /// Follows `ops` and keeps what they moved, made or chose as result `r`.
    pub(super) fn noted(&mut self, r: u32, ops: &[crate::proof::text::Op]) -> Option<()> {
        let outer = self.more.now.replace(r);
        let (went, made) = (
            std::mem::take(&mut self.more.went),
            std::mem::take(&mut self.more.made),
        );
        // What an instruction taps or untaps is what it did (CR 608.2c), and has no other number.
        if let [crate::proof::text::Op::Tap(s, on)] = ops {
            let mut v = self.sel(s)?;
            v.retain(|i| self.things[*i].tapped != *on);
            self.note(Note::Gone, &v);
            self.note(Note::Come, &v);
            (self.more.went, self.more.made) = (went, made);
            self.run(ops)?;
            self.more.now = outer;
            return Some(());
        }
        self.run(ops)?;
        let mine = std::mem::replace(&mut self.more.went, went);
        let new = std::mem::replace(&mut self.more.made, made);
        let before = mine.iter().map(|(i, g)| (*i, g - 1)).collect();
        self.more.notes.insert((Note::Gone, r), before);
        self.more.went.extend(&mine);
        self.more.made.extend(&new);
        self.more.notes.insert((Note::Come, r), mine);
        self.more.notes.insert((Note::Made, r), new);
        self.more.now = outer;
        Some(())
    }

    /// Keeps `v` as the objects this instruction chose or saw.
    pub(super) fn note(&mut self, n: Note, v: &[usize]) {
        let list = v.iter().map(|i| (*i, self.things[*i].turns)).collect();
        if let Some(r) = self.more.now {
            self.more.notes.insert((n, r), list);
        }
    }

    fn list(&self, s: &Sel, how: How) -> Option<Vec<usize>> {
        Some(match s {
            Sel::Of(n, r) => {
                let mut out = Vec::new();
                for (i, g) in self.more.notes.get(&(*n, *r))? {
                    match how {
                        How::Same if self.things[*i].turns != *g => return None,
                        How::Rest if self.things[*i].turns != *g => {}
                        _ => out.push(*i),
                    }
                }
                out
            }
            Sel::Nth(s, k) => self.list(s, how)?.into_iter().skip(*k).take(1).collect(),
            Sel::Which(s, f) => {
                let mut out = Vec::new();
                for i in self.list(s, how)? {
                    if self.is(i, f)? {
                        out.push(i);
                    }
                }
                out
            }
            Sel::Less(a, b) => {
                let not = self.list(b, How::Last)?;
                let mut v = self.list(a, how)?;
                v.retain(|i| !not.contains(i));
                v
            }
            Sel::Still(s, z) => {
                let z = match z.as_str() {
                    "Library" => Zone::Library,
                    "Hand" => Zone::Hand,
                    "Graveyard" => Zone::Yard,
                    "Exile" => Zone::Exile,
                    "Battlefield" => Zone::Field,
                    _ => return None,
                };
                let mut v = self.list(s, How::Rest)?;
                v.retain(|i| self.things[*i].zone == z);
                v
            }
            Sel::Union(all) => {
                let mut out = Vec::new();
                for s in all {
                    out.extend(self.list(s, how)?);
                }
                out
            }
            Sel::Top(w, n) => {
                (self.seats(w)? == [self.you]).then_some(())?;
                let n = usize::try_from(self.num(n)?.max(0)).ok()?;
                (n <= self.deck.len()).then_some(())?;
                self.deck[..n].to_vec()
            }
            s if how == How::Last => self.sel_any(s)?,
            s => self.sel(s)?,
        })
    }

    /// The objects a word of [`Sel`] that is no zone and no target names, as they are now.
    pub(super) fn named(&self, s: &Sel) -> Option<Vec<usize>> {
        self.list(s, How::Same)
    }

    /// The same, wherever they are.
    pub(super) fn last_known(&self, s: &Sel) -> Option<Vec<usize>> {
        self.list(s, How::Last)
    }

    /// The one player of a word.
    pub(super) fn one_seat(&self, w: &Who) -> Option<usize> {
        match self.seats(w)?[..] {
            [s] => Some(s),
            _ => None,
        }
    }

    /// The numbers that are neither written nor a count of objects.
    pub(super) fn other_number(&self, n: &Num) -> Option<i64> {
        let same = |a: &String, b: &str| a == b;
        Some(match n {
            Num::Players(w) => self.seats(w)?.len() as i64,
            Num::Named(k) => *self.more.values.get(k)?,
            Num::Life(w) => self.life[self.one_seat(w)?],
            Num::Part(n, by, up) => {
                let n = self.num(n)?;
                (n >= 0 && *by > 0).then_some(())?;
                if *up { (n + by - 1) / by } else { n / by }
            }
            Num::Has(k, w) => {
                let of = |s: usize| self.more.own.get(&(s, k.clone())).copied().unwrap_or(0);
                self.seats(w)?.into_iter().map(of).sum()
            }
            Num::On(k, s) => {
                let of = |i: usize| -> i64 {
                    let all = self.things[i].counters.iter();
                    all.filter(|c| k.as_ref().is_none_or(|k| same(k, &c.0)))
                        .map(|c| c.1)
                        .sum()
                };
                // Counters are gone with the object: what it last had is not kept here.
                self.sel(s)?.into_iter().map(of).sum()
            }
            Num::Past(p, total) => self.past(p, *total)?,
            Num::Distinct(what, s) => self.distinct(what, &self.sel(s)?)?,
            Num::Symbols(colours, s) => {
                let mut n = 0;
                for i in self.sel(s)? {
                    for y in &self.things[i].card.cost {
                        n += i64::from(match y {
                            Sym::Color(c) => colours.contains(c),
                            Sym::Hybrid(a, b) => colours.contains(a) || colours.contains(b),
                            Sym::Other => return None,
                            Sym::Generic(_) | Sym::X => false,
                        });
                    }
                }
                n
            }
            Num::Party(w) => {
                let s = self.one_seat(w)?;
                let roles = ["Cleric", "Rogue", "Warrior", "Wizard"];
                let may = self
                    .things
                    .iter()
                    .filter(|t| t.zone == Zone::Field && t.ctl == s && t.creature())
                    .map(|t| roles.map(|r| t.card.subtypes.iter().any(|x| x == r)));
                party(&may.collect::<Vec<_>>(), 0)
            }
            _ => return None,
        })
    }

    fn past(&self, p: &Past, total: bool) -> Option<i64> {
        let life = |w: &Who, sign: i64| {
            let seats = self.seats(w)?;
            let mine = self.more.lives.iter().filter(|l| seats.contains(&l.0));
            let all: Vec<i64> = mine.map(|l| l.1 * sign).filter(|n| *n > 0).collect();
            Some(if total {
                all.iter().sum()
            } else {
                all.len() as i64
            })
        };
        match p {
            Past::Gained(w) => life(w, 1),
            Past::Lost(w) => life(w, -1),
            _ if total => None,
            Past::Left(w) => {
                let seats = self.seats(w)?;
                let mine = self.more.left.iter().filter(|l| seats.contains(&l.1));
                Some(mine.count() as i64)
            }
            Past::Died(f) => {
                let mut n = 0;
                for (i, _, dead) in &self.more.left {
                    n += i64::from(*dead && self.is(*i, f)?);
                }
                Some(n)
            }
        }
    }

    /// Something that happened before the card is played.
    pub(in crate::proof) fn earlier(&mut self, line: String, was: Before) -> Option<()> {
        match was {
            Before::Here(i) => {
                self.put(i, Zone::Yard)?;
                self.things[i].moved = false;
            }
            Before::Life(s, n) => {
                self.life[s] -= n;
                self.more.lives.push((s, -n));
            }
            Before::Upright(_) => {}
        }
        self.more.prior.push((line, was));
        Some(())
    }

    /// The board as it was before that.
    pub(in crate::proof) fn rewind(&mut self) {
        for (_, was) in std::mem::take(&mut self.more.prior) {
            match was {
                Before::Here(i) => self.things[i].zone = Zone::Field,
                Before::Life(s, n) => self.life[s] += n,
                Before::Upright(v) => v.into_iter().for_each(|i| self.things[i].tapped = false),
            }
        }
    }

    /// How many different types, colours, names, powers or basic land types objects have.
    fn distinct(&self, what: &str, of: &[usize]) -> Option<i64> {
        let mut seen: Vec<String> = Vec::new();
        for i in of {
            let t = &self.things[*i];
            match what {
                "CardTypes" => seen.extend(t.card.types.iter().cloned()),
                "Colors" => seen.extend(t.card.colours.iter().map(char::to_string)),
                "Names" => seen.push((!t.card.name.is_empty()).then(|| t.card.name.clone())?),
                "Powers" => seen.push(t.size()?.0.to_string()),
                "BasicLandTypes" => {
                    let basic = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
                    let has = t.card.subtypes.iter();
                    seen.extend(has.filter(|x| basic.contains(&x.as_str())).cloned());
                }
                _ => return None,
            }
        }
        seen.sort_unstable();
        seen.dedup();
        Some(seen.len() as i64)
    }
}

/// The most of the four party roles that different creatures can fill (CR 700.8a).
fn party(may: &[[bool; 4]], role: usize) -> i64 {
    if role == 4 {
        return 0;
    }
    let mut best = party(may, role + 1);
    for k in (0..may.len()).filter(|k| may[*k][role]) {
        let mut rest = may.to_vec();
        rest.remove(k);
        best = best.max(1 + party(&rest, role + 1));
    }
    best
}
