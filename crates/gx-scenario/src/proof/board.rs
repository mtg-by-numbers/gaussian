//! The standing board of the proof templates, and what is stated of it before and after.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::text::{Kind, Target};
use super::world::{Facts, Pick, Thing, World, Zone};
use crate::template::expand;
use crate::template::face::{Ab, Corpus, Face, Sym};
use gx_front::json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The loyalty counters of a planeswalker on the board.
pub(super) const LOYALTY: i64 = 10;

/// Blank cards in each library.
const LIBRARY: i64 = 8;

/// What `{X}` is announced as.
pub(super) const X: i64 = 2;

/// Keywords that change nothing on the standing board while nobody attacks.
pub(super) const QUIET: [&str; 22] = [
    "Flying",
    "Trample",
    "Vigilance",
    "Haste",
    "Flash",
    "Reach",
    "FirstStrike",
    "DoubleStrike",
    "Menace",
    "Lifelink",
    "Defender",
    "Deathtouch",
    "Protection",
    "Landwalk",
    "Prowess",
    "Hexproof",
    "Shroud",
    "Indestructible",
    "Shadow",
    "Fear",
    "Intimidate",
    "Skulk",
];

/// The cards the board is made of: fixed ones by role, and every quiet card for a text that
/// asks for more.
pub struct Stock<'a> {
    corpus: &'a Corpus,
    /// Role, seat (`0` the caster, `1` the opponent, `2` another one) and zone of each.
    standing: Vec<(&'static str, usize, Zone, Face)>,
    /// For each colour, a creature that costs one mana of it and nothing else.
    pub(super) probes: Vec<(char, Face)>,
    /// Cards that do nothing by themselves, in Oracle-id order.
    more: Vec<(&'a Face, OnceLock<bool>)>,
}

/// Whether a face does nothing on a battlefield by itself.
fn still(f: &Face) -> bool {
    let quiet = |a: &Ab| match a.kind.as_str() {
        "Keyword" => a.keyword().is_some_and(|k| QUIET[..12].contains(&k)),
        "Activated" => {
            !f.is("Creature") && !f.is("Planeswalker") && (f.is("Land") || !mana(&a.value))
        }
        _ => false,
    };
    !f.subtypes.iter().any(|s| s == "Aura" || s == "Equipment") && f.abilities.iter().all(quiet)
}

/// Whether an ability's text makes mana.
fn mana(v: &Value) -> bool {
    match v {
        Value::Str(s) => s == "AddMana",
        Value::Arr(a) => a.iter().any(mana),
        Value::Obj(o) => o.iter().any(|(_, x)| mana(x)),
        _ => false,
    }
}

impl<'a> Stock<'a> {
    /// Picks the board's cards from the release; `None` when one is missing.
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
            corpus.first(|f| f.types == ["Land"] && f.vanilla() && f.supertypes == ["Basic"]);
        let (mine, theirs, other) = (body((2, 2), 'G')?, body((3, 3), 'R')?, body((2, 1), 'B')?);
        // Most damage and most shrinking leaves it alive, so how much it was can be seen.
        let big = body((6, 6), 'G').or_else(|| body((5, 5), 'G'))?;
        let (relic, charm, spell) = (
            plain("Artifact")?,
            plain("Enchantment")?,
            corpus.first(|f| {
                f.types == ["Instant"] && f.abilities.len() == 1 && f.colours.len() == 1
            })?,
        );
        let standing = [
            ("mc", 0, Zone::Field, mine),
            ("tc", 1, Zone::Field, theirs),
            ("tb", 1, Zone::Field, big),
            ("oc", 2, Zone::Field, other),
            ("ma", 0, Zone::Field, relic),
            ("ta", 1, Zone::Field, relic),
            ("me", 0, Zone::Field, charm),
            ("te", 1, Zone::Field, charm),
            ("ml", 0, Zone::Field, land?),
            ("tl", 1, Zone::Field, land?),
            ("gc", 0, Zone::Yard, theirs),
            ("gi", 0, Zone::Yard, spell),
            ("gl", 0, Zone::Yard, land?),
            ("hc", 1, Zone::Yard, mine),
            ("hi", 1, Zone::Yard, spell),
        ];
        let probes = "WUBRG".chars().map(|c| {
            let one = |f: &&Face| f.vanilla() && f.is("Creature") && f.cost == [Sym::Color(c)];
            let f = corpus
                .faces
                .iter()
                .filter(one)
                .find(|f| corpus.supported(&f.oracle_id));
            Some((c, f?.clone()))
        });
        let more = (corpus.faces.iter())
            .filter(|f| still(f) && !f.is("Instant") && !f.is("Sorcery") && !f.is("Battle"))
            .filter(|f| !f.is("Creature") || f.size.is_some_and(|(_, t)| t > 0))
            .map(|f| (f, OnceLock::new()))
            .collect();
        Some(Stock {
            corpus,
            standing: standing.map(|(r, s, z, f)| (r, s, z, f.clone())).to_vec(),
            probes: probes.collect::<Option<_>>()?,
            more,
        })
    }
}

/// The board of one case and the cards on it, by handle.
pub(super) struct Board {
    pub world: World,
    pub ids: BTreeMap<String, String>,
    /// The caster's seat.
    pub c: usize,
    /// The cost of a card cast before the subject, `@v`; empty for none.
    pub first: Vec<Sym>,
}

pub(super) fn board(stock: &Stock<'_>, i: usize, f: &Face) -> Board {
    let (c, s) = expand::seats(i);
    let o = (1..=4).find(|q| *q != c && *q != s).unwrap_or(1);
    let mut ids = BTreeMap::new();
    let mut things = vec![Thing::new("s", Facts::of(f), c, Zone::Hand)];
    ids.insert("s".into(), f.oracle_id.clone());
    for (role, seat, zone, face) in &stock.standing {
        let mut t = Thing::new(role, Facts::of(face), [c, s, o][*seat], *zone);
        // The caster's land is tapped, so no payment has a choice to make.
        t.tapped = *role == "ml";
        things.push(t);
        ids.insert((*role).into(), face.oracle_id.clone());
    }
    // Blank cards with a handle: two in each hand, and the caster's whole library, top first.
    for q in 1..=4 {
        for k in ["a", "b"] {
            things.push(Thing::new(
                &format!("h{q}{k}"),
                Facts::default(),
                q,
                Zone::Hand,
            ));
        }
    }
    let deck: Vec<usize> = (0..LIBRARY as usize).map(|k| things.len() + k).collect();
    for k in 1..=LIBRARY {
        things.push(Thing::new(
            &format!("l{k}"),
            Facts::default(),
            c,
            Zone::Library,
        ));
    }
    let mut library = [LIBRARY; 5];
    library[c] = 0;
    let world = World {
        you: c,
        this: 0,
        x: 0,
        things,
        life: [20; 5],
        hand: [0; 5],
        library,
        yard: [0; 5],
        picks: Vec::new(),
        deck,
        asks: Vec::new(),
    };
    let first = Vec::new();
    Board {
        world,
        ids,
        c,
        first,
    }
}

impl Board {
    /// Has the caster cast a quiet card first, for a word that asks for a spell: one that costs a
    /// single mana of a colour the subject does not have, so each mana has one use.
    fn on_stack(&mut self, stock: &Stock<'_>, t: &Target) -> Option<Vec<Pick>> {
        (t.max == 1 && self.first.is_empty()).then_some(())?;
        let mine = self.world.things[0].card.colours.clone();
        let probes = stock.probes.iter().map(|p| &p.1);
        let others = (stock.more.iter().map(|m| m.0)).filter(|f| f.cost.len() == 1);
        let mut out = None;
        for f in probes.chain(others) {
            let [Sym::Color(k)] = f.cost[..] else {
                continue;
            };
            if mine.contains(&k) || !stock.corpus.supported(&f.oracle_id) {
                continue;
            }
            self.world
                .things
                .push(Thing::new("v", Facts::of(f), self.c, Zone::Stack));
            out = self.world.legal(t).filter(|l| l.len() == 1);
            if out.is_some() {
                self.ids.insert("v".into(), f.oracle_id.clone());
                self.first.clone_from(&f.cost);
                break;
            }
            self.world.things.pop();
        }
        out
    }

    /// Puts cards on the board until target word `t` has as many legal choices as it needs: a
    /// quiet card that is what the word asks for, on either side.
    pub fn stock_up(&mut self, stock: &Stock<'_>, t: &Target) -> Option<Vec<Pick>> {
        if t.kind == Kind::Spell {
            return self.on_stack(stock, t);
        }
        let want = usize::try_from(t.max.max(1)).ok()?;
        for n in 0..want {
            let legal = self.world.legal(t)?;
            if legal.len() > n && legal.len() >= want {
                return Some(legal);
            }
            let zone = match t.kind {
                Kind::Permanent | Kind::Any => Zone::Field,
                Kind::YardCard => Zone::Yard,
                Kind::Player(_) | Kind::Spell => return None,
            };
            let s = expand::seats(self.c - 1).1;
            let found = stock.more.iter().find_map(|(f, usable)| {
                [s, self.c].into_iter().find_map(|q| {
                    [false, true].into_iter().find_map(|tapped| {
                        let mut x = Thing::new(
                            &format!("x{}", self.world.things.len()),
                            Facts::of(f),
                            q,
                            zone,
                        );
                        x.tapped = tapped && zone == Zone::Field;
                        // An untapped land of the caster's would ask how to pay.
                        if f.is("Land") && q == self.c && zone == Zone::Field && !tapped {
                            return None;
                        }
                        self.world.things.push(x);
                        let ok = self.world.legal(t).is_some_and(|l| l.len() > legal.len())
                            && *usable.get_or_init(|| stock.corpus.supported(&f.oracle_id));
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

/// `CamelCase` as the scenario language writes a word.
fn word(s: &str) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if ch.is_ascii_uppercase() && i > 0 {
            out.push('-');
        }
        out.push(ch.to_ascii_lowercase());
    }
    out
}

/// Whether a subtype is written the same way here as in the rules' own list: a name of one word
/// (`Elf`), not one with a hyphen or an inner capital letter.
pub(super) fn simple(x: &str) -> bool {
    x != "Urzas"
        && x.chars().all(char::is_alphanumeric)
        && !x.chars().skip(1).any(|c| c.is_ascii_uppercase())
}

/// The expected facts: every seat's life and cards, and every named thing.
pub(super) fn facts(w: &World, c: usize) -> String {
    let mut out = vec![format!("decision p{c} priority main1")];
    let at = |s: usize, z: Zone| {
        w.things
            .iter()
            .filter(|t| t.owner == s && t.zone == z && !t.token)
            .count() as i64
    };
    for s in 1..=4 {
        out.push(format!("life p{s} {}", w.life[s]));
        out.push(format!("count p{s} hand {}", w.hand[s] + at(s, Zone::Hand)));
        out.push(format!(
            "count p{s} library {}",
            w.library[s] + at(s, Zone::Library)
        ));
        out.push(format!(
            "count p{s} graveyard {}",
            w.yard[s] + at(s, Zone::Yard)
        ));
        let mine = |t: &&Thing| t.token && t.ctl == s;
        out.push(format!(
            "tokens p{s} {}",
            w.things.iter().filter(mine).count()
        ));
    }
    let deck: Vec<String> = (w.deck.iter())
        .map(|i| format!("@{}", w.things[*i].tag))
        .collect();
    if !deck.is_empty() {
        out.push(format!("library p{} {}", w.you, deck.join(" ")));
    }
    for t in w.things.iter().filter(|t| t.zone != Zone::Library) {
        let h = format!("@{}", t.tag);
        if t.zone != Zone::Field {
            let z = match t.zone {
                Zone::Hand => "hand",
                Zone::Yard => "graveyard",
                Zone::Exile => "exile",
                _ => "stack",
            };
            out.push(format!("zone {h} {z}"));
            continue;
        }
        out.push(format!("zone {h} battlefield"));
        out.push(format!("controller {h} p{}", t.ctl));
        out.push(format!(
            "{} {h}",
            if t.tapped { "tapped" } else { "untapped" }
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
                .map(|k| format!("has-keyword {h} {}", word(k))),
        );
        if t.token || t.tag == "s" {
            out.extend(printed(t, &h));
        }
    }
    out.join("\n")
}

/// The characteristics of a token, or of the card itself.
fn printed(t: &Thing, h: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    out.extend(
        t.card
            .types
            .iter()
            .map(|x| format!("has-type {h} {}", word(x))),
    );
    out.extend(
        t.card
            .subtypes
            .iter()
            .filter(|x| simple(x))
            .map(|x| format!("subtype {h} {x}")),
    );
    let plain = |k: &&String| QUIET[..12].contains(&k.as_str());
    out.extend(
        t.card
            .keywords
            .iter()
            .filter(plain)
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

/// The setup lines of the board before anything happened.
pub(super) fn setup(b: &Board, cost: &[Sym]) -> Option<String> {
    let mut out = Vec::new();
    for t in &b.world.things {
        let zone = match t.zone {
            Zone::Field => "battlefield",
            Zone::Yard => "graveyard",
            Zone::Library => "library",
            _ => "hand",
        };
        let mut flag = String::from(if t.tapped { " tapped" } else { "" });
        if zone == "battlefield" {
            for (k, n) in &t.counters {
                flag.push_str(&format!(" counter {k} {n}"));
            }
        }
        let name = if t.card == Facts::default() {
            "Filler Card".into()
        } else {
            format!("@{}", t.tag)
        };
        out.push(format!(
            "card p{} {zone} \"{name}\" as @{}{flag}",
            t.owner, t.tag
        ));
    }
    for s in (1..=4).filter(|s| *s != b.c) {
        out.push(format!("card p{s} library \"Filler Card\" x {LIBRARY}"));
    }
    let mana = expand::mana(cost, X as u32)?;
    if !mana.is_empty() {
        out.push(format!("mana p{} {mana}", b.c));
    }
    Some(out.join("\n"))
}
