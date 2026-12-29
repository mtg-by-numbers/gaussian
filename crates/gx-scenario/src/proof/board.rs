//! The standing board of the proof templates, and what is stated of it before and after.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

pub(in crate::proof) mod brawl;
pub(in crate::proof) mod supply;

use super::cost::{adds, cost};
use super::text::{self, Filt, Kind, Op, Sel, Target};
use super::world::{Facts, Pick, Thing, World, Zone};
use crate::template::expand;
use crate::template::face::{Ab, Corpus, Face, Sym, str_at};
use std::collections::{BTreeMap, BTreeSet};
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

struct Aims<'a> {
    spells: Vec<(&'a Face, OnceLock<bool>)>,
    perms: Vec<(&'a Face, Vec<Sym>, OnceLock<bool>)>,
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
    aims: Aims<'a>,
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

fn spell_instant(f: &Face) -> Option<text::Text> {
    let [a] = &f.abilities[..] else { return None };
    let plain = |s: &Sym| matches!(s, Sym::Color(_) | Sym::Generic(_));
    (f.types == ["Instant"] && a.kind == "Spell" && f.cost.iter().all(plain)).then_some(())?;
    text::text(text::only(&a.value, &["announcement", "body"])?)
}

fn single_creature_target(ts: &[Target]) -> bool {
    let [t] = ts else { return false };
    t.min == 1
        && t.max == 1
        && ((t.kind == Kind::Permanent && t.filter == Filt::Type("Creature".into()))
            || (t.kind == Kind::Any && t.filter == Filt::Any))
}

fn aim_spell(f: &Face) -> bool {
    let [a] = &f.abilities[..] else { return false };
    let plain = |s: &Sym| matches!(s, Sym::Color(_) | Sym::Generic(_));
    (f.types == ["Instant"] || f.types == ["Sorcery"])
        && f.supertypes.is_empty()
        && a.kind == "Spell"
        && !f.cost.is_empty()
        && f.cost.iter().all(plain)
        && text::only(&a.value, &["announcement", "body"])
            .and_then(text::text)
            .is_some_and(|t| single_creature_target(&t.targets))
}

fn aim_perm(f: &Face) -> Option<Vec<Sym>> {
    let bad = "Instant Sorcery Planeswalker Battle";
    if bad.split(' ').any(|t| f.is(t))
        || f.subtypes.iter().any(|s| s == "Aura")
        || (f.is("Creature") && f.size.is_none_or(|(_, t)| t <= 0))
    {
        return None;
    }
    let mut act = None;
    for a in &f.abilities {
        match a.kind.as_str() {
            "Keyword" if a.keyword().is_some_and(|k| quiet_kw(k, true)) => {}
            "Activated" if act.is_none() => act = Some(&a.value),
            _ => return None,
        }
    }
    let v = text::only(act?, &["announcement", "body", "cost", "limits", "origin"])?;
    (str_at(v, &["origin"]) == Some("Ordinary")).then_some(())?;
    text::only(v.get("limits")?, &[])?;
    let c = cost(v.get("cost")?)?;
    let plain = |s: &Sym| matches!(s, Sym::Color(_) | Sym::Generic(_));
    let ok = c.parts.is_empty()
        && !c.sacrifice
        && c.life == 0
        && c.loyalty == 0
        && c.mana.iter().all(plain);
    let t = ok.then(|| text::text(v))??;
    single_creature_target(&t.targets).then_some(c.mana)
}

fn stock_aims(corpus: &Corpus) -> Aims<'_> {
    let spells = corpus
        .faces
        .iter()
        .filter(|f| aim_spell(f))
        .map(|f| (f, OnceLock::new()))
        .collect();
    let perms = corpus
        .faces
        .iter()
        .filter_map(|f| aim_perm(f).map(|m| (f, m, OnceLock::new())))
        .collect();
    Aims { spells, perms }
}

fn stock_spells(corpus: &Corpus) -> Option<(Face, Face, (Face, i64))> {
    let heals = |f: &Face| match spell_instant(f).filter(|t| t.targets.is_empty())?.ops[..] {
        [Op::Gain(text::Who::You, text::Num::Is(n))] => Some(n),
        _ => None,
    };
    let kill = corpus.first(|f| {
        spell_instant(f).is_some_and(|t| {
            t.ops == [Op::Destroy(Sel::Target(0))]
                && matches!(&t.targets[..], [t] if t.filter == Filt::Type("Creature".into()))
        })
    })?;
    let boon = corpus.first(|f| spell_instant(f).is_some_and(|t| t.targets.is_empty()))?;
    let balm = corpus.first(|f| heals(f).is_some())?;
    Some((kill.clone(), boon.clone(), (balm.clone(), heals(balm)?)))
}

impl<'a> Stock<'a> {
    pub(super) fn corpus(&self) -> &'a Corpus {
        self.corpus
    }

    pub fn new(corpus: &'a Corpus) -> Option<Stock<'a>> {
        let body = |sz, col| {
            corpus.first(|f| {
                f.types == ["Creature"]
                    && f.vanilla()
                    && f.supertypes.is_empty()
                    && f.size == Some(sz)
                    && f.colours == [col]
            })
        };
        let plain = |t| {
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
        let (kill, boon, balm) = stock_spells(corpus)?;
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
        let probes: Vec<_> = "WUBRG"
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
            .filter(|f| {
                still(f)
                    && !f.is("Instant")
                    && !f.is("Sorcery")
                    && !f.is("Battle")
                    && (!f.is("Creature") || f.size.is_some_and(|(_, t)| t > 0))
            })
            .map(|f| (f, OnceLock::new()))
            .collect();
        Some(Stock {
            corpus,
            standing: standing.map(|(r, s, z, f)| (r, s, z, f.clone())).to_vec(),
            probes,
            guards,
            kill,
            boon,
            balm,
            land: land.clone(),
            more,
            aims: stock_aims(corpus),
        })
    }

    pub(super) fn aim_spell(&self, want: impl Fn(&Face) -> bool) -> Option<&Face> {
        self.aims.spells.iter().find_map(|(f, ok)| {
            (want(f) && *ok.get_or_init(|| self.corpus.supported(&f.oracle_id))).then_some(*f)
        })
    }

    pub(super) fn aim_perm(&self, want: impl Fn(&Face) -> bool) -> Option<(&Face, &[Sym])> {
        self.aims.perms.iter().find_map(|(f, m, ok)| {
            (want(f) && *ok.get_or_init(|| self.corpus.supported(&f.oracle_id)))
                .then_some((*f, m.as_slice()))
        })
    }

    pub(super) fn quiet(&self) -> impl Iterator<Item = &Face> {
        self.more.iter().map(|m| m.0)
    }

    pub(super) fn role(&self, name: &str) -> Option<&Face> {
        self.standing.iter().find(|x| x.0 == name).map(|x| &x.3)
    }

    pub(super) fn usable(&self, f: &Face) -> bool {
        match self
            .more
            .binary_search_by(|(m, _)| m.oracle_id.cmp(&f.oracle_id))
        {
            Ok(k) => *self.more[k]
                .1
                .get_or_init(|| self.corpus.supported(&f.oracle_id)),
            Err(_) => self.corpus.supported(&f.oracle_id),
        }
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
    for (q, z, tag) in (1..=4)
        .flat_map(|q| ["a", "b"].map(|k| (q, Zone::Hand, format!("h{q}{k}"))))
        .chain((1..=LIBRARY).map(|k| (c, Zone::Library, format!("l{k}"))))
    {
        b.world
            .things
            .push(Thing::new(&tag, Facts::default(), q, z));
    }
    let end = b.world.things.len();
    b.world.deck = (end - LIBRARY as usize..end).collect();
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
            let fits = |w: &World, _: usize| w.legal(t).is_some_and(|l| l.len() > legal.len());
            [s, self.c]
                .into_iter()
                .flat_map(|q| [(q, false), (q, true)])
                .find_map(|(q, tap)| self.place_if(stock, zone, q, tap, fits))?;
        }
        self.world.legal(t)
    }
}

pub(super) fn word(s: &str) -> String {
    s.chars()
        .enumerate()
        .flat_map(|(i, c)| {
            (c.is_ascii_uppercase() && i > 0)
                .then_some('-')
                .into_iter()
                .chain(std::iter::once(c.to_ascii_lowercase()))
        })
        .collect()
}

/// One alphanumeric word (CR 205.3m; apostrophes are matched in `oracle::subtype_id`).
pub(super) fn simple(x: &str) -> bool {
    x.chars().all(char::is_alphanumeric) && !x.chars().skip(1).any(|c| c.is_ascii_uppercase())
}

fn stock_guards(corpus: &Corpus, probes: &[(char, Face)], big: &Face) -> Option<Vec<Face>> {
    let mut guards: Vec<Face> = probes.iter().map(|p| p.1.clone()).collect();
    guards.push(
        corpus
            .first(|f| f.is("Artifact") && f.is("Creature") && f.vanilla())?
            .clone(),
    );
    for k in ["Flying", "Reach", "Shadow", "Horsemanship"] {
        let ok = |f: &Face| {
            f.types == ["Creature"]
                && f.keywords == [k]
                && f.only_keywords()
                && f.size.is_some_and(|(_, t)| t > 0)
        };
        guards.push(corpus.first(ok)?.clone());
    }
    guards.push(big.clone());
    Some(guards)
}

fn priority(w: &World, c: usize) -> usize {
    w.more
        .active
        .filter(|_| w.more.brawl.is_none() || !w.asks.is_empty())
        .unwrap_or(c)
}

pub(super) fn facts(w: &World, c: usize) -> String {
    let pri = priority(w, c);
    let mut out = vec![format!("decision p{pri} priority {}", w.step)];
    seat_facts(w, &mut out);
    let granted: BTreeSet<&str> = w
        .things
        .iter()
        .filter(|t| t.zone == Zone::Field)
        .flat_map(|t| {
            t.granted
                .iter()
                .filter(|k| !t.card.keywords.contains(*k))
                .chain(&t.lost)
                .map(String::as_str)
        })
        .collect();
    w.things
        .iter()
        .filter(|t| !matches!(t.zone, Zone::Library | Zone::Gone))
        .for_each(|t| thing_facts(t, &granted, &mut out));
    out.join("\n")
}

/// The checks that a predefined token has its ability (CR 111.10), written after a board's
/// facts: it is offered to whoever has priority, once they hold the mana it costs.
pub(super) fn token_abilities(w: &World, c: usize) -> String {
    let pri = priority(w, c);
    let offered = |names: &[&str]| -> String {
        w.things
            .iter()
            .filter(|t| t.token && t.zone == Zone::Field && !t.tapped && t.ctl == pri)
            .filter(|t| t.card.subtypes.iter().any(|x| names.contains(&x.as_str())))
            .map(|t| format!("\noffered activate @{} 0", t.tag))
            .collect()
    };
    let mut out = offered(&["Treasure", "Gold"]);
    let paid = offered(&["Food", "Clue", "Lander"]);
    if let (false, Some(adds)) = (paid.is_empty(), brawl::adds(pri, &[Sym::Generic(2)])) {
        out.push_str(&format!(
            "\n\n[actions]\n{}\n\n[expect]{paid}",
            adds.join("\n")
        ));
    }
    out
}

fn seat_facts(w: &World, out: &mut Vec<String>) {
    let at = |s, z| {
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
        out.push(format!(
            "life p{s} {}\ncount p{s} hand {}\ncount p{s} library {}\ncount p{s} graveyard {}\ntokens p{s} {tok}",
            w.life[s],
            w.hand[s] + at(s, Zone::Hand),
            w.library[s] + at(s, Zone::Library),
            w.yard[s] + at(s, Zone::Yard),
        ));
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
        let deck: Vec<_> = w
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

fn thing_facts(t: &Thing, granted: &BTreeSet<&str>, out: &mut Vec<String>) {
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
    let lost: BTreeSet<&str> = t
        .lost
        .iter()
        .map(String::as_str)
        .chain(granted.iter().copied().filter(|_| t.creature()))
        .filter(|k| !t.has(k))
        .collect();
    out.extend(
        lost.into_iter()
            .map(|k| format!("not-keyword {h} {}", word(k))),
    );
    if t.token || t.tag == "s" || t.card != t.print || t.reverted {
        out.extend(printed(t, &h));
    }
}

fn printed(t: &Thing, h: &str) -> Vec<String> {
    let mut out: Vec<_> = t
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
    out.push(if t.card.colours.is_empty() {
        format!("colourless {h}")
    } else {
        let cs: Vec<_> = t.card.colours.iter().map(char::to_string).collect();
        format!("colour {h} {}", cs.join(" "))
    });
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
        t.counters
            .iter()
            .for_each(|(k, n)| flag.push_str(&format!(" counter {k} {n}")));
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
