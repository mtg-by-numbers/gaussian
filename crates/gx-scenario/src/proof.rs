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
use gx_front::lower::misread;
use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};

/// A proof template: its name, the case it makes of a face, and the wrong engines it must fail
/// under.
pub struct Proof {
    pub name: &'static str,
    pub make: fn(&Stock<'_>, usize, &Face) -> Made,
    pub wrong: &'static [Mutation],
}

/// The proof templates, in the order `gx-template --proof` runs them.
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
        wrong: &[
            Mutation::ResolvingAbilityDoesNothing,
            Mutation::AmountsReadOneHigher,
            Mutation::OpponentsReadAsEveryone,
            Mutation::CountsReadOneHigher,
        ],
    },
    Proof {
        name: "proof-activated",
        make: used::activated,
        wrong: &[
            Mutation::ResolvingAbilityDoesNothing,
            Mutation::AmountsReadOneHigher,
            Mutation::OpponentsReadAsEveryone,
            Mutation::CountsReadOneHigher,
        ],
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
        wrong: &[
            Mutation::ResolvingAbilityDoesNothing,
            Mutation::AmountsReadOneHigher,
            Mutation::OpponentsReadAsEveryone,
            Mutation::CountsReadOneHigher,
        ],
    },
    Proof {
        name: "proof-stands",
        make: standing::stands,
        wrong: &[
            Mutation::AmountsReadOneHigher,
            Mutation::OpponentsReadAsEveryone,
            Mutation::CountsReadOneHigher,
        ],
    },
    Proof {
        name: "proof-keywords",
        make: keyword::keywords,
        wrong: &[Mutation::KeywordsUnread],
    },
];

/// What a template makes of one card: its cases, and why an ability it is about has none. Both are
/// empty for a card of another kind.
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

/// The cases of a template over the release, each with its card's Oracle id, and the cards of its
/// kind that compile and have none, with the reason.
pub struct Played<'a> {
    pub cases: Vec<(&'a str, Shown)>,
    pub skipped: Vec<(&'a str, &'static str)>,
}

impl Played<'_> {
    /// The skipped cards by reason, for a log: how many, and which.
    pub fn skips(&self) -> Vec<String> {
        let mut by: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (id, why) in &self.skipped {
            by.entry(why).or_default().push(id);
        }
        let line = |(why, ids): (&str, Vec<&str>)| {
            format!("skipped, {why}: {}: {}", ids.len(), ids.join(" "))
        };
        by.into_iter().map(line).collect()
    }
}

/// Every case of `p` for the cards of `corpus` that compile.
pub fn cases<'a>(p: &Proof, corpus: &'a Corpus, stock: &Stock<'_>) -> Played<'a> {
    let mut n = 0;
    let mut all = Vec::new();
    for f in &corpus.faces {
        let made = (p.make)(stock, n, f);
        n += made.cases.len();
        if !made.cases.is_empty() || !made.skipped.is_empty() {
            all.push((f.oracle_id.as_str(), made));
        }
    }
    let ok = run::par_map(&all, run::threads(), |(id, _)| corpus.supported(id));
    let mut out = Played {
        cases: Vec::new(),
        skipped: Vec::new(),
    };
    for ((id, made), _) in all.into_iter().zip(ok).filter(|x| x.1) {
        out.cases.extend(made.cases.into_iter().map(|c| (id, c)));
        out.skipped
            .extend(made.skipped.into_iter().map(|w| (id, w)));
    }
    out
}

/// The cards that count as proved when their cases ended so: every case passed and none is blind.
/// The second list is the cards that passed and do not count, for a wrong number or a wrong player
/// in their text would pass too.
pub fn proved<'a>(cases: &[(&'a str, Shown)], ends: &[Verdict]) -> [BTreeSet<&'a str>; 2] {
    let all = || cases.iter().zip(ends);
    let bad = |(_, v): &(_, &Verdict)| **v != Verdict::Pass;
    let failed: BTreeSet<&str> = all().filter(bad).map(|(c, _)| c.0).collect();
    let blind: BTreeSet<&str> = cases.iter().filter(|c| c.1.blind).map(|c| c.0).collect();
    let passed: BTreeSet<&str> = cases
        .iter()
        .map(|c| c.0)
        .filter(|c| !failed.contains(c))
        .collect();
    [&passed - &blind, &passed & &blind]
}

/// Judges the cases side by side, each on a fresh engine with `wrong` on, in case order.
pub fn judge_all<'a, C>(cases: &[C], pin: &Pin, wrong: Mutation) -> Vec<Verdict>
where
    C: Borrow<(&'a str, Shown)> + Sync,
{
    run::par_map(cases, run::threads(), |c| {
        judge(&c.borrow().1.case, pin, &mut CoreEngine::mutant(wrong))
    })
}

/// What one wrong engine or wrong lowering does to a template's cases.
pub struct Caught {
    pub wrong: Mutation,
    /// How many of the played cases must show it: every one for a wrong engine; for a wrong reading of the text,
    /// those whose stated facts it would change, by the model.
    pub must: usize,
    /// The cases that must and still pass.
    pub unseen: Vec<String>,
}

/// Plays the cases under each wrong engine and wrong lowering of `p`: of those that must show it,
/// one in `step`.
pub fn caught(p: &Proof, cases: &[(&str, Shown)], pin: &Pin, step: usize) -> Vec<Caught> {
    let one = |&wrong: &Mutation| {
        let which = (misread::WRONG.iter()).position(|w| wrong.compile_toggle() == Some(w));
        let must = cases
            .iter()
            .filter(|(_, s)| which.is_none_or(|k| s.tells[k]));
        let hit: Vec<_> = must.step_by(step).collect();
        let ends = judge_all(&hit, pin, wrong);
        let pass = hit.iter().zip(&ends).filter(|x| *x.1 == Verdict::Pass);
        Caught {
            wrong,
            must: hit.len(),
            unseen: pass.map(|(c, _)| c.1.case.name.clone()).collect(),
        }
    };
    p.wrong.iter().map(one).collect()
}

thread_local! { static WHY: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; } // WHY
pub(crate) fn why(s: &str) { WHY.with(|w| { if w.borrow().is_empty() { *w.borrow_mut() = s.into(); } }) } // WHY
pub(crate) fn why_take() -> String { WHY.with(|w| std::mem::take(&mut *w.borrow_mut())) } // WHY
