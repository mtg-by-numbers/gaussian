//! `offers --answers`: every listed answer applies, at every decision and for every topic
//! (invariants `R-OFF-1` and `R-OFF-5` of [00-invariants.md](../../../../docs/hld/00-invariants.md),
//! "Position-copy checks"; CR 601.2, 602.2, 608.2, 506 to 510, 103.5, 616.1; 04 "apply"). The
//! search of `mod.rs` takes casts and activations at priority and stops at the first way that
//! completes; this takes every entry of every list the played game poses (priority, a mana
//! window, a target, a mode or X, a cost's objects, attackers, blockers, a damage split, a
//! trigger order, a replacement choice, a mulligan, a pick list), each on a copy:
//!
//! - `ERROR`: the engine answers a listed entry with an error (`STALL` for a capacity stall);
//!   the line says what of the store the error left changed (`R-ZON-2`: a refused answer
//!   writes nothing);
//! - `HALT`: the answer ends at a frame with no handler;
//! - `NOOP`: the answer leaves the store and the question as they were, a cycle of one answer;
//! - `LIST`: the copy lists other entries than the game's `Scratch` holds for the decision;
//! - `TAG`, `WRITE`: listing a decision on the copy changes its tag (an answer by the tag the
//!   decision was posed with is then refused) or the store;
//! - `STALE`, `RANGE`: an answer to another decision's tag, or past the list's end, is taken or
//!   writes something.
//!
//! `--answers-depth D` answers on from each answer, `D` decisions deep, within `--answers-nodes`
//! decisions for each decision of the game. A list longer than `--answers-cap` is cut to that
//! many entries spread evenly over it: the summary counts the decisions cut and the entries
//! left out, so a sample is never silent.

use std::collections::BTreeMap;

use gx_core::control::{Decision, Outcome, StepError};
use gx_core::legal::class_of;
use gx_state::store::n4::Store;

use super::fork::{Fork, Parts, differs};

/// `--answers-cap`, `--answers-depth`, `--answers-nodes`.
#[derive(Clone, Copy)]
pub struct Knobs {
    pub cap: usize,
    pub depth: usize,
    pub nodes: u32,
}

/// Where a decision is: the seed, the decision's number in the game, the `--lists` table.
pub type At = (u64, u64, Option<usize>);

/// The first sighting of one finding, and how often it was seen.
pub struct First {
    pub at: At,
    /// The answers from the game's decision down to the one that showed it.
    pub path: Vec<u16>,
    /// The codes of those answers, and the card of the first when it names one.
    pub codes: Vec<u32>,
    pub begun: String,
    pub code: u32,
    pub count: u64,
    pub games: u64,
    last: u64,
}

#[derive(Default)]
pub struct Topics {
    /// Decisions of the played games checked, and decisions reached below them.
    pub decisions: u64,
    pub reached: u64,
    /// Entries listed at those, and entries answered.
    pub listed: u64,
    pub applied: u64,
    /// Decisions whose list was over the cap, and the entries left out there.
    pub cut: u64,
    pub left_out: u64,
    /// Decisions whose walk spent `--answers-nodes`.
    pub over_budget: u64,
    /// Decisions reached and entries answered, by decision kind and topic.
    pub by_topic: BTreeMap<String, [u64; 2]>,
    pub found: BTreeMap<String, First>,
    /// The Oracle id of each card id of the position, when the tool knows it (a seeded board):
    /// a finding then names its action's card by it, else by the card id.
    pub cards: Vec<&'static str>,
    fork: Fork,
    /// The store at the decision of each depth, before an answer.
    before: Vec<Box<Store>>,
    /// The codes of the answers taken so far, one for each depth.
    trail: Vec<u32>,
}

/// The entries of a list of `n` to answer: all of them, or `cap` spread evenly, both ends in.
pub fn sample(n: usize, cap: usize) -> Vec<u16> {
    if n <= cap || cap < 2 {
        return (0..n.min(cap.max(1)) as u16).collect();
    }
    (0..cap).map(|k| (k * (n - 1) / (cap - 1)) as u16).collect()
}

/// The name of a code's class (`gx_core::legal::class`).
pub fn class_name(code: u32) -> String {
    use gx_core::legal::class as c;
    let name = match class_of(code) {
        c::PASS => "PASS",
        c::KEEP => "KEEP",
        c::MULLIGAN => "MULLIGAN",
        c::SPECIAL => "SPECIAL",
        c::MANA => "MANA",
        c::CAST => "CAST",
        c::ACTIVATE => "ACTIVATE",
        c::CHOOSE => "CHOOSE",
        c::ORDER => "ORDER",
        c::ATTACK => "ATTACK",
        c::BLOCK => "BLOCK",
        c::DONE => "DONE",
        other => return format!("class{other:#04x}"),
    };
    name.to_owned()
}

/// The card an action code names in store `g`, as ` card=...`; empty for a code that names none.
fn card_of(g: &Store, cards: &[&'static str], code: u32) -> String {
    use gx_core::legal::operand::{Action, decode};
    let slot = match decode(code) {
        Action::Cast { slot, .. } | Action::Activate { slot, .. } => slot,
        _ if class_of(code) == gx_core::legal::class::MANA => {
            gx_core::control::activate::split(gx_core::legal::arg_of(code)).0
        }
        _ => return String::new(),
    };
    let Some(card) = g.slots.get(usize::from(slot)).map(|s| s.card) else {
        return String::new();
    };
    match cards.get(usize::from(card).wrapping_sub(1)) {
        Some(id) => format!(" card={id}"),
        None => format!(" card={card}"),
    }
}

/// Whether `a` and `b` ask the same question (the tag aside: it counts writes).
fn same_question(a: &Decision, b: &Decision) -> bool {
    (a.seat, a.answerer, a.kind, a.topic, a.frame, a.count)
        == (b.seat, b.answerer, b.kind, b.topic, b.frame, b.count)
}

/// Whether `r` is the refusal `want` of an answer that wrote nothing (`changed` is empty).
pub fn refused(r: &Result<Outcome, StepError>, want: StepError, changed: &str) -> bool {
    *r == Err(want) && changed.is_empty()
}

/// One walk from a decision of the game: the position, the address and the knobs.
struct Walk<'a> {
    p: Parts<'a>,
    at: At,
    k: Knobs,
    left: u32,
}

impl Topics {
    fn note(&mut self, sig: String, at: At, path: &[u16], code: u32) {
        let codes = self.trail[..path.len().min(self.trail.len())].to_vec();
        let begun = match (self.before.first(), codes.first()) {
            (Some(g), Some(&c)) => card_of(g, &self.cards, c),
            _ => String::new(),
        };
        let f = self.found.entry(sig).or_insert(First {
            at,
            path: path.to_vec(),
            codes,
            begun,
            code,
            count: 0,
            games: 0,
            last: u64::MAX,
        });
        f.count += 1;
        f.games += u64::from(f.last != at.0);
        f.last = at.0;
    }

    /// Checks decision `d` of the position `p`, whose list the game holds as `listed`.
    pub fn check(&mut self, p: Parts<'_>, d: &Decision, listed: &[u32], at: At, k: Knobs) {
        self.decisions += 1;
        let mut w = Walk {
            p,
            at,
            k,
            left: k.nodes,
        };
        self.fork.load(p.0, p.1);
        let topic = format!("{:?}/{:?}", d.kind, d.topic);
        let (again, _) = self.relist(&w, d, &topic, &[]);
        if again != listed {
            let n = again.iter().zip(listed).take_while(|(a, b)| a == b).count();
            let sig = format!("LIST {topic}: entry {n} of the copy's list is not the game's");
            self.note(sig, at, &[], listed.get(n).copied().unwrap_or(u32::MAX));
        }
        self.probes(&w, d, &topic);
        self.visit(&mut w, d, &mut Vec::new());
        if w.left == 0 {
            self.over_budget += 1;
        }
    }

    /// The list of `d` on the copy, and whether `d`'s tag still names the decision: listing
    /// a posed decision is a read, and a caller that lists it answers by the tag it was given
    /// (04 "What a posed decision tells its caller").
    fn relist(
        &mut self,
        w: &Walk<'_>,
        d: &Decision,
        topic: &str,
        path: &[u16],
    ) -> (Vec<u32>, bool) {
        let asked = *self.fork.g;
        let list = self.fork.list(w.p.2, d);
        let now = self.fork.tag(w.p.2);
        let changed = differs(&asked, &self.fork.g);
        if !changed.is_empty() {
            let sig = format!("WRITE {topic}: listing the decision changed the store [{changed}]");
            self.note(sig, w.at, path, u32::MAX);
        }
        if now != Some(d.tag) {
            // The action that posed the question, when an answer of this walk began it.
            let by = match path.len().checked_sub(1) {
                Some(up) => card_of(&self.before[up], &self.cards, self.trail[up]),
                None => String::new(),
            };
            let sig = format!(
                "TAG {topic}{by}: listing the decision changed its tag, so an answer by the posed tag is refused"
            );
            self.note(sig, w.at, path, u32::MAX);
        }
        (list, now == Some(d.tag))
    }

    /// An answer to another tag or past the end is refused and writes nothing (04 "apply").
    fn probes(&mut self, w: &Walk<'_>, d: &Decision, topic: &str) {
        let (g, dv, prog) = w.p;
        for (name, tag, i, want) in [
            ("STALE", d.tag.wrapping_add(1), 0, StepError::Stale),
            ("RANGE", d.tag, d.count, StepError::OutOfRange),
        ] {
            self.fork.load(g, dv);
            let r = self.fork.apply(prog, tag, i);
            let changed = differs(g, &self.fork.g);
            if !refused(&r, want, &changed) {
                let sig = format!("{name} {topic}: {r:?}, changed [{changed}]");
                self.note(sig, w.at, &[], u32::MAX);
            }
        }
    }

    /// Replays `path` from the walk's position; the decision it ends at.
    fn reach(&mut self, w: &Walk<'_>, d0: &Decision, path: &[u16]) -> Option<Decision> {
        self.fork.load(w.p.0, w.p.1);
        let mut d = *d0;
        for &i in path {
            match self.fork.apply(w.p.2, d.tag, i) {
                Ok(Outcome::Decision(n)) => d = n,
                _ => return None,
            }
        }
        Some(d)
    }

    /// Answers every sampled entry of the decision at the end of `path`, and walks on.
    fn visit(&mut self, w: &mut Walk<'_>, d0: &Decision, path: &mut Vec<u16>) {
        if w.left == 0 {
            return;
        }
        w.left -= 1;
        let Some(d) = self.reach(w, d0, path) else {
            return;
        };
        let depth = path.len();
        if self.before.len() <= depth {
            self.before.push(Box::new(Store::EMPTY));
        }
        *self.before[depth] = *self.fork.g;
        let topic = format!("{:?}/{:?}", d.kind, d.topic);
        // A listing that moved the tag: every answer starts from the position before it.
        let (list, mut here) = self.relist(w, &d, &topic, path);
        let picks = sample(list.len(), w.k.cap);
        self.reached += 1;
        self.listed += list.len() as u64;
        if picks.len() < list.len() {
            self.cut += 1;
            self.left_out += (list.len() - picks.len()) as u64;
        }
        let row = self.by_topic.entry(topic.clone()).or_default();
        row[0] += 1;
        row[1] += picks.len() as u64;
        for i in picks {
            let code = list[usize::from(i)];
            // Every answer starts from the decision's own position, not the last answer's.
            if !here && self.reach(w, d0, path).is_none() {
                return;
            }
            here = false;
            self.applied += 1;
            let r = self.fork.apply(w.p.2, d.tag, i);
            path.push(i);
            self.trail.truncate(depth);
            self.trail.push(code);
            let next = self.verdict((&d, &topic, code), r, (w.at, path));
            if next.is_some() && path.len() < w.k.depth {
                self.visit(w, d0, path);
            }
            path.pop();
        }
    }

    /// Reads one answer's result; the next decision when the answer led to one that is no finding.
    fn verdict(
        &mut self,
        (d, topic, code): (&Decision, &str, u32),
        r: Result<Outcome, StepError>,
        (at, path): (At, &[u16]),
    ) -> Option<Decision> {
        let before = &self.before[path.len() - 1];
        let class = class_name(code) + &card_of(before, &self.cards, code);
        let sig = match r {
            Ok(Outcome::Over) => return None,
            Ok(Outcome::Decision(n)) if **before == *self.fork.g && same_question(&n, d) => {
                format!("NOOP {topic} {class}: the store and the question are unchanged")
            }
            Ok(Outcome::Decision(n)) => return Some(n),
            Ok(Outcome::Halt(k)) => format!("HALT {topic} {class}: {k:?}"),
            Err(e) => {
                let kind = match e {
                    StepError::Stall(_) | StepError::NoSlot => "STALL",
                    _ => "ERROR",
                };
                let changed = differs(before, &self.fork.g);
                format!("{kind} {topic} {class}: {e:?}, changed [{changed}]")
            }
        };
        self.note(sig, at, path, code);
        None
    }

    /// One `ANSWER` line per finding, then the counts and the coverage by topic.
    pub fn print(&self, replay: impl Fn(At) -> String) {
        for (sig, f) in &self.found {
            let codes: Vec<String> = f.codes.iter().map(|c| format!("{c:#010x}")).collect();
            println!(
                "ANSWER {sig} seed={} decision={} path={:?} codes=[{}]{} code={:#010x} count={} games={}\n  replay: {}",
                f.at.0,
                f.at.1,
                f.path,
                codes.join(","),
                f.begun.replace(" card=", " begun="),
                f.code,
                f.count,
                f.games,
                replay(f.at)
            );
        }
        println!(
            "answers: decisions={} reached={} listed={} applied={} cut={} left_out={} over_budget={} findings={}",
            self.decisions,
            self.reached,
            self.listed,
            self.applied,
            self.cut,
            self.left_out,
            self.over_budget,
            self.found.len()
        );
        let rows: Vec<String> = self
            .by_topic
            .iter()
            .map(|(t, [n, a])| format!("{t}={n}/{a}"))
            .collect();
        println!("answers by topic (decisions/answered): {}", rows.join(" "));
    }
}
