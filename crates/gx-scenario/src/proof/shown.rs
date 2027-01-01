//! Which of a card's abilities a template board shows: the board passes, and fails an expectation
//! when that ability is taken out of the card's program.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Shown, judge_one};
use crate::ledger::Pin;
use crate::run::CoreEngine;
use crate::run::engine::{Mutation, without};
use crate::run::{self};
use crate::template::{Case, Verdict, judge};
use std::collections::BTreeMap;

/// A board without its keyword listings: they read the card back and play nothing.
fn played(c: &Case) -> Case {
    let mut c = c.clone();
    c.text = c
        .text
        .split_inclusive('\n')
        .filter(|l| {
            !matches!(
                l.split_whitespace().next(),
                Some("has-keyword" | "not-keyword")
            )
        })
        .collect();
    c
}

/// The board without the tokens it waits for: with the ability that makes them out, a board that
/// still names them cannot be set up, though what it counts can still be wrong.
fn unawaited(c: &Case) -> Case {
    let mut c = c.clone();
    let named: Vec<&str> = c
        .text
        .lines()
        .filter_map(|l| l.strip_prefix("await ")?.split_whitespace().next())
        .collect();
    let keep: Vec<&str> = c
        .text
        .lines()
        .filter(|l| !l.split_whitespace().any(|w| named.contains(&w)))
        .collect();
    c.text = keep.join("\n") + "\n";
    c
}

/// Whether the board shows ability `k`: with the ability doing nothing ([`without`]) an
/// expectation fails. An action the engine refuses, or a board that cannot be set up, shows
/// nothing by itself; where the set-up waits for tokens nothing makes any more, the passing board
/// is played without them, and an expectation must fail then.
fn shows(s: &Shown, pin: &Pin, (id, k, printed): (&str, usize, &[String])) -> bool {
    let play = |c: &Case| judge(c, pin, &mut CoreEngine::mutant(Mutation::None));
    match without(id, k, printed, || judge_one(s, pin, Mutation::None)) {
        Verdict::Finding(_) => true,
        Verdict::Misfit(why) if why.contains("no token face") => {
            let mut boards = std::iter::once(&s.case).chain(&s.also);
            boards.find(|c| play(c) == Verdict::Pass).is_some_and(|c| {
                let on = unawaited(c);
                matches!(without(id, k, printed, || play(&on)), Verdict::Finding(_))
            })
        }
        _ => false,
    }
}

/// Every card with a passing board that claims a whole ability, with a mask: bit `k` is set when
/// such a board also fails an expectation without ability `k`. Only the bits of `want` are tried;
/// the mask can be empty.
pub fn shown(
    cases: &[(&str, Shown)],
    pin: &Pin,
    printed: impl Fn(&str) -> Vec<String> + Sync,
    want: impl Fn(&str) -> u64 + Sync,
) -> BTreeMap<String, u64> {
    let mut cards: BTreeMap<&str, Vec<&Shown>> = BTreeMap::new();
    for (id, s) in cases {
        if !s.blind && !s.one_sided && s.unclaimed.is_empty() {
            cards.entry(id).or_default().push(s);
        }
    }
    let cards: Vec<_> = cards.into_iter().collect();
    let masks = run::par_map(&cards, run::threads(), |(id, all)| {
        let (mut left, printed) = (want(id), printed(id));
        let mut got = None;
        for s in all {
            if got.is_some() && left & s.abilities == 0 {
                continue;
            }
            let s = Shown {
                case: played(&s.case),
                also: s.also.iter().map(played).collect(),
                extra: s.extra.as_ref().map(played),
                ..(*s).clone()
            };
            if judge_one(&s, pin, Mutation::None) != Verdict::Pass {
                continue;
            }
            let got = got.get_or_insert(0u64);
            for k in 0..64 {
                if left & s.abilities & (1 << k) == 0 {
                    continue;
                }
                if shows(&s, pin, (id, k, &printed)) {
                    *got |= 1 << k;
                    left &= !(1 << k);
                }
            }
        }
        got
    });
    let ids = cards.iter().map(|(id, _)| (*id).to_string());
    ids.zip(masks)
        .filter_map(|(id, m)| m.map(|m| (id, m)))
        .collect()
}
