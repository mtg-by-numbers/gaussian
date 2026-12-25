//! `payment::search` against a slow search that tries everything, on dealt tables (CR 601.2g, 601.2h,
//! 605.3a, 118.3).
//!
//! The slow search ([`slow`]) knows neither kinds of mana, nor objects that are alike, nor bounds: it
//! taps plain sources one by one, uses every row with every pick, pays every fee with every unit and
//! chooses every type, and keeps each position it meets. The two must say the same. Every plan is
//! played step by step on the working state ([`replay`]) and has to end paid.
//!
//! `GX_PAY_TABLES=N` deals N tables, `GX_PAY_SEED=S` begins at table S.

gx_alloc::install!();

use gx_core::payment::search::{Answer, Plan, Why, search};

#[path = "payment_search/deal.rs"]
mod deal;
#[path = "payment_search/replay.rs"]
mod replay;
#[path = "payment_search/slow.rs"]
mod slow;

use deal::Table;
use slow::Slow;

/// A number from the environment.
fn number(name: &str, or: u64) -> u64 {
    let v = std::env::var(name).ok();
    v.and_then(|v| v.parse().ok()).unwrap_or(or)
}

/// What is wrong with the answer for `t` in the light of `truth`, if anything.
fn wrong(t: &Table, truth: Option<Slow>) -> Option<String> {
    let play = t.play();
    let ask = t.ask(&play);
    let mut plan = Plan::EMPTY;
    let told = search(&ask, Some(&mut plan));
    let bare = search(&ask, None);
    if bare.answer != told.answer {
        return Some(format!("{told:?} with a plan, {bare:?} without"));
    }
    match (truth, told.answer) {
        // A plan that can be played is a yes, whatever the slow search could settle.
        (Some(Slow::Paid) | None, Answer::Yes) => replay::replay(&ask, &plan)
            .err()
            .map(|e| format!("the plan fails: {e}\n{plan:?}")),
        (Some(Slow::Not), Answer::No) | (Some(Slow::Open), Answer::Limit(Why::Open)) => None,
        (None, _) => None,
        (truth, told) => Some(format!("slow {truth:?}, fast {told:?}")),
    }
}

/// What trying everything says of `t`.
fn truth(t: &Table) -> Option<Slow> {
    slow::answer(&t.ask(&t.play()), number("GX_PAY_MOST", 10_000) as usize)
}

#[test]
fn it_says_what_trying_everything_says() {
    let (first, n) = (number("GX_PAY_SEED", 0), number("GX_PAY_TABLES", 4_000));
    // Paid, not, open, not settled by the slow search, limits of the fast one among those.
    let mut seen = [0u32; 5];
    let (mut searched, mut most) = (0u32, 0);
    for seed in first..first + n {
        let t = Table::deal(seed);
        let said = truth(&t);
        if let Some(e) = wrong(&t, said) {
            let bad = |t: &Table| truth(t).is_some_and(|s| wrong(t, Some(s)).is_some());
            let t = if bad(&t) { t.least(bad) } else { t };
            panic!("table {seed}: {e}\nleast: {:?}\n{t}", wrong(&t, truth(&t)));
        }
        let told = search(&t.ask(&t.play()), None);
        seen[said.map_or(3, |s| s as usize)] += 1;
        seen[4] += u32::from(said.is_none() && matches!(told.answer, Answer::Limit(_)));
        searched += u32::from(told.positions != 0);
        most = most.max(told.positions);
    }
    let [yes, no, open, lost, limit] = seen;
    println!(
        "{n} tables: {yes} paid, {no} not, {open} with a step out of the records, {lost} not settled \
         by the slow search ({limit} by neither); {searched} searched, at most {most} positions"
    );
    let n = n as u32;
    assert!(yes > n / 5 && no > n / 5 && searched > n / 5 && lost < n / 10);
}
