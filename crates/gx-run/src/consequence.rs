//! `gx-run::consequence`: a check inside random games for a question whose
//! every answer gives the same position (issue #4476, part 2).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-run`).
//!
//! Report only, a list for a person to read, never a failure: "go on to the
//! next decision" may hide a later effect. At a sampled decision with two or
//! more options, a copy of the game ([`Live::fork`]) takes each answer; when
//! every copy ends at the same position, the question is reported, counted by
//! its kind of frame and card.
//!
//! "Equal" is the state blob's hash: it is canonical (a rank, not a timestamp,
//! orders the rows), so two equal shields, one spent each way, compare equal.
//! The next decision's kind, topic and option count must match too.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use gx_blob::StoreCodec;
use gx_core::control::{Decision, DecisionKind, frame_at};
use gx_policy::Policies;

use crate::faults::describe;
use crate::pair::arm;
use crate::pair::game::{Live, St, Tables};
use crate::pair::record::state_hash;

/// A kind of question that stays by rule although no answer changes the
/// position now, with its reason.
pub struct Allowed {
    /// The name printed in the report.
    pub name: &'static str,
    /// Whether a posed decision is of this kind.
    pub is: fn(&Decision) -> bool,
    /// Why the question stays.
    pub reason: &'static str,
}

/// The allowed kinds. Each needs its reason; add one only with a rule that keeps the question.
pub const ALLOWED: &[Allowed] = &[Allowed {
    name: "trigger-order",
    is: |d| d.kind == DecisionKind::TriggerOrder,
    reason: "the controller orders its triggers (CR 603.3b); the order shows on the stack later",
}];

/// Where a question comes from: its decision kind, topic, posing frame's kind and the card of
/// its first option (a cast, activation or land play), if any.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    /// The decision's kind and topic, as text.
    pub ask: String,
    /// The posing frame's kind.
    pub frame: String,
    /// The first option's card, or empty.
    pub card: String,
}

/// One question found without consequence: where, and what replays it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quiet {
    /// Its kind of question.
    pub key: Key,
    /// The allowed kind that keeps it, if any.
    pub allowed: Option<&'static str>,
    /// The game seed.
    pub seed: u64,
    /// Decisions answered before it.
    pub decision: u64,
    /// The number of options, all tried.
    pub options: usize,
}

/// How one game's sampling went.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Sampled {
    /// Decisions answered.
    pub decisions: u64,
    /// Decisions with two or more options whose answers were all tried.
    pub probed: u64,
    /// The questions whose every answer gave the same position.
    pub quiet: Vec<Quiet>,
}

/// The position after an answer: the state hash, and what is asked next.
fn after(t: &Tables, at: &Live, i: u16, buf: &mut [u8]) -> Option<(u64, String)> {
    let mut copy = at.fork();
    copy.apply(t, i).ok()?;
    let h = state_hash(&copy.g, buf);
    let next = if copy.over {
        "over".to_owned()
    } else {
        format!(
            "{:?} {:?} {}",
            copy.dec.kind, copy.dec.topic, copy.dec.count
        )
    };
    (h != 0).then_some((h, next))
}

fn key_of(live: &Live, first: Option<u32>) -> Key {
    let d = live.dec;
    let used = live.g.control.used;
    let frame =
        frame_at(&live.g.frames, used, d.frame).map_or("?".to_owned(), |f| format!("{:?}", f.kind));
    let card = first
        .map(|c| describe(live, c))
        .and_then(|s| s.split_once(" card=").map(|(_, c)| c.to_owned()))
        .unwrap_or_default();
    Key {
        ask: format!("{:?} {:?}", d.kind, d.topic),
        frame,
        card,
    }
}

/// Plays `seed`'s game with random seats, and at every `every`-th decision with two or more
/// options tries up to `width` answers on copies. `remap` turns the answer tried into the one
/// applied: the real check passes the identity, a test's mutant ignores the answer.
pub fn sample(
    t: &Tables,
    seed: u64,
    cap: u64,
    every: u64,
    width: usize,
    remap: &dyn Fn(&Decision, u16) -> u16,
) -> Result<Sampled, String> {
    let mut arms = arm::table(
        &Policies::builtin(),
        "random",
        "random",
        0,
        &t.book,
        &t.facts,
    )?;
    let mut live = Live::begin(t, seed)?;
    for (s, a) in arms.iter_mut().enumerate() {
        a.reset(live.seed, s as u8);
    }
    let mut out = Sampled::default();
    let mut buf = vec![0u8; St::MAX_BYTES];
    while live.decisions < cap {
        let codes = live.codes(t);
        if codes.is_empty() {
            break;
        }
        if codes.len() >= 2 && live.decisions % every.max(1) == 0 {
            out.probed += 1;
            let dec = live.dec;
            let tried: Vec<_> = (0..codes.len().min(width))
                .map(|i| after(t, &live, remap(&dec, i as u16), &mut buf))
                .collect();
            if tried.iter().all(|p| p.is_some() && *p == tried[0]) {
                out.quiet.push(Quiet {
                    key: key_of(&live, codes.first().copied()),
                    allowed: ALLOWED.iter().find(|a| (a.is)(&dec)).map(|a| a.name),
                    seed,
                    decision: live.decisions,
                    options: tried.len(),
                });
            }
        }
        let seat = usize::from(live.dec.answerer);
        let i = live.ask(t, live.seed, &mut *arms[seat], &codes);
        match live.apply(t, i) {
            Ok(true) => {}
            _ => break,
        }
    }
    out.decisions = live.decisions;
    Ok(out)
}

/// The report: allowed kinds with their reasons, then each other question by count, most first,
/// with the first seed and decision that replay it.
pub fn report(runs: &[Sampled]) -> String {
    let mut by: BTreeMap<(Option<&str>, &Key), (usize, &Quiet)> = BTreeMap::new();
    for q in runs.iter().flat_map(|r| &r.quiet) {
        by.entry((q.allowed, &q.key)).or_insert((0, q)).0 += 1;
    }
    let mut rows: Vec<_> = by.into_iter().collect();
    rows.sort_by_key(|((allowed, key), (n, _))| {
        (allowed.is_some(), std::cmp::Reverse(*n), (*key).clone())
    });
    let mut out = String::new();
    for ((allowed, key), (n, first)) in rows {
        let _ = write!(
            out,
            "quiet n={n} {} frame={} card={} first seed={} decision={}",
            key.ask,
            key.frame,
            if key.card.is_empty() { "-" } else { &key.card },
            first.seed,
            first.decision
        );
        match allowed.and_then(|a| ALLOWED.iter().find(|x| x.name == a)) {
            Some(a) => {
                let _ = writeln!(out, " allowed={} ({})", a.name, a.reason);
            }
            None => out.push('\n'),
        }
    }
    let _ = writeln!(
        out,
        "consequence: {} games, {} decisions, {} probed, {} quiet ({} not allowed)",
        runs.len(),
        runs.iter().map(|r| r.decisions).sum::<u64>(),
        runs.iter().map(|r| r.probed).sum::<u64>(),
        runs.iter().map(|r| r.quiet.len()).sum::<usize>(),
        runs.iter()
            .flat_map(|r| &r.quiet)
            .filter(|q| q.allowed.is_none())
            .count()
    );
    out
}
