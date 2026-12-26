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
pub mod shape;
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
        let mut made = Made::default();
        made.add(one);
        made
    }
}

#[derive(Default)]
pub struct Played<'a> {
    pub cases: Vec<(&'a str, Shown)>,
    pub skipped: Vec<(&'a str, &'static str)>,
}

impl Played<'_> {
    pub fn skips(&self) -> Vec<String> {
        let mut by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (id, why) in &self.skipped {
            by.entry(why).or_default().push(id);
        }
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
    let (mut n, mut k, mut all) = (0, 0, Vec::new());
    for f in &corpus.faces {
        let made = (p.make)(stock, n, f);
        n += made.cases.len();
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
    let mut out = Played::default();
    for ((id, made), _) in all.into_iter().zip(ok).filter(|x| x.1) {
        out.cases.extend(made.cases.into_iter().map(|c| (id, c)));
        out.skipped
            .extend(made.skipped.into_iter().map(|w| (id, w)));
    }
    out
}

type ShapeKey<'a> = (&'a str, &'a str);

fn walk_shapes<'a>(v: &'a Value, visit: &mut impl FnMut(ShapeKey<'a>) -> bool) -> bool {
    const TAGS: &str = "kind event point duration behavior color destination";
    match v {
        Value::Obj(kv) => {
            (kv.len() == 1
                && !matches!(kv[0].0.as_str(), "args" | "value")
                && visit(("", &kv[0].0)))
                || kv.iter().any(|(k, x)| {
                    TAGS.split(' ').any(|t| t == k) && x.str().is_some_and(|s| visit((k, s)))
                        || walk_shapes(x, visit)
                })
        }
        Value::Arr(xs) => xs.iter().any(|x| walk_shapes(x, visit)),
        _ => false,
    }
}

/// At most `per_part` compiled cards per atomic ability part for `p` (for fast PR runs).
pub fn sample<'a>(
    p: &Proof,
    corpus: &'a Corpus,
    stock: &Stock<'_>,
    per_part: usize,
) -> Vec<(&'a str, Shown)> {
    let (mut n, mut seen, mut out) = (0, BTreeMap::<ShapeKey<'a>, usize>::new(), Vec::new());
    for f in &corpus.faces {
        let want = |k: ShapeKey<'a>| seen.get(&k).copied().unwrap_or(0) < per_part;
        let maybe = f
            .abilities
            .iter()
            .any(|a| want(("ab", &a.kind)) || walk_shapes(&a.value, &mut |k| want(k)));
        if !maybe {
            continue;
        }
        let made = (p.make)(stock, n, f);
        n += made.cases.len();
        let mask = made.cases.iter().fold(0u64, |m, c| m | c.abilities);
        if mask == 0 {
            continue;
        }
        let mut parts = BTreeSet::new();
        for (idx, a) in f.abilities.iter().enumerate() {
            if idx < 64 && mask & (1u64 << idx) != 0 {
                parts.insert(("ab", a.kind.as_str()));
                walk_shapes(&a.value, &mut |k| {
                    parts.insert(k);
                    false
                });
            }
        }
        if !parts.iter().any(|&k| want(k)) || !corpus.supported(&f.oracle_id) {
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
    let failed: BTreeSet<&str> = cases
        .iter()
        .zip(ends)
        .filter(|(_, v)| **v != Verdict::Pass)
        .map(|(c, _)| c.0)
        .collect();
    let blind: BTreeSet<&str> = cases.iter().filter(|c| c.1.blind).map(|c| c.0).collect();
    let passed: BTreeSet<&str> = cases
        .iter()
        .map(|c| c.0)
        .filter(|c| !failed.contains(c))
        .collect();
    [&passed - &blind, &passed & &blind]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub some: usize,
    pub every: usize,
    pub every_one_sided: usize,
}

pub type Run<'a> = (&'a [(&'a str, Shown)], &'a [Verdict]);

pub fn counts(corpus: &Corpus, runs: &[Run<'_>]) -> Counts {
    let mut by: BTreeMap<&str, (u64, u64, u64)> = BTreeMap::new();
    for (cases, ends) in runs {
        for ((id, s), v) in cases.iter().zip(*ends) {
            let e = by.entry(id).or_default();
            e.0 |= s.abilities;
            if *v != Verdict::Pass || s.blind {
                e.1 |= s.abilities;
            } else if s.one_sided {
                e.2 |= s.abilities;
            }
        }
    }
    let mut out = Counts::default();
    for f in &corpus.faces {
        let Some(&(seen, bad, one)) = by.get(f.oracle_id.as_str()) else {
            continue;
        };
        let good = seen & !bad;
        if good == 0 {
            continue;
        }
        out.some += 1;
        let n = f.abilities.len();
        if n > 0 && n <= 64 && good == (u64::MAX >> (64 - n)) {
            *(if one & good != 0 {
                &mut out.every_one_sided
            } else {
                &mut out.every
            }) += 1;
        }
    }
    out
}

fn judge_one(s: &Shown, pin: &Pin, wrong: Mutation) -> Verdict {
    let v = judge(&s.case, pin, &mut CoreEngine::mutant(wrong));
    if v != Verdict::Pass
        && s.also
            .iter()
            .any(|a| judge(a, pin, &mut CoreEngine::mutant(wrong)) == Verdict::Pass)
    {
        return Verdict::Pass;
    }
    v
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
