//! Resolution memory, player counters, tape entries, and history for [`World`].
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{World, Zone};
use crate::proof::text::{Note, Num, Past, Sel, Who};
use crate::template::face::Sym;
use std::collections::BTreeMap;

/// One tape line, or two equivalent shuffle-tape lengths (CR 701.24b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tape {
    One(String),
    Either(String, String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct More {
    pub notes: BTreeMap<(Note, u32), Vec<(usize, u32)>>,
    pub values: BTreeMap<usize, i64>,
    pub bound: BTreeMap<usize, usize>,
    pub paid: BTreeMap<u32, bool>,
    pub own: BTreeMap<(usize, String), i64>,
    pub fog: Vec<usize>,
    pub tape: Vec<Tape>,
    pub wish: bool,
    pub purse: Option<(usize, Vec<Sym>)>,
    pub monarch: Option<usize>,
    pub brawl: Option<usize>,
    pub attacking: Vec<(usize, u32)>,
    pub blocking: Vec<(usize, u32)>,
    pub next: Option<bool>,
    pub kicked: bool,
    pub host: Option<usize>,
    pub active: Option<usize>,
    pub(super) in_eot: bool,
    pub eot: bool,
    pub non_eot_ce: bool,
    pub(super) lives: Vec<(usize, i64)>,
    pub(super) left: Vec<(usize, usize, bool)>,
    pub prior: Vec<(String, Before)>,
    pub shields: Vec<super::after::Shield>,
    pub(super) now: Option<u32>,
    pub(super) went: Vec<(usize, u32)>,
    pub(super) made: Vec<(usize, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Before {
    Here(usize),
    Life(usize, i64),
    Upright(Vec<usize>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Same,
    Rest,
    Last,
}

impl World {
    pub(super) fn noted(&mut self, r: u32, ops: &[crate::proof::text::Op]) -> Option<()> {
        let outer = self.more.now.replace(r);
        let (went, made) = (
            std::mem::take(&mut self.more.went),
            std::mem::take(&mut self.more.made),
        );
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
        self.more.went.extend(&mine);
        self.more.made.extend(&new);
        if !mine.is_empty() || !self.more.notes.contains_key(&(Note::Come, r)) {
            let (before, after) = match self.more.notes.get(&(Note::Chosen, r)) {
                Some(chosen) if mine.is_empty() => (chosen.clone(), chosen.clone()),
                _ => (mine.iter().map(|(i, g)| (*i, g - 1)).collect(), mine),
            };
            self.more.notes.insert((Note::Gone, r), before);
            self.more.notes.insert((Note::Come, r), after);
        }
        self.more.notes.insert((Note::Made, r), new);
        self.more.now = outer;
        Some(())
    }

    pub(super) fn note(&mut self, n: Note, v: &[usize]) {
        if let Some(r) = self.more.now {
            let list = v.iter().map(|i| (*i, self.things[*i].turns)).collect();
            self.more.notes.insert((n, r), list);
        }
    }

    fn list(&self, s: &Sel, how: How) -> Option<Vec<usize>> {
        Some(match s {
            Sel::Of(n, r) => self.noted_list(*n, *r, how)?,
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
            Sel::Union(all) => all
                .iter()
                .map(|s| self.list(s, how))
                .collect::<Option<Vec<_>>>()?
                .concat(),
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

    fn noted_list(&self, n: Note, r: u32, how: How) -> Option<Vec<usize>> {
        let mut out = Vec::new();
        for &(i, g) in self.more.notes.get(&(n, r))? {
            match how {
                How::Same if self.things[i].turns != g => return None,
                How::Rest if self.things[i].turns != g => {}
                _ => out.push(i),
            }
        }
        Some(out)
    }

    pub(super) fn read_sel(&self, s: &Sel, last: bool) -> Option<Vec<usize>> {
        self.list(s, if last { How::Last } else { How::Same })
    }

    pub(super) fn one_seat(&self, w: &Who) -> Option<usize> {
        match self.seats(w)?[..] {
            [s] => Some(s),
            _ => None,
        }
    }

    pub(super) fn other_number(&self, n: &Num) -> Option<i64> {
        Some(match n {
            Num::Named(k) => *self.more.values.get(k)?,
            Num::Life(w) => self.life[self.one_seat(w)?],
            Num::On(k, s) => self
                .sel(s)?
                .into_iter()
                .map(|i| self.things[i].count(k.as_deref()))
                .sum(),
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
            _ => return None,
        })
    }

    fn past(&self, p: &Past, total: bool) -> Option<i64> {
        match p {
            Past::Gained(w) => {
                let seats = self.seats(w)?;
                let it = self
                    .more
                    .lives
                    .iter()
                    .filter(|l| seats.contains(&l.0) && l.1 > 0);
                Some(if total {
                    it.map(|l| l.1).sum()
                } else {
                    it.count() as i64
                })
            }
            _ if total => None,
            Past::Died(f) => self.more.left.iter().try_fold(0, |n, &(i, _, dead)| {
                Some(n + i64::from(dead && self.is(i, f)?))
            }),
        }
    }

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

    pub(in crate::proof) fn rewind(&mut self) {
        for (_, was) in std::mem::take(&mut self.more.prior) {
            match was {
                Before::Here(i) => self.things[i].zone = Zone::Field,
                Before::Life(s, n) => self.life[s] += n,
                Before::Upright(v) => v.into_iter().for_each(|i| self.things[i].tapped = false),
            }
        }
    }

    fn distinct(&self, what: &str, of: &[usize]) -> Option<i64> {
        let mut seen: Vec<String> = Vec::new();
        for &i in of {
            let c = &self.things[i].card;
            match what {
                "CardTypes" => seen.extend(c.types.iter().cloned()),
                "Colors" => seen.extend(c.colours.iter().map(char::to_string)),
                "BasicLandTypes" => seen.extend(
                    c.subtypes
                        .iter()
                        .filter(|x| {
                            ["Plains", "Island", "Swamp", "Mountain", "Forest"]
                                .contains(&x.as_str())
                        })
                        .cloned(),
                ),
                _ => return None,
            }
        }
        seen.sort_unstable();
        seen.dedup();
        Some(seen.len() as i64)
    }
}
