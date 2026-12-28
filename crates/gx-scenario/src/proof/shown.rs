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

/// The board without the action refused at line `at` and the steps that belong to it: the actions
/// before it, then the state the last listing expects. The questions that listing and the ones
/// between ask are the refused action's, so none of them is kept. `None` with no listing left.
fn skipped(c: &Case, at: usize) -> Option<Case> {
    let lines: Vec<&str> = c.text.lines().collect();
    let last = lines.iter().rposition(|l| l.trim() == "[expect]")?;
    let mut keep = lines.get(..at.checked_sub(1)?)?.to_vec();
    while keep
        .last()
        .is_some_and(|l| l.trim().is_empty() || l.trim() == "[actions]")
    {
        keep.pop();
    }
    keep.extend(lines.get(last..)?.iter().filter(|l| {
        !matches!(
            l.split_whitespace().next(),
            Some("decision" | "offered" | "not-offered")
        )
    }));
    let mut c = c.clone();
    c.text = keep.join("\n") + "\n";
    Some(c)
}

/// Whether the board shows ability `k`: without it an expectation fails. Where the board's own
/// action is refused without it, the refusal is no proof: the board is played on without that
/// action, an expectation must fail then, and the board must also fail with `nothing`, the engine
/// whose effect does nothing, so that what fails is more than the price.
fn shows(s: &Shown, pin: &Pin, id: &str, k: usize, nothing: Option<Mutation>) -> bool {
    match without(id, k, || judge_one(s, pin, Mutation::None)) {
        Verdict::Finding(_) => true,
        Verdict::Misfit(why) => {
            let line = why
                .strip_prefix("refused: line ")
                .and_then(|r| r.split(':').next()?.parse().ok());
            let Some((board, wrong)) = line.and_then(|n| skipped(&s.case, n)).zip(nothing) else {
                return false;
            };
            let on = without(id, k, || {
                judge(&board, pin, &mut CoreEngine::mutant(Mutation::None))
            });
            matches!(on, Verdict::Finding(_)) && judge_one(s, pin, wrong) != Verdict::Pass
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
    nothing: Option<Mutation>,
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
        let mut left = want(id);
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
                if shows(&s, pin, id, k, nothing) {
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
