//! Proof templates: one case for every card a template can read, not a sample.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md), "Proof templates".
//! `text` reads a card's typed text, `world` works out what the rules make of it, `cases`
//! writes the scenario, and [`crate::template::judge`] plays it. Nothing generated is tracked:
//! the repository holds the templates, how many cards each must still prove, and the known
//! differences.

pub mod board;
pub mod cases;
pub mod cost;
mod keyword;
mod offers;
pub mod shape;
pub mod shown;
mod standing;
pub mod text;
mod trigger;
mod used;
pub mod world;

use crate::ledger::Pin;
use crate::run::engine::Mutation;
use crate::run::{self, CoreEngine};
use crate::template::face::{Corpus, Face};
use crate::template::{Verdict, judge};
use board::Stock;
pub use cases::Shown;
use gx_front::json::Value;
use gx_front::lower::misread;
use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};

pub struct Proof {
    pub name: &'static str,
    pub make: fn(&Stock<'_>, usize, &Face) -> Made,
    pub wrong: &'static [Mutation],
}

const AB_WRONG: &[Mutation] = &[
    Mutation::ResolvingAbilityDoesNothing,
    Mutation::AmountsReadOneHigher,
    Mutation::OpponentsReadAsEveryone,
    Mutation::CountsReadOneHigher,
];

pub const PROOFS: &[Proof] = &[
    Proof {
        name: "proof-spell",
        make: shape::spell,
        wrong: &[
            Mutation::ResolvingSpellDoesNothing,
            Mutation::AmountsReadOneHigher,
            Mutation::OpponentsReadAsEveryone,
            Mutation::CountsReadOneHigher,
        ],
    },
    Proof {
        name: "proof-enters",
        make: shape::enters,
        wrong: AB_WRONG,
    },
    Proof {
        name: "proof-activated",
        make: used::activated,
        wrong: AB_WRONG,
    },
    Proof {
        name: "proof-mana",
        make: used::mana_maker,
        wrong: &[
            Mutation::ManaAbilityAtPriorityProducesNothing,
            Mutation::AmountsReadOneHigher,
        ],
    },
    Proof {
        name: "proof-triggers",
        make: trigger::triggers,
        wrong: AB_WRONG,
    },
    Proof {
        name: "proof-stands",
        make: standing::stands,
        wrong: &[
            Mutation::AmountsReadOneHigher,
            Mutation::OpponentsReadAsEveryone,
        ],
    },
    Proof {
        name: "proof-keywords",
        make: keyword::keywords,
        wrong: &[Mutation::KeywordsUnread],
    },
    Proof {
        name: "proof-offers",
        make: offers::offers,
        // No wrong engine of the list changes what is offered here: the boards' check is that
        // each fails with its ability switched off (tests/proof_shown/proof-offers.ids).
        wrong: &[],
    },
];

#[derive(Default)]
pub struct Made {
    pub cases: Vec<Shown>,
    pub skipped: Vec<&'static str>,
}

impl Made {
    fn add(&mut self, one: Result<Vec<Shown>, &'static str>) {
        match one {
            Ok(c) => self.cases.extend(c),
            Err(why) => self.skipped.push(why),
        }
    }
}

impl From<Result<Vec<Shown>, &'static str>> for Made {
    fn from(one: Result<Vec<Shown>, &'static str>) -> Made {
        let mut m = Made::default();
        m.add(one);
        m
    }
}

#[derive(Default)]
pub struct Played<'a> {
    pub cases: Vec<(&'a str, Shown)>,
    pub skipped: Vec<(&'a str, &'static str)>,
    /// For each skipped ability's card: the reason and the node the reader failed on, if any.
    pub nodes: Vec<(&'a str, &'static str, String)>,
}

impl Played<'_> {
    pub fn skips(&self) -> Vec<String> {
        let mut by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        self.skipped
            .iter()
            .for_each(|(id, why)| by.entry(why).or_default().push(id));
        by.into_iter()
            .map(|(why, ids)| format!("skipped, {why}: {}: {}", ids.len(), ids.join(" ")))
            .collect()
    }
}

pub fn cases<'a>(p: &Proof, corpus: &'a Corpus, stock: &Stock<'_>) -> Played<'a> {
    cases_slice(p, corpus, stock, (0, 1))
}

pub fn cases_slice<'a>(
    p: &Proof,
    corpus: &'a Corpus,
    stock: &Stock<'_>,
    (at, of): (usize, usize),
) -> Played<'a> {
    let (mut k, mut all) = (0, Vec::new());
    let mut nodes = Vec::new();
    for f in &corpus.faces {
        text::take_node();
        let made = made_for(p, stock, f);
        let node = text::take_node().unwrap_or_else(|| "?".into());
        nodes.extend(
            made.skipped
                .iter()
                .map(|why| (f.oracle_id.as_str(), *why, node.clone())),
        );
        if !made.cases.is_empty() && !made.cases.iter().any(whole) {
            let mut why: BTreeSet<&str> = BTreeSet::new();
            for c in &made.cases {
                why.extend(c.unclaimed.iter().copied());
                why.extend(c.one_sided.then_some("one-sided"));
                why.extend(c.blind.then_some("blind"));
            }
            let why = why.into_iter().collect::<Vec<_>>().join("+");
            nodes.push((f.oracle_id.as_str(), "only partial boards", why));
        }
        if !made.cases.is_empty() {
            if k % of == at {
                all.push((f.oracle_id.as_str(), made));
            }
            k += 1;
        } else if !made.skipped.is_empty() && at == 0 {
            all.push((f.oracle_id.as_str(), made));
        }
    }
    let ok = run::par_map(&all, run::threads(), |(id, _)| corpus.supported(id));
    let mut out = Played {
        nodes,
        ..Played::default()
    };
    for ((id, made), _) in all.into_iter().zip(ok).filter(|x| x.1) {
        out.cases.extend(made.cases.into_iter().map(|c| (id, c)));
        out.skipped
            .extend(made.skipped.into_iter().map(|w| (id, w)));
    }
    out
}

/// A board that claims a whole ability and looks from both sides of it.
fn whole(c: &Shown) -> bool {
    !c.blind && !c.one_sided && c.unclaimed.is_empty()
}

/// The template's cases for one card. The number that picks seats and targets comes from the
/// card's id, so a board stays as it is when cards are added; where its targets give no whole
/// board, the next ones are tried at the same seats.
fn made_for(p: &Proof, stock: &Stock<'_>, f: &Face) -> Made {
    const SEATS: usize = 12;
    const TARGETS: usize = 8;
    let hash = f.oracle_id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    let at = usize::try_from(hash % (SEATS * TARGETS) as u64).unwrap_or(0);
    let first = (p.make)(stock, at, f);
    if first.cases.is_empty() || first.cases.iter().any(whole) {
        return first;
    }
    (1..TARGETS)
        .map(|k| (p.make)(stock, at + k * SEATS, f))
        .find(|m| m.cases.iter().any(whole))
        .unwrap_or(first)
}

/// The cases of the supported cards `keep` names.
pub fn cases_of<'a>(
    p: &Proof,
    corpus: &'a Corpus,
    stock: &Stock<'_>,
    keep: impl Fn(&str) -> bool,
) -> Vec<(&'a str, Shown)> {
    let mut all = Vec::new();
    for f in corpus.faces.iter().filter(|f| keep(&f.oracle_id)) {
        let made = made_for(p, stock, f);
        if !made.cases.is_empty() {
            all.push((f.oracle_id.as_str(), made));
        }
    }
    let ok = run::par_map(&all, run::threads(), |(id, _)| corpus.supported(id));
    let some = all.into_iter().zip(ok).filter(|x| x.1);
    some.flat_map(|((id, made), _)| made.cases.into_iter().map(move |c| (id, c)))
        .collect()
}

type ShapeKey<'a> = (&'a str, &'a str);

fn walk_shapes<'a>(v: &'a Value, visit: &mut impl FnMut(ShapeKey<'a>) -> bool) -> bool {
    const TAGS: &str = "kind event point duration behavior color destination";
    const LIMS: &str = "once_each_turn sorcery once";
    match v {
        Value::Obj(kv) => {
            (kv.len() == 1
                && !matches!(kv[0].0.as_str(), "args" | "value")
                && visit(("", &kv[0].0)))
                || kv.iter().any(|(k, x)| {
                    TAGS.split(' ').any(|t| t == k) && x.str().is_some_and(|s| visit((k, s)))
                        || LIMS.split(' ').any(|t| t == k)
                            && *x == Value::Bool(true)
                            && visit(("limit", k))
                        || walk_shapes(x, visit)
                })
        }
        Value::Arr(xs) => xs.iter().any(|x| walk_shapes(x, visit)),
        _ => false,
    }
}

fn ab_parts<'a>(f: &'a Face, mask: u64) -> BTreeSet<ShapeKey<'a>> {
    let mut out = BTreeSet::new();
    for (idx, a) in f.abilities.iter().enumerate() {
        if mask & shape::bit(idx) != 0 {
            out.insert(("ab", a.kind.as_str()));
            walk_shapes(&a.value, &mut |k| {
                out.insert(k);
                false
            });
        }
    }
    out
}

/// At most `per_part` compiled cards per atomic ability part for `p` (for fast PR runs).
pub fn sample<'a>(
    p: &Proof,
    corpus: &'a Corpus,
    stock: &Stock<'_>,
    per_part: usize,
) -> Vec<(&'a str, Shown)> {
    let (mut seen, mut miss, mut out) = (BTreeMap::new(), BTreeMap::new(), Vec::new());
    for f in &corpus.faces {
        let want = |k: ShapeKey<'a>| {
            seen.get(&k).copied().unwrap_or(0) < per_part && miss.get(&k).copied().unwrap_or(0) < 32
        };
        let hit: Vec<_> = ab_parts(f, u64::MAX)
            .into_iter()
            .filter(|&k| want(k))
            .collect();
        if hit.is_empty() {
            continue;
        }
        let made = made_for(p, stock, f);
        let mask = made.cases.iter().fold(0u64, |m, c| m | c.abilities);
        let parts = ab_parts(f, mask);
        if mask == 0 || !parts.iter().any(|&k| want(k)) || !corpus.supported(&f.oracle_id) {
            if !made.cases.is_empty() || !made.skipped.is_empty() {
                hit.into_iter()
                    .for_each(|k| *miss.entry(k).or_insert(0) += 1);
            }
            continue;
        }
        parts
            .into_iter()
            .for_each(|k| *seen.entry(k).or_insert(0) += 1);
        let id = f.oracle_id.as_str();
        out.extend(made.cases.into_iter().map(|c| (id, c)));
    }
    out
}

/// Cards that passed without being blind, and cards that passed only blindly.
pub fn proved<'a>(cases: &[(&'a str, Shown)], ends: &[Verdict]) -> [BTreeSet<&'a str>; 2] {
    let failed: BTreeSet<_> = cases
        .iter()
        .zip(ends)
        .filter(|x| *x.1 != Verdict::Pass)
        .map(|x| x.0.0)
        .collect();
    let blind: BTreeSet<_> = cases.iter().filter(|c| c.1.blind).map(|c| c.0).collect();
    let passed: BTreeSet<_> = cases
        .iter()
        .map(|c| c.0)
        .filter(|c| !failed.contains(c))
        .collect();
    [&passed - &blind, &passed & &blind]
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub some: usize,
    pub every: usize,
    pub every_one_sided: usize,
    pub unclaimed: BTreeMap<&'static str, usize>,
}

pub type Run<'a> = (&'a [(&'a str, Shown)], &'a [Verdict]);

pub fn counts(corpus: &Corpus, runs: &[Run<'_>]) -> Counts {
    let mut by: BTreeMap<&str, ([u64; 4], BTreeSet<&'static str>)> = BTreeMap::new();
    for (cases, ends) in runs {
        for ((id, s), v) in cases.iter().zip(*ends) {
            let (m, words) = by.entry(id).or_default();
            m[0] |= s.abilities;
            if *v != Verdict::Pass || s.blind {
                m[1] |= s.abilities;
                continue;
            }
            let mask = |b| if b { s.abilities } else { 0 };
            m[2] |= mask(s.one_sided);
            m[3] |= mask(!s.unclaimed.is_empty());
            words.extend(s.unclaimed.iter().copied());
        }
    }
    let mut out = Counts::default();
    for f in &corpus.faces {
        let Some((m, words)) = by.get(f.oracle_id.as_str()) else {
            continue;
        };
        let good = m[0] & !m[1];
        if good == 0 {
            continue;
        }
        out.some += 1;
        words
            .iter()
            .for_each(|&w| *out.unclaimed.entry(w).or_insert(0) += 1);
        let (full, n) = (good & !m[3], f.abilities.len());
        if n > 0 && n <= 64 && full == (u64::MAX >> (64 - n)) {
            *(if m[2] & full != 0 {
                &mut out.every_one_sided
            } else {
                &mut out.every
            }) += 1;
        }
    }
    out
}

fn judge_one(s: &Shown, pin: &Pin, wrong: Mutation) -> Verdict {
    let run = |c| judge(c, pin, &mut CoreEngine::mutant(wrong));
    let mut v = run(&s.case);
    if v != Verdict::Pass && s.also.iter().any(|a| run(a) == Verdict::Pass) {
        v = Verdict::Pass;
    }
    match (&v, wrong, &s.extra) {
        (Verdict::Pass, Mutation::None, Some(e)) => run(e),
        _ => v,
    }
}

pub fn judge_all<'a, C>(cases: &[C], pin: &Pin, wrong: Mutation) -> Vec<Verdict>
where
    C: Borrow<(&'a str, Shown)> + Sync,
{
    run::par_map(cases, run::threads(), |c| {
        judge_one(&c.borrow().1, pin, wrong)
    })
}

pub struct Caught {
    pub wrong: Mutation,
    pub must: usize,
    pub unseen: Vec<String>,
}

pub fn caught(p: &Proof, cases: &[(&str, Shown)], pin: &Pin, step: usize) -> Vec<Caught> {
    p.wrong
        .iter()
        .map(|&wrong| {
            let which = misread::WRONG
                .iter()
                .position(|w| wrong.compile_toggle() == Some(w));
            let hit: Vec<_> = cases
                .iter()
                .filter(|(_, s)| which.is_none_or(|k| s.tells[k]))
                .step_by(step)
                .collect();
            let ends = judge_all(&hit, pin, wrong);
            let unseen = hit
                .iter()
                .zip(&ends)
                .filter(|x| *x.1 == Verdict::Pass)
                .map(|(c, _)| c.1.case.name.clone())
                .collect();
            Caught {
                wrong,
                must: hit.len(),
                unseen,
            }
        })
        .collect()
}
