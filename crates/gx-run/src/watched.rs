//! `gx-run::watched`: a whole game played under [`gx_policy::watch`], with what
//! each finding needs to be read without a second run: the board, the
//! decision and the answers.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-run`) and
//! `docs/hld/26-policies.md` ("Watched games"). The test
//! `tests/watched_games.rs` holds a fixed set of games to a list of known
//! findings that may only shrink.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash, Hasher};

use gx_core::control::DecisionKind;
use gx_core::legal::operand::{Action, decode};
use gx_policy::watch::{Counts, Seen, Watch};
use gx_state::zone;

use crate::pair::arm::Arm;
use crate::pair::game::{Live, N, Tables, position_key, saw};

/// One thing a game should not have shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// `undone`, `repeat`, `no-answer`, `loop`, `cap` or `error`.
    pub kind: &'static str,
    /// The cause of an undone action, one of [`causes`]; else the Oracle id of
    /// the card the action names, or the decision's kind and topic for an
    /// answer that names none; empty for a loop, a cap or an error.
    pub on: String,
    /// The game's number.
    pub game: u64,
    /// The decision: the undone action's, the third repeat's, or the last.
    pub decision: u64,
    /// The board, the decision and the answers, a few lines.
    pub text: String,
}

/// How a watched game went.
#[derive(Clone, Debug, Default)]
pub struct Run {
    /// Decisions answered.
    pub decisions: u64,
    /// The game's counts.
    pub counts: Counts,
    /// What it should not have shown, in the order seen.
    pub found: Vec<Finding>,
}

/// The game being watched and what is kept for its next finding.
struct Reader<'a> {
    ids: &'a [String],
    game: u64,
    /// The board at the last priority decision that was answered with an action.
    board: String,
    /// The answers since, one line each.
    answers: String,
    /// The game at each of those decisions, to play an undone action out from.
    path: Vec<Live>,
    /// The undone actions played out so far.
    undone: usize,
}

/// Why an action was undone, by playing it out from each of its decisions.
pub mod causes {
    /// Other listed answers would have completed it: the engine offered an
    /// answer that no longer pays, or said that nothing could.
    pub const OTHER_ANSWER: &str = "other answers complete it";
    /// Too many positions to tell, or too many undone actions in the game.
    pub const UNSETTLED: &str = "not settled";
    /// Nothing completes it: it should not have been offered.
    pub const NEVER: &str = "no answers complete it";
}

/// Positions tried to play one undone action out from one of its decisions.
const TRIES: u32 = 2_000;
/// Undone actions played out in one game: a game that repeats one to its cap
/// must still report in time.
const PLAYED_OUT: usize = 8;

/// Repeats of one action after which a game is ended: it would reach its cap.
const STOP: u32 = 50;

/// Whether some answers from `at` on complete the action begun at position
/// `key` by `seat`: the next priority decision is at another position. `None`
/// when `left` positions did not settle it. The rules' own test of a payment
/// (CR 601.2h): it is made, never estimated. `by` gets the answers, last first.
/// `dead` holds the positions ([`place`]) that nothing completes it from: most
/// are met again, as the same sources used in another order.
fn completes(
    t: &Tables,
    at: &mut Live,
    seat: u8,
    key: u64,
    left: &mut u32,
    dead: &mut BTreeSet<u64>,
    by: &mut Vec<Action>,
) -> Option<bool> {
    let here = place(at);
    if dead.contains(&here) {
        return Some(false);
    }
    let codes = at.codes(t);
    let mut settled = true;
    for (i, &c) in codes.iter().enumerate() {
        if *left == 0 {
            return None;
        }
        *left -= 1;
        let mut next = at.fork();
        let done = match next.apply(t, i as u16) {
            Err(_) => false,
            Ok(false) => true,
            Ok(true) if next.dec.kind == DecisionKind::Priority => {
                next.dec.answerer != seat || position_key(&mut next, t) != key
            }
            Ok(true) => match completes(t, &mut next, seat, key, left, dead, by) {
                Some(done) => done,
                None => {
                    settled = false;
                    false
                }
            },
        };
        if done {
            by.push(decode(c));
            return Some(true);
        }
    }
    if settled {
        dead.insert(here);
    }
    settled.then_some(false)
}

/// The position of `at` inside a payment: the game's, with what its open frames
/// hold, of which the game's own key has the kinds only. Two that differ may be
/// alike; that only costs tries.
fn place(at: &mut Live) -> u64 {
    let mut h = DefaultHasher::new();
    gx_search::pvs::tt::position_key(&mut at.g, &at.dec).hash(&mut h);
    let used = usize::from(at.g.control.used);
    at.g.frames.get(..used).hash(&mut h);
    h.finish()
}

impl Reader<'_> {
    fn id(&self, card: u16) -> &str {
        let at = usize::from(card).checked_sub(1);
        at.and_then(|i| self.ids.get(i)).map_or("?", String::as_str)
    }

    /// The card `code` acts with, by Oracle id.
    fn card(&self, live: &Live, code: u32) -> Option<&str> {
        let slot = match decode(code) {
            Action::Cast { slot, .. }
            | Action::Activate { slot, .. }
            | Action::Mana { slot, .. }
            | Action::PlayLand { slot, .. }
            | Action::TurnFaceUp { slot } => slot,
            _ => return None,
        };
        let s = live.g.slots.get(usize::from(slot))?;
        Some(self.id(s.card))
    }

    /// What a finding on `code` is filed under.
    fn on(&self, live: &Live, code: u32) -> String {
        let d = &live.dec;
        self.card(live, code)
            .map_or_else(|| format!("{:?}/{:?}", d.kind, d.topic), str::to_owned)
    }

    /// Each seat's life, battlefield (`T`: tapped) and hand, and the stack.
    fn position(&self, live: &Live) -> String {
        let list = |z: u8, seat: Option<u8>| {
            let mut out = String::new();
            for &slot in live.g.zone_slots(z) {
                let Some(s) = live.g.slots.get(usize::from(slot)) else {
                    continue;
                };
                if seat.is_none_or(|k| s.controller() == k) {
                    let tapped = s.status & zone::status::TAPPED != 0;
                    let t = if tapped { "(T)" } else { "" };
                    let _ = write!(out, " {slot}:{}{t}", self.id(s.card));
                }
            }
            out
        };
        let mut out = String::new();
        for k in 0..live.seats.min(N) {
            let seat = k as u8;
            let _ = writeln!(
                out,
                "  seat {k} battlefield{}\n  seat {k} hand{}",
                list(zone::battlefield(N), Some(seat)),
                list(zone::hand(k), None),
            );
        }
        let _ = writeln!(out, "  stack{}", list(zone::stack(N), None));
        out
    }

    /// The posed decision and its answer.
    fn answer(&self, live: &Live, codes: &[u32], i: u16) -> String {
        let d = &live.dec;
        let code = codes.get(usize::from(i)).copied().unwrap_or(0);
        format!(
            "  decision {}: seat {} {:?}/{:?}, answer {i} of {}: {:?} {}\n",
            live.decisions,
            d.answerer,
            d.kind,
            d.topic,
            codes.len(),
            decode(code),
            self.card(live, code).unwrap_or(""),
        )
    }

    /// Where an undone action was lost: the last of its decisions from which
    /// some answers still complete it. Only that decision's answer lost it.
    /// The cause, one of [`causes`], and a line for the reader.
    fn lost(&mut self, t: &Tables, live: &Live, code: u32) -> (&'static str, String) {
        let card = self.on(live, code);
        let Some(start) = self.path.first_mut() else {
            return (causes::UNSETTLED, String::new());
        };
        let (seat, key) = (start.dec.answerer, position_key(start, t));
        let mut dead = BTreeSet::new();
        // The decision that began the action is left out: another play made
        // there is not this action completed.
        for at in self.path.iter_mut().skip(1).rev() {
            let n = at.decisions;
            let mut by = Vec::new();
            match completes(t, at, seat, key, &mut TRIES.clone(), &mut dead, &mut by) {
                Some(true) => {
                    by.reverse();
                    let line = format!(
                        "  {card}: lost by the answer at decision {n}: these still complete it: {by:?}\n"
                    );
                    return (causes::OTHER_ANSWER, line);
                }
                Some(false) => {}
                None => {
                    let line = format!(
                        "  {card}: lost at or after decision {n}: {TRIES} positions did not settle it\n"
                    );
                    return (causes::UNSETTLED, line);
                }
            }
        }
        (
            causes::NEVER,
            format!("  {card}: offered, and nothing pays for it from its first decision on\n"),
        )
    }

    fn finding(&mut self, t: &Tables, live: &Live, codes: &[u32], i: u16, s: Seen) -> Finding {
        let (cause, lost) = match s {
            Seen::Undone { .. } if self.undone >= PLAYED_OUT => (causes::UNSETTLED, String::new()),
            Seen::Undone { code, .. } => {
                self.undone += 1;
                self.lost(t, live, code)
            }
            _ => ("", String::new()),
        };
        let (kind, on, decision) = match s {
            Seen::Undone { at, .. } => ("undone", cause.to_owned(), at),
            Seen::Repeat { code } => ("repeat", self.on(live, code), live.decisions),
            Seen::NoAnswer => {
                let on = format!("{:?}/{:?}", live.dec.kind, live.dec.topic);
                ("no-answer", on, live.decisions)
            }
        };
        let last = self.answer(live, codes, i);
        let text = format!("{}{}{last}{lost}", self.board, self.answers);
        Finding {
            kind,
            on,
            game: self.game,
            decision,
            text,
        }
    }

    /// Keeps what the next finding will be read by.
    fn keep(&mut self, live: &Live, codes: &[u32], i: u16) {
        if live.dec.kind == DecisionKind::Priority {
            self.board = self.position(live);
            self.answers.clear();
            self.path.clear();
        }
        let line = self.answer(live, codes, i);
        self.answers.push_str(&line);
        self.path.push(live.fork());
    }

    fn end(&self, live: &Live, kind: &'static str, why: &str) -> Finding {
        Finding {
            kind,
            on: String::new(),
            game: self.game,
            decision: live.decisions,
            text: format!("{}{}  {why}\n", self.board, self.answers),
        }
    }
}

/// Plays game number `game` of `t` between `arms` (reset here, one a seat)
/// for at most `cap` decisions, watched. `ids[i]` is card `i + 1`'s Oracle id.
///
/// `Err` is a game that did not start; an engine error in play is a finding.
pub fn play(
    t: &Tables,
    ids: &[String],
    game: u64,
    arms: &mut [Box<dyn Arm + '_>],
    cap: u64,
) -> Result<Run, String> {
    let mut live = Live::begin(t, game)?;
    for (s, a) in arms.iter_mut().enumerate() {
        a.reset(live.seed, s as u8);
    }
    let mut watch = Watch::NEW;
    let mut out = Run::default();
    let mut r = Reader {
        ids,
        game,
        board: String::new(),
        answers: String::new(),
        path: Vec::new(),
        undone: 0,
    };
    loop {
        if live.decisions >= cap || live.g.turn_plan.turn_no > t.max_turns {
            out.found
                .push(r.end(&live, "cap", "still going at the cap"));
            break;
        }
        let codes = live.codes(t);
        let i = match (
            codes.is_empty(),
            arms.get_mut(usize::from(live.dec.answerer)),
        ) {
            (false, Some(arm)) => live.ask(t, live.seed, &mut **arm, &codes),
            _ => 0,
        };
        let seen = saw(&mut watch, &mut live, t, &codes, i);
        for s in seen.into_iter().flatten() {
            out.found.push(r.finding(t, &live, &codes, i, s));
        }
        if codes.is_empty() {
            break;
        }
        if watch.counts().repeat >= STOP {
            out.found
                .push(r.end(&live, "loop", "stopped: one action is repeated on and on"));
            break;
        }
        r.keep(&live, &codes, i);
        match live.apply(t, i) {
            Ok(true) => {}
            Ok(false) => break,
            Err(why) => {
                out.found.push(r.end(&live, "error", &why));
                break;
            }
        }
    }
    out.decisions = live.decisions;
    out.counts = watch.counts();
    Ok(out)
}
