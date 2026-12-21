//! The position-copy checks of a scenario run (`run::copies`; 16 "Position-copy
//! checks", 00-invariants "Position-copy checks"): at every decision the run
//! reaches, each listed answer is applied to a copy of the store and `derived`
//! (invariants `R-OFF-1`, `R-OFF-5`; CR 601.2, 602.2, 608.2; 04 "apply"), and the
//! decision is listed again on a copy: a listing changes nothing. A
//! scenario's tape holds the random results of its own line only, so a copy
//! draws from a seeded generator instead (the checks read no random value);
//! an answer that ends at a frame the engine has not built is counted and
//! not judged.

use super::{Counts, Game, Layout, ScenarioTape};
use crate::run::copies::{self, CAP};
use gx_core::control::{self as ctl, Decision, Env, Outcome, StepError};
use gx_core::legal::{self, class_of};
use gx_state::event::facet::NAMES;
use gx_state::journal::Full;

/// The copy a run's answers are tried on, and the last decision checked.
pub(super) struct Copies<G: Layout> {
    g: Box<G>,
    d: Box<G::Derived>,
    walk: Box<G::Walk>,
    last: Option<u32>,
    decisions: u32,
}

/// The entries of a list of `n` to answer: all of them, or [`CAP`] spread evenly, both ends in.
fn sample(n: usize) -> Vec<u16> {
    if n <= CAP {
        return (0..n as u16).collect();
    }
    (0..CAP).map(|k| (k * (n - 1) / (CAP - 1)) as u16).collect()
}

/// What differs between two stores, by facet name; the undo marks' buffer and
/// the bytes no facet owns are one name. Empty when the stores are equal.
fn differs<G: Layout>(a: &G, b: &G) -> String {
    if a == b {
        return String::new();
    }
    let f = a.touched(b);
    let names = NAMES.iter().enumerate();
    let names: Vec<&str> = names
        .filter(|&(i, _)| i < 64 && f >> i & 1 != 0)
        .map(|(_, n)| *n)
        .collect();
    if names.is_empty() {
        return "marks-or-bytes-no-facet-owns".to_owned();
    }
    names.join("+")
}

/// Whether `a` and `b` ask the same question (the tag aside: it counts writes).
fn same_question(a: &Decision, b: &Decision) -> bool {
    (a.seat, a.answerer, a.kind, a.topic, a.frame, a.count)
        == (b.seat, b.answerer, b.kind, b.topic, b.frame, b.count)
}

impl<G: Layout> Game<G> {
    /// Runs the copy checks at `dec`, once for each decision of an armed run.
    pub(super) fn copy_checks(&mut self, dec: &Decision) {
        if !copies::armed() {
            return;
        }
        let mut c = self.copies.take().unwrap_or_else(|| {
            Box::new(Copies {
                g: G::fresh(),
                d: G::fresh_derived(),
                walk: G::fresh_walk(),
                last: None,
                decisions: 0,
            })
        });
        if c.last != Some(dec.tag) {
            c.last = Some(dec.tag);
            c.decisions += 1;
            // The transition checks of an armed monitor compare the run's own positions.
            let mem = gx_state::mutant::monitor::memory();
            self.copy_answers(&mut c, dec);
            gx_state::mutant::monitor::remember(mem);
        }
        self.copies = Some(c);
    }

    /// Answers the decision tagged `tag` with entry `i` on a copy of the position.
    fn copy_apply(&self, c: &mut Copies<G>, tag: u32, i: u16) -> Result<Outcome, StepError> {
        (*c.g, *c.d) = (*self.g, *self.d);
        // No list posed for another copy: a sibling can reach the same tag (04 "Flow").
        c.walk = G::fresh_walk();
        let mut tape = ScenarioTape::with_rng_fallback(u64::from(tag) << 16 | u64::from(i));
        tape.asker = self.tape.asker;
        tape.skip_shuffles = self.tape.skip_shuffles;
        tape.deal_next = self.tape.deal_next;
        tape.deal = self.dealing && c.g.regions().turn_plan.turn_no == 0;
        let mut log = self.log.clone();
        let mut env = Env::new(&mut tape, &self.prog, &mut *c.walk);
        ctl::apply::<Full, Counts, G, ScenarioTape>(&mut c.g, &mut c.d, &mut log, &mut env, tag, i)
    }

    /// Lists `dec` again on a copy: listing is a read, so the entries are the run's, the store
    /// is unchanged and the tag still names the decision (04 "What a posed decision tells its
    /// caller": a caller without the posed list lists it and answers by the tag it was given).
    fn copy_listing(&self, c: &mut Copies<G>, dec: &Decision, topic: &str, codes: Option<&[u32]>) {
        (*c.g, *c.d) = (*self.g, *self.d);
        c.walk = G::fresh_walk();
        let mut tape = ScenarioTape::with_rng_fallback(u64::from(dec.tag));
        let mut log = self.log.clone();
        let mut env = Env::new(&mut tape, &self.prog, &mut *c.walk);
        let mut cx =
            ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(&mut c.g, &mut c.d, &mut log, &mut env);
        let Some(f) = cx.frame(dec.frame) else {
            return;
        };
        let mut again = vec![0; usize::from(dec.count)];
        legal::enumerate(&mut cx, f, dec.kind, &mut legal::Sink::all(&mut again));
        let tag = cx.decision().ok().flatten().map(|d| d.tag);
        if tag != Some(dec.tag) {
            let what = format!(
                "TAG {topic}: listing the decision changed its tag, so an answer by the posed tag is refused"
            );
            copies::note("R-OFF-1", what, c.decisions, u32::MAX);
        }
        let changed = differs(&*self.g, &*c.g);
        if !changed.is_empty() {
            let what = format!("WRITE {topic}: listing the decision changed the store [{changed}]");
            copies::note("R-ZON-2", what, c.decisions, u32::MAX);
        }
        if let Some(n) = codes.and_then(|l| l.iter().zip(&again).position(|(a, b)| a != b)) {
            let what = format!("LIST {topic}: entry {n} of the copy's list is not the run's");
            copies::note("R-CH-1", what, c.decisions, again[n]);
        }
    }

    /// Every listed answer of `dec` on a copy, and the two answers `apply` must refuse.
    fn copy_answers(&mut self, c: &mut Copies<G>, dec: &Decision) {
        let topic = format!("{:?}/{:?}", dec.kind, dec.topic);
        let codes: Option<Vec<u32>> = self.posed(dec).map(<[u32]>::to_vec);
        let picks = sample(usize::from(dec.count));
        let depth = self.g.regions().control.depth;
        self.copy_listing(c, dec, &topic, codes.as_deref());
        copies::tally(|t| {
            t.decisions += 1;
            t.listed += u64::from(dec.count);
            t.applied += picks.len() as u64;
            t.cut += u64::from(picks.len() < usize::from(dec.count));
            t.left_out += u64::from(dec.count) - picks.len() as u64;
        });
        for (name, tag, i, want) in [
            ("STALE", dec.tag.wrapping_add(1), 0, StepError::Stale),
            ("RANGE", dec.tag, dec.count, StepError::OutOfRange),
        ] {
            let r = self.copy_apply(c, tag, i);
            let changed = differs(&*self.g, &*c.g);
            if r != Err(want) || !changed.is_empty() {
                let what = format!("{name} {topic}: {r:?}, changed [{changed}]");
                copies::note("R-ZON-2", what, c.decisions, u32::MAX);
            }
        }
        for i in picks {
            let r = self.copy_apply(c, dec.tag, i);
            let code = codes.as_ref().and_then(|l| l.get(usize::from(i)));
            let code = code.copied().unwrap_or(u32::MAX);
            let class = format!("class{:#04x}", class_of(code));
            let (id, what) = match r {
                Ok(Outcome::Decision(n)) if *c.g == *self.g && same_question(&n, dec) => (
                    "R-OFF-5",
                    format!("NOOP {topic} {class}: the store and the question are unchanged"),
                ),
                Ok(Outcome::Decision(_) | Outcome::Over) => continue,
                // A written position with one frame: answered, the stack is empty (`answer`).
                Err(StepError::NoGame) if depth <= 2 => continue,
                Ok(Outcome::Halt(_)) | Err(StepError::Unbuilt(_)) => {
                    copies::tally(|t| t.unbuilt += 1);
                    continue;
                }
                Err(StepError::Chance(_)) => {
                    copies::tally(|t| t.no_chance += 1);
                    continue;
                }
                Err(e) => {
                    let changed = differs(&*self.g, &*c.g);
                    let kind = match e {
                        StepError::Stall(_) | StepError::NoSlot => "STALL",
                        _ => "ERROR",
                    };
                    (
                        "R-OFF-1",
                        format!("{kind} {topic} {class}: {e:?}, changed [{changed}]"),
                    )
                }
            };
            copies::note(id, what, c.decisions, code);
        }
    }
}
