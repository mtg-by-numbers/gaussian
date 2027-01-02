//! The libraries of a case ([docs/compliance.md](../../../../docs/compliance.md),
//! "Known results"): a library that is exactly what the case lists, and the
//! results a shuffle reads (CR 701.24a). A case that shuffles says the order
//! (`"shuffles": [{"seat": 0, "order": [3, 1, 2]}, ...]`, read in order, the
//! positions 1-based as in the scenario's `tape shuffle`), or that it reads no
//! order (`"shuffles": "unread"`: a fixed seed answers, and a fact of the order
//! is the case's own to refuse). A shuffle with no result is refused by name.

use super::{Res, Value, only_keys};
use crate::dsl::Scenario;
use crate::ledger::Pin;
use crate::run::{self, CoreEngine, Outcome};
use std::fmt::Write;

/// The seed that answers the shuffles of a case that reads no order.
pub(super) const UNREAD_SEED: u64 = 1;

/// Whether the case lists the whole library of `setup`'s seat (`"library_exact": true`), so no filler is added.
pub(super) fn exact(setup: &Value) -> Res<bool> {
    match setup.get("library_exact") {
        None => Ok(false),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err("`library_exact` is not true or false".into()),
    }
}

/// Whether the case's shuffles are the ones it does not read.
pub(super) fn unread(case: &Value) -> bool {
    matches!(case.get("shuffles"), Some(v) if v.str() == Some("unread"))
}

/// The engine a case runs on: with a seeded answer for shuffles only when the case reads no order.
pub(super) fn engine(case: &Value) -> CoreEngine {
    if unread(case) {
        CoreEngine::with_rng_fallback(UNREAD_SEED)
    } else {
        CoreEngine::new()
    }
}

/// The `tape shuffle` lines of the case's `shuffles`, for a game of `seats` seats.
pub(super) fn tape_lines(case: &Value, seats: u8, t: &mut String) -> Res<()> {
    let list = match case.get("shuffles") {
        None => return Ok(()),
        Some(_) if unread(case) => return Ok(()),
        Some(v) => v
            .arr()
            .ok_or("`shuffles` is neither a list nor \"unread\"")?,
    };
    for e in list {
        only_keys(e, &["seat", "order"], "a shuffle")?;
        let seat = e
            .get("seat")
            .and_then(Value::int)
            .filter(|n| (0..i64::from(seats)).contains(n))
            .ok_or_else(|| format!("a shuffle's `seat` is not a seat below {seats}"))?;
        write!(t, "tape shuffle p{}", seat + 1).unwrap();
        let order = e.get("order").and_then(Value::arr);
        for p in order.ok_or("a shuffle's `order` is not a list")? {
            let p = p.int().filter(|p| *p > 0);
            write!(
                t,
                " {}",
                p.ok_or("a shuffle's `order` holds a non-position")?
            )
            .unwrap();
        }
        t.push('\n');
    }
    Ok(())
}

/// The refusal for a run that stopped with `msg` (no `tape` line for a random result) when a shuffle with
/// no result in the case is the cause: the same steps run on with a seeded answer do not stop there.
pub(super) fn unshuffled(case: &Value, sc: &Scenario, msg: &str) -> Option<String> {
    if !msg.contains("no `tape ") || unread(case) {
        return None;
    }
    let mut seeded = CoreEngine::with_rng_fallback(UNREAD_SEED);
    let (outcome, _) = run::run_traced(sc, &Pin::parse("100.1\n"), &mut seeded);
    let again = matches!(&outcome, Outcome::Fail(ps) if ps.first().is_some_and(|p| p.msg == msg));
    (!again).then(|| {
        "a library effect shuffles and the case gives no result: say `shuffles` (the order of each, or \"unread\")".into()
    })
}
