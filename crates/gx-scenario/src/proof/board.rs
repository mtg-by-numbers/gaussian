//! The standing board of the proof templates, and what is stated of it before and after.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

pub(in crate::proof) mod brawl;
mod supply;

use super::cost::adds;
use super::text::{self, Filt, Kind, Op, Sel, Target};
use super::world::{Facts, Pick, Thing, World, Zone};
use crate::template::expand;
use crate::template::face::{Ab, Corpus, Face, Sym};
use std::collections::BTreeMap;
use std::sync::OnceLock;

pub(super) const LOYALTY: i64 = 10;
const LIBRARY: i64 = 8;
pub(super) const X: i64 = 2;

const QUIET_BASE: &str = "Flying Trample Vigilance Haste Flash Reach FirstStrike DoubleStrike \
    Menace Lifelink Defender Deathtouch";
const QUIET_MORE: &str =
    "Protection Landwalk Prowess Hexproof Shroud Indestructible Shadow Fear Intimidate Skulk";

pub(super) fn quiet_kw(k: &str, all: bool) -> bool {
    QUIET_BASE.split(' ').any(|x| x == k) || all && QUIET_MORE.split(' ').any(|x| x == k)
}

pub struct Stock<'a> {
    corpus: &'a Corpus,
    standing: Vec<(&'static str, usize, Zone, Face)>,
    pub(super) probes: Vec<(char, Face)>,
    pub(super) kill: Face,
    pub(super) land: Face,
    pub(super) boon: Face,
    pub(super) balm: (Face, i64),
    pub(super) guards: Vec<Face>,
    more: Vec<(&'a Face, OnceLock<bool>)>,
}

fn still(f: &Face) -> bool {
    let quiet = |a: &Ab| match a.kind.as_str() {
        "Keyword" => a.keyword().is_some_and(|k| quiet_kw(k, false)),
        "Activated" => {
            !f.is("Creature") && !f.is("Planeswalker") && (f.is("Land") || !adds(&a.value))
        }
        _ => false,
    };
    !f.subtypes.iter().any(|s| s == "Aura" || s == "Equipment") && f.abilities.iter().all(quiet)
}

fn destroys(f: &Face) -> bool {
    let [a] = &f.abilities[..] else { return false };
    let read = || text::text(text::only(&a.value, &["announcement", "body"])?);
    f.types == ["Instant"]
        && a.kind == "Spell"
        && read().is_some_and(|t| {
            t.ops == [Op::Destroy(Sel::Target(0))]
                && matches!(&t.targets[..], [t] if t.filter == Filt::Type("Creature".into()))
        })
}

fn untargeted(f: &Face) -> Option<text::Text> {
    let [a] = &f.abilities[..] else { return None };
    let plain = |s: &Sym| matches!(s, Sym::Color(_) | Sym::Generic(_));
    (f.types == ["Instant"] && a.kind == "Spell" && f.cost.iter().all(plain)).then_some(())?;
    let t = text::text(text::only(&a.value, &["announcement", "body"])?)?;
    t.targets.is_empty().then_some(t)
}

fn heals(f: &Face) -> Option<i64> {
    match untargeted(f)?.ops[..] {
        [Op::Gain(text::Who::You, text::Num::Is(n))] => Some(n),
        _ => None,
    }
}

impl<'a> Stock<'a> {
    pub fn new(corpus: &'a Corpus) -> Option<Stock<'a>> {
        let body = |size: (i64, i64), colour: char| {
            corpus.first(|f| {
                f.types == ["Creature"]
                    && f.vanilla()
                    && f.supertypes.is_empty()
                    && f.size == Some(size)
                    && f.colours == [colour]
            })
        };
        let plain = |t: &str| {
            corpus.first(|f| {
                f.types == [t] && f.supertypes.is_empty() && still(f) && f.colours.len() < 2
            })
        };
        let land =
            corpus.first(|f| f.types == ["Land"] && f.vanilla() && f.supertypes == ["Basic"])?;
        let (mine, theirs, other) = (body((2, 2), 'G')?, body((3, 3), 'R')?, body((2, 1), 'B')?);
        let big = body((6, 6), 'G').or_else(|| body((5, 5), 'G'))?;
        let (relic, charm) = (plain("Artifact")?, plain("Enchantment")?);
        let spell = corpus
            .first(|f| f.types == ["Instant"] && f.abilities.len() == 1 && f.colours.len() == 1)?;
        let kill = corpus.first(destroys)?.clone();
        let boon = corpus.first(|f| untargeted(f).is_some())?.clone();
        let balm = corpus.first(|f| heals(f).is_some())?;
        let standing = [
            ("mc", 0, Zone::Field, mine),
            ("tc", 1, Zone::Field, theirs),
            ("tb", 1, Zone::Field, big),
            ("oc", 2, Zone::Field, other),
            ("ma", 0, Zone::Field, relic),
            ("ta", 1, Zone::Field, relic),
            ("me", 0, Zone::Field, charm),
            ("te", 1, Zone::Field, charm),
            ("ml", 0, Zone::Field, land),
            ("tl", 1, Zone::Field, land),
            ("gc", 0, Zone::Yard, theirs),
            ("gi", 0, Zone::Yard, spell),
            ("gl", 0, Zone::Yard, land),
            ("hc", 1, Zone::Yard, mine),
            ("hi", 1, Zone::Yard, spell),
        ];
        let probes: Vec<(char, Face)> = "WUBRG"
            .chars()
            .map(|c| {
                corpus
                    .first(|f| f.vanilla() && f.is("Creature") && f.cost == [Sym::Color(c)])
                    .map(|f| (c, f.clone()))
            })
            .collect::<Option<_>>()?;
        let guards = stock_guards(corpus, &probes, big)?;
        let more = corpus
            .faces
            .iter()
            .filter(|f| still(f) && !f.is("Instant") && !f.is("Sorcery") && !f.is("Battle"))
            .filter(|f| !f.is("Creature") || f.size.is_some_and(|(_, t)| t > 0))
            .map(|f| (f, OnceLock::new()))
            .collect();
        Some(Stock {
            corpus,
            standing: standing.map(|(r, s, z, f)| (r, s, z, f.clone())).to_vec(),
            probes,
            guards,
            kill,
            boon,
            balm: (balm.clone(), heals(balm)?),
            land: land.clone(),
            more,
        })
    }

    pub(super) fn quiet(&self) -> impl Iterator<Item = &Face> {
        self.more.iter().map(|m| m.0)
    }

    pub(super) fn role(&self, name: &str) -> Option<&Face> {
        self.standing
            .iter()
            .find_map(|(r, _, _, f)| (*r == name).then_some(f))
    }

    pub(super) fn usable(&self, f: &Face) -> bool {
        if let Ok(k) = self
            .more
            .binary_search_by(|(m, _)| m.oracle_id.cmp(&f.oracle_id))
        {
            return *self.more[k]
                .1
                .get_or_init(|| self.corpus.supported(&f.oracle_id));
        }
        self.corpus.supported(&f.oracle_id)
    }
}

pub(super) struct Board {
    pub world: World,
    pub ids: BTreeMap<String, String>,
    pub c: usize,
    pub first: Vec<Sym>,
    pub gone: Vec<usize>,
}

pub(super) fn board(stock: &Stock<'_>, i: usize, f: &Face) -> Board {
    let (c, s) = expand::seats(i);
    let o = (1..=4).find(|q| *q != c && *q != s).unwrap_or(1);
    let mut b = bare(c, LIBRARY);
    b.add(c, Zone::Hand, "s", f);
    for (role, seat, zone, face) in &stock.standing {
        let idx = b.add([c, s, o][*seat], *zone, role, face);
        b.world.things[idx].tapped = *role == "ml";
    }
    for q in 1..=4 {
        for k in ["a", "b"] {
            b.world.things.push(Thing::new(
                &format!("h{q}{k}"),
                Facts::default(),
                q,
                Zone::Hand,
            ));
        }
    }
    let base = b.world.things.len();
    b.world.deck = (0..LIBRARY as usize).map(|k| base + k).collect();
    for k in 1..=LIBRARY {
        b.world.things.push(Thing::new(
            &format!("l{k}"),
            Facts::default(),
            c,
            Zone::Library,
        ));
    }
    b.world.library[c] = 0;
    b
}

pub(super) fn bare(c: usize, n: i64) -> Board {
    Board {
        world: World {
            step: "main1",
            you: c,
            life: [20; 5],
            library: [n; 5],
            ..World::default()
        },
        ids: BTreeMap::new(),
        c,
        first: Vec::new(),
        gone: Vec::new(),
    }
}

impl Board {
    pub(super) fn add(&mut self, seat: usize, zone: Zone, tag: &str, f: &Face) -> usize {
        let i = self.world.things.len();
        self.world
            .things
            .push(Thing::new(tag, Facts::of(f), seat, zone));
        self.ids.insert(tag.into(), f.oracle_id.clone());
        i
    }

    fn on_stack(&mut self, stock: &Stock<'_>, t: &Target) -> Option<Vec<Pick>> {
        (t.max == 1 && self.first.is_empty()).then_some(())?;
        let mine = self.world.things[0].card.colours.clone();
        let cands = stock
            .probes
            .iter()
            .map(|p| &p.1)
            .chain(stock.more.iter().map(|m| m.0).filter(|f| f.cost.len() == 1));
        for f in cands {
            let [Sym::Color(k)] = f.cost[..] else {
                continue;
            };
            if mine.contains(&k) || !stock.corpus.supported(&f.oracle_id) {
                continue;
            }
            self.world
                .things
                .push(Thing::new("v", Facts::of(f), self.c, Zone::Stack));
            if let Some(out) = self.world.legal(t).filter(|l| l.len() == 1) {
                self.ids.insert("v".into(), f.oracle_id.clone());
                self.first.clone_from(&f.cost);
                return Some(out);
            }
            self.world.things.pop();
        }
        None
    }

    pub fn stock_up(&mut self, stock: &Stock<'_>, t: &Target) -> Option<Vec<Pick>> {
        if t.kind == Kind::Spell {
            return self.on_stack(stock, t);
        }
        let want = usize::try_from(t.max.max(1)).ok()?;
        let zone = match t.kind {
            Kind::Permanent | Kind::Any => Zone::Field,
            Kind::YardCard => Zone::Yard,
            Kind::Player(_) => return self.world.legal(t),
            Kind::Spell => return None,
        };
        let s = expand::seats(self.c - 1).1;
        for n in 0..want {
            let legal = self.world.legal(t)?;
            if legal.len() > n && legal.len() >= want {
                return Some(legal);
            }
            let found = stock.quiet().find_map(|f| {
                [s, self.c].into_iter().find_map(|q| {
                    [false, true].into_iter().find_map(|tapped| {
                        if f.is("Land") && q == self.c && zone == Zone::Field && !tapped {
                            return None;
                        }
                        let mut x = Thing::new(
                            &format!("x{}", self.world.things.len()),
                            Facts::of(f),
                            q,
                            zone,
                        );
                        x.tapped = tapped && zone == Zone::Field;
                        self.world.things.push(x);
                        let ok = self.world.legal(t).is_some_and(|l| l.len() > legal.len())
                            && stock.usable(f);
                        if !ok {
                            self.world.things.pop();
                        }
                        ok.then(|| f.oracle_id.clone())
                    })
                })
            })?;
            let tag = self.world.things.last()?.tag.clone();
            self.ids.insert(tag, found);
        }
        self.world.legal(t)
    }
}

pub(super) fn word(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() && i > 0 {
            out.push('-');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

/// One alphanumeric word (CR 205.3m; apostrophes are matched in `oracle::subtype_id`).
pub(super) fn simple(x: &str) -> bool {
    x.chars().all(char::is_alphanumeric) && !x.chars().skip(1).any(|c| c.is_ascii_uppercase())
}

fn stock_guards(corpus: &Corpus, probes: &[(char, Face)], big: &Face) -> Option<Vec<Face>> {
    let mut guards: Vec<Face> = probes.iter().map(|p| p.1.clone()).collect();
    let art = corpus.first(|f| f.is("Artifact") && f.is("Creature") && f.vanilla())?;
    guards.push(art.clone());
    for k in ["Flying", "Reach", "Shadow", "Horsemanship"] {
        let g = corpus.first(|f| {
            f.types == ["Creature"]
                && f.keywords == [k]
                && f.only_keywords()
                && f.size.is_some_and(|(_, t)| t > 0)
        })?;
        guards.push(g.clone());
    }
    guards.push(big.clone());
    Some(guards)
}

pub(super) fn facts(w: &World, c: usize) -> String {
    let pri = w
        .more
        .active
        .filter(|_| w.more.brawl.is_none() || !w.asks.is_empty())
        .unwrap_or(c);
    let mut out = vec![format!("decision p{pri} priority {}", w.step)];
    seat_facts(w, &mut out);
    w.things
        .iter()
        .filter(|t| t.zone != Zone::Library && t.zone != Zone::Gone)
        .for_each(|t| thing_facts(t, &mut out));
    out.join("\n")
}

fn seat_facts(w: &World, out: &mut Vec<String>) {
    let at = |s: usize, z: Zone| {
        w.things
            .iter()
            .filter(|t| t.owner == s && t.zone == z && !t.token)
            .count() as i64
    };
    for s in 1..=4 {
        let tok = w
            .things
            .iter()
            .filter(|t| t.token && t.ctl == s && t.zone != Zone::Gone)
            .count();
        let (l, h, d, y) = (
            w.life[s],
            w.hand[s] + at(s, Zone::Hand),
            w.library[s] + at(s, Zone::Library),
            w.yard[s] + at(s, Zone::Yard),
        );
        out.push(format!("life p{s} {l}\ncount p{s} hand {h}\ncount p{s} library {d}\ncount p{s} graveyard {y}\ntokens p{s} {tok}"));
    }
    out.extend(w.more.own.iter().map(|((s, k), n)| format!("{k} p{s} {n}")));
    if let Some(s) = w.more.monarch {
        out.push(format!("monarch p{s}"));
    }
    if let Some(h) = w.more.host.filter(|_| w.things[w.this].zone == Zone::Field) {
        out.push(format!(
            "attached @{} @{}",
            w.things[w.this].tag, w.things[h].tag
        ));
    }
    if !w.deck.is_empty() {
        let deck: Vec<String> = w
            .deck
            .iter()
            .map(|i| format!("@{}", w.things[*i].tag))
            .collect();
        out.push(format!("library p{} {}", w.you, deck.join(" ")));
    }
    if !w.more.tape.is_empty() {
        out.push("tape-empty".into());
    }
}

fn thing_facts(t: &Thing, out: &mut Vec<String>) {
    let h = format!("@{}", t.tag);
    if t.zone != Zone::Field {
        let z = match t.zone {
            Zone::Hand => "hand",
            Zone::Yard => "graveyard",
            Zone::Exile => "exile",
            _ => "stack",
        };
        out.push(format!("zone {h} {z}"));
        return;
    }
    let tap = if t.tapped { "tapped" } else { "untapped" };
    out.push(format!(
        "zone {h} battlefield\ncontroller {h} p{}\n{tap} {h}",
        t.ctl
    ));
    if t.creature()
        && let Some((p, q)) = t.size()
    {
        out.push(format!("stats {h} {p} {q}\ndamage {h} {}", t.damage));
    }
    out.extend(
        t.counters
            .iter()
            .map(|(k, n)| format!("counter {h} {k} {n}")),
    );
    out.extend(
        t.granted
            .iter()
            .filter(|k| !t.card.keywords.contains(*k))
            .map(|k| format!("has-keyword {h} {}", word(k))),
    );
    out.extend(
        t.lost
            .iter()
            .filter(|k| !t.has(k))
            .map(|k| format!("not-keyword {h} {}", word(k))),
    );
    if t.token || t.tag == "s" || t.card != t.print || t.reverted {
        out.extend(printed(t, &h));
    }
}

fn printed(t: &Thing, h: &str) -> Vec<String> {
    let mut out: Vec<String> = t
        .card
        .types
        .iter()
        .map(|x| format!("has-type {h} {}", word(x)))
        .collect();
    out.extend(
        t.card
            .subtypes
            .iter()
            .filter(|x| simple(x))
            .map(|x| format!("subtype {h} {x}")),
    );
    out.extend(
        t.card
            .keywords
            .iter()
            .filter(|k| quiet_kw(k, false))
            .map(|k| format!("has-keyword {h} {}", word(k))),
    );
    if t.card.colours.is_empty() {
        out.push(format!("colourless {h}"));
    } else {
        let cs: Vec<String> = t.card.colours.iter().map(char::to_string).collect();
        out.push(format!("colour {h} {}", cs.join(" ")));
    }
    out
}

fn setup_card(t: &Thing) -> String {
    let zone = match t.zone {
        Zone::Field => "battlefield",
        Zone::Yard => "graveyard",
        Zone::Library => "library",
        _ => "hand",
    };
    let mut flag = String::from(if t.tapped { " tapped" } else { "" });
    if t.zone == Zone::Field {
        if t.sick {
            flag.push_str(" sick");
        }
        for (k, n) in &t.counters {
            flag.push_str(&format!(" counter {k} {n}"));
        }
    }
    let name = if t.card == Facts::default() {
        "Filler Card".into()
    } else {
        format!("@{}", t.tag)
    };
    format!("card p{} {zone} \"{name}\" as @{}{flag}", t.owner, t.tag)
}

pub(super) fn setup(w: &World, cost: &[Sym]) -> Option<String> {
    let mut out: Vec<String> = w
        .things
        .iter()
        .filter(|t| t.zone != Zone::Library)
        .chain(w.deck.iter().map(|k| &w.things[*k]))
        .map(setup_card)
        .collect();
    for s in (1..=4).filter(|&s| w.library[s] > 0) {
        out.push(format!(
            "card p{s} library \"Filler Card\" x {}",
            w.library[s]
        ));
    }
    out.extend(w.more.own.iter().map(|((s, k), n)| format!("{k} p{s} {n}")));
    let mut cost = cost.to_vec();
    if w.more.brawl.is_none()
        && let Some((s, more)) = &w.more.purse
    {
        if *s == w.you {
            cost.extend(more.iter().cloned());
        } else {
            out.push(format!("mana p{s} {}", expand::mana(more, X as u32)?));
        }
    }
    let mana = expand::mana(&cost, X as u32)?;
    if !mana.is_empty() {
        out.push(format!("mana p{} {mana}", w.you));
    }
    Some(out.join("\n"))
}
