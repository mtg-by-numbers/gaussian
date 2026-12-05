//! A real Commander list played today, with each card the engine cannot yet
//! run replaced by a stand-in, and said so per seat (CR 903.3, 903.4,
//! 903.5a, 903.5b, 903.5c).
//!
//! [`Stock::load`] reads, once per process, every compiling pool card (its
//! primary type, mana value, colour identity, colours it can make, whether
//! it is a legendary creature, its Commander legality) and the release's
//! facts of every card (primary type, mana value, colour identity): a
//! blocked card has no compiled row, so its facts come from the release's
//! own record. [`stand_in`] then walks a resolved list:
//!
//! 1. A blocked commander is stood in by a compiling legendary creature
//!    whose identity is exactly the commander's (903.3, 903.4).
//! 2. Every other blocked card is stood in by a compiling card of the same
//!    primary type (land, creature, planeswalker, battle, artifact,
//!    enchantment, instant, sorcery: the first the card has), inside the
//!    commander's identity (903.5c), not already in the list (903.5b, basic
//!    lands excepted), Commander-legal (a card with no legality row is
//!    unknown and allowed), with the mana value closest to the blocked
//!    card's, ties to the lowest Oracle id. A land stands in for a land
//!    that makes only colours inside the identity. A list with no commander
//!    (a two-seat Limited run) uses the colours of its own cards instead.
//! 3. A card with no candidate is reported (`no stand-in: <type>, identity
//!    <bits>`) and the list is not playable.
//!
//! Deterministic: no randomness, ties by Oracle id. Output names cards by
//! Oracle id pairs only; the stand-ins' names are kept in memory for the
//! player's own screen.
//!
//! Design: [15-everything-in.md](../../../../docs/hld/15-everything-in.md) ("Real lists with stand-ins").

use std::collections::{BTreeMap, BTreeSet};

use gx_compile::layout::{Row, compile, types};
use gx_front::ogram;
use gx_prog::format::{LegalityField, Status};
use gx_prog::table::NameId;

use super::link::Pool;
use super::names::{Line, Resolved, Section};
use crate::real::Missing;

/// The primary types in the order a card's first one counts (land,
/// creature, planeswalker, battle, artifact, enchantment, instant,
/// sorcery): the word in a type line, the row bit and the name reported.
const PRIMARY: [(&str, u16, &str); 8] = [
    ("Land", types::LAND, "land"),
    ("Creature", types::CREATURE, "creature"),
    ("Planeswalker", types::PLANESWALKER, "planeswalker"),
    ("Battle", types::BATTLE, "battle"),
    ("Artifact", types::ARTIFACT, "artifact"),
    ("Enchantment", types::ENCHANTMENT, "enchantment"),
    ("Instant", types::INSTANT, "instant"),
    ("Sorcery", types::SORCERY, "sorcery"),
];

/// A card's facts from the release record (for a card that does not
/// compile): primary type index into [`PRIMARY`], mana value, identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Facts {
    /// Index into the primary type table, `None` for a type outside it.
    pub primary: Option<usize>,
    /// Mana value.
    pub mana_value: u8,
    /// Colour identity, WUBRG in bits 0 to 4.
    pub identity: u8,
}

/// One compiling pool card as a candidate.
#[derive(Clone, Debug)]
struct Cand {
    id: String,
    name: String,
    primary: Option<usize>,
    mana_value: u8,
    identity: u8,
    produces: u8,
    /// Has a basic land type (CR 903.5d checks what it could produce).
    typed: bool,
    basic: bool,
    legend: bool,
    legal: bool,
}

/// The candidates and the release's facts, loaded once.
pub struct Stock {
    cands: Vec<Cand>,
    facts: BTreeMap<String, Facts>,
}

fn primary_of_row(r: &Row) -> Option<usize> {
    PRIMARY.iter().position(|&(_, bit, _)| r.types & bit != 0)
}

/// The facts of a release record's `source` (type line, `cmc`, colour
/// identity).
fn facts_of(line: &[u8]) -> Option<Facts> {
    let v = gx_front::json::parse(line).ok()?;
    let src = v.get("source")?;
    let tl = src.get("type_line")?.str()?;
    let front = tl.split("//").next().unwrap_or("");
    let main = front.split('\u{2014}').next().unwrap_or("");
    let primary = PRIMARY
        .iter()
        .position(|&(w, _, _)| main.split_whitespace().any(|x| x == w));
    let mv = match src.get("cmc") {
        Some(gx_front::json::Value::Num(f)) => f.clamp(0.0, 255.0) as i64,
        Some(c) => c.int().unwrap_or(0),
        None => 0,
    };
    let identity = src
        .get("color_identity")
        .and_then(|a| a.arr())
        .unwrap_or(&[])
        .iter()
        .filter_map(|c| c.str())
        .fold(0u8, |b, c| b | "WUBRG".find(c).map_or(0, |i| 1u8 << i));
    Some(Facts {
        primary,
        mana_value: u8::try_from(mv.clamp(0, 255)).unwrap_or(0),
        identity,
    })
}

impl Stock {
    /// Reads the release: every compiling pool card of `pool` and the facts
    /// of every card's first face. [`Missing::Absent`] with no release.
    pub fn load(pool: &Pool) -> Result<Stock, Missing> {
        let dir = ogram::default_dir().ok_or(Missing::Absent)?;
        let broken = |e: &dyn core::fmt::Debug| Missing::Broken(format!("{e:?}"));
        let rel = ogram::Release::open(&dir).map_err(|e| broken(&e))?;
        let legal = rel.legalities().map_err(|e| broken(&e))?;
        // CR 903.4: a card's colour identity is the whole card's; a face
        // record of a two-part card carries none of its own, so the Oracle
        // snapshot's card-level identity wins where it has one.
        let whole = rel.color_identities().map_err(|e| broken(&e))?;
        let mut facts = BTreeMap::new();
        rel.faces(|f, line| {
            if f.face_index == 0
                && let Some(mut x) = facts_of(line)
            {
                if let Some(&i) = whole.get(&f.oracle_id) {
                    x.identity = i;
                }
                facts.insert(f.oracle_id.clone(), x);
            }
        })
        .map_err(|e| broken(&e))?;
        let st = gx_compile::filter::Subtypes::default();
        let mut cands = Vec::new();
        for l in pool.all() {
            let Ok(row) = compile(&l.card, &st) else {
                continue;
            };
            let facts = gx_compile::layout::deck_facts(NameId(0), &[&l.card]);
            let word = crate::real::legality_of(legal.get(&l.oracle_id));
            let status = word.get(LegalityField::Commander);
            cands.push(Cand {
                id: l.oracle_id.clone(),
                name: l.name.clone(),
                primary: primary_of_row(&row),
                mana_value: row.mana_value,
                identity: gx_compile::layout::identity_of(&[&l.card]),
                produces: facts.produces.or(facts.land_types.mana()).bits(),
                typed: !facts.land_types.is_empty(),
                basic: row.supertypes & 1 != 0,
                legend: row.types & types::CREATURE != 0 && row.supertypes & 2 != 0,
                legal: !legal.contains_key(&l.oracle_id)
                    || matches!(status, Status::Legal | Status::Restricted),
            });
        }
        Ok(Stock { cands, facts })
    }

    /// The release's facts of the card `oracle_id`.
    pub fn facts(&self, oracle_id: &str) -> Option<Facts> {
        self.facts.get(oracle_id).copied()
    }

    /// The facts of a compiling card.
    fn cand(&self, id: &str) -> Option<&Cand> {
        self.cands
            .binary_search_by(|c| c.id.as_str().cmp(id))
            .ok()
            .and_then(|i| self.cands.get(i))
    }
}

/// One stand-in: the blocked card's Oracle id (its line, when it did not
/// resolve), the stand-in's, and the primary type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    /// The blocked card.
    pub blocked: String,
    /// The card standing in for it.
    pub stand_in: String,
    /// The primary type both have.
    pub primary: &'static str,
}

/// A list with its stand-ins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoodIn {
    /// The list's lines after the stand-ins (the original order; a blocked
    /// card's line holds its stand-ins, one copy each).
    pub lines: Vec<Resolved>,
    /// Each stand-in.
    pub pairs: Vec<Pair>,
    /// A commander was stood in.
    pub commander: bool,
    /// Each card with no stand-in, as `no stand-in: <type>, identity <bits>`.
    pub failures: Vec<String>,
}

impl StoodIn {
    /// Stand-ins found for every blocked card (the list still has to pass
    /// the report's own checks to be playable).
    pub fn complete(&self) -> bool {
        self.failures.is_empty()
    }

    /// The headline for a seat in a game record.
    pub fn headline(&self) -> String {
        format!("real list, {} stand-ins", self.pairs.len())
    }

    /// The one report line: `stood in: N cards (commander: yes|no);
    /// playable: yes|no`, `playable` as the caller's final verdict.
    pub fn line(&self, playable: bool) -> String {
        format!(
            "stood in: {} cards (commander: {}); playable: {}",
            self.pairs.len(),
            if self.commander { "yes" } else { "no" },
            if playable { "yes" } else { "no" }
        )
    }

    /// The stand-ins as Oracle id pairs, one per line, for the private
    /// report (never names).
    pub fn render_pairs(&self) -> String {
        self.pairs
            .iter()
            .map(|p| format!("  stand-in {} {} {}\n", p.blocked, p.stand_in, p.primary))
            .collect()
    }
}

fn bits_text(b: u8) -> String {
    let s: String = "WUBRG"
        .chars()
        .enumerate()
        .filter(|(i, _)| b & (1 << i) != 0)
        .map(|(_, c)| c)
        .collect();
    if s.is_empty() { "C".to_owned() } else { s }
}

fn type_name(p: Option<usize>) -> &'static str {
    p.and_then(|i| PRIMARY.get(i))
        .map_or("other", |&(_, _, n)| n)
}

/// The compiling card standing in for a card of `facts` inside `bound`
/// (exactly `bound` for a commander), not in `used`: closest mana value,
/// then lowest Oracle id. `stock.cands` is in Oracle-id order, so the first
/// minimum wins the tie.
fn pick<'a>(
    stock: &'a Stock,
    facts: Facts,
    bound: u8,
    commander: bool,
    used: &BTreeSet<String>,
) -> Option<&'a Cand> {
    stock
        .cands
        .iter()
        .filter(|c| c.legal)
        .filter(|c| {
            if commander {
                c.legend && c.identity == facts.identity
            } else {
                c.primary == facts.primary
                    && c.identity & !bound == 0
                    && ((facts.primary != Some(0) && !c.typed) || c.produces & !bound == 0)
            }
        })
        .filter(|c| (c.basic && !commander) || !used.contains(&c.id))
        .min_by_key(|c| c.mana_value.abs_diff(facts.mana_value))
}

/// A stand-in's line: the card by Oracle id, one copy, where `at` was.
fn line_of(c: &Cand, at: u32, section: Section) -> Resolved {
    Resolved {
        line: Line {
            count: 1,
            name: c.name.clone(),
            section,
            at,
        },
        oracle: Some(c.id.clone()),
        by_name: false,
        disagree: false,
        nearest: Vec::new(),
    }
}

/// Replaces every blocked card of `lines` (any refusal reason, absent from
/// the pool included) with a stand-in from `stock`, the commander first.
pub fn stand_in(lines: &[Resolved], pool: &Pool, stock: &Stock) -> StoodIn {
    let blocked = |r: &Resolved| -> bool {
        r.oracle
            .as_deref()
            .is_none_or(|id| !pool.reasons(id).is_empty())
    };
    let key = |r: &Resolved| r.oracle.clone().unwrap_or_else(|| "unresolved".to_owned());
    let mut out = StoodIn::default();
    let mut used: BTreeSet<String> = lines
        .iter()
        .filter(|r| !blocked(r))
        .filter_map(|r| r.oracle.clone())
        .collect();
    let mut slot: Vec<Vec<Resolved>> = vec![Vec::new(); lines.len()];
    let mut bound = 0u8;
    // Commanders first: they set the identity every other stand-in lives in.
    for (i, r) in lines.iter().enumerate() {
        if r.line.section != Section::Commander {
            continue;
        }
        let copies = r.line.count.min(2);
        if !blocked(r) {
            let id = r.oracle.as_deref().unwrap_or("");
            bound |= stock.cand(id).map_or(0, |c| c.identity);
            slot[i].push(r.clone());
            continue;
        }
        for _ in 0..copies {
            let facts = r.oracle.as_deref().and_then(|id| stock.facts(id));
            let hit = facts.and_then(|f| pick(stock, f, 0, true, &used));
            match (hit, facts) {
                (Some(c), Some(f)) => {
                    used.insert(c.id.clone());
                    bound |= c.identity;
                    out.commander = true;
                    out.pairs.push(Pair {
                        blocked: key(r),
                        stand_in: c.id.clone(),
                        primary: type_name(f.primary),
                    });
                    slot[i].push(line_of(c, r.line.at, Section::Commander));
                }
                (_, f) => out.failures.push(format!(
                    "no stand-in: commander, identity {}",
                    f.map_or("unknown".to_owned(), |f| bits_text(f.identity))
                )),
            }
        }
    }
    // A list with no commander (a two-seat Limited run) has no identity to
    // keep inside: its stand-ins stay inside the colours its own cards have.
    if !lines.iter().any(|r| r.line.section == Section::Commander) {
        bound = lines
            .iter()
            .filter_map(|r| r.oracle.as_deref().and_then(|id| stock.facts(id)))
            .fold(0, |b, f| b | f.identity);
    }
    for (i, r) in lines.iter().enumerate() {
        if r.line.section == Section::Commander {
            continue;
        }
        if !blocked(r) {
            slot[i].push(r.clone());
            continue;
        }
        let facts = r.oracle.as_deref().and_then(|id| stock.facts(id));
        for _ in 0..r.line.count {
            match facts.and_then(|f| pick(stock, f, bound, false, &used).map(|c| (c, f))) {
                Some((c, f)) => {
                    used.insert(c.id.clone());
                    out.pairs.push(Pair {
                        blocked: key(r),
                        stand_in: c.id.clone(),
                        primary: type_name(f.primary),
                    });
                    slot[i].push(line_of(c, r.line.at, Section::Main));
                }
                None => out.failures.push(match facts {
                    Some(f) => format!(
                        "no stand-in: {}, identity {}",
                        type_name(f.primary),
                        bits_text(bound)
                    ),
                    None => "no stand-in: unknown card".to_owned(),
                }),
            }
        }
    }
    out.lines = slot.into_iter().flatten().collect();
    out
}
