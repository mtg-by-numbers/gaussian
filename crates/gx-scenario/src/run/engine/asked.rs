//! `gx-scenario::run::engine::asked`: the packed payment search asked about the payments of a game
//! ([`crate::run::trials::asked`]; docs/hld/05-cast-resolve.md, "Packed rows").
//!
//! At a priority decision it is asked about every play that the list has or that the judge was asked
//! about for it, at a payment window about the payment that is open. The rules code decides, on copies
//! of the game: a plan is made with real steps and the play has to end paid; where the search says no to
//! a play that the game lists, every answer from the beginning of the play on is tried, as far as
//! [`RUNS`] goes.

use super::lists::{empty_memos, list, pending};
use super::places::{Cx, copy, on_copy};
use super::{Game, Layout};
use crate::run::trials::{self, Question};
use gx_core::control::question::packed::held::{self, End, Script};
use gx_core::control::question::packed::{self, Of, steps};
use gx_core::control::{Decision, DecisionKind, Env, FrameKind, StepError, activate, cast, real};
use gx_core::legal::{self, class};
use gx_core::payment::search::Answer;
use gx_state::mutant::trial;

/// Copies of the game that one question is played on.
const RUNS: usize = 48;

/// Asks about what the pending decision has.
pub(super) fn check<G: Layout>(g: &mut Game<G>) {
    let Some(dec) = pending(g) else { return };
    if dec.kind == DecisionKind::Priority {
        // The judge is asked about what the cheaper checks do not settle: with nothing kept, all of it.
        let kept = copy(g);
        empty_memos(g);
        trial::take_asked(true);
        let mut plays = list(g, &dec, false).0;
        g.d = kept;
        let plain = |c: &u32| matches!(legal::class_of(*c), class::CAST | class::ACTIVATE);
        plays.retain(plain);
        let listed = plays.len();
        let asked = trial::take_asked(false);
        for c in asked.into_iter().filter(|&c| c != 0) {
            if !plays.contains(&c) {
                plays.push(c);
            }
        }
        let only = trials::of().map(|(name, ability)| {
            let slot = g.handles.get(name).map_or(u16::MAX, |b| b.obj.slot);
            match ability {
                Some(i) => legal::code(class::ACTIVATE, activate::operand(slot, i)),
                None => legal::code(class::CAST, cast::operand(slot, 0, 0)),
            }
        });
        if let Some(c) = only {
            let q = play(g, &dec, c, plays.iter().take(listed).any(|&p| p == c));
            trials::said(q);
            return;
        }
        for (i, &code) in plays.iter().enumerate() {
            let q = play(g, &dec, code, i < listed);
            trials::said(q);
        }
        return;
    }
    let window = on_copy(g, |cx| -> Result<_, StepError> {
        let f = cx.frame(dec.frame).ok_or(StepError::NoGame)?;
        let at = (f.kind, f.pc);
        let open = (FrameKind::Cast, cast::stage::MANA) == at
            || (FrameKind::Activate, activate::stage::MANA) == at;
        Ok(open.then_some(f))
    });
    if let Ok(Some(f)) = window {
        let q = about(g, dec.seat, Of::Window(f), &mut RUNS.clone());
        trials::said(q);
    }
}

/// Asks about the payment `of` as the game stands, and holds the answer against real steps.
fn about<G: Layout>(g: &mut Game<G>, seat: u8, of: Of, runs: &mut usize) -> Question {
    let mut q = Question {
        code: None,
        name: String::new(),
        listed: true,
        answer: None,
        why: String::new(),
        ends: String::new(),
        paid: None,
        made: 0,
    };
    let way = match on_copy(g, |cx| steps::ask(cx, seat, of)) {
        Err(why) => {
            q.why = format!("not asked: {why:?}");
            return q;
        }
        Ok((said, way)) => {
            q.made = said.made;
            q.answer = match said.told.answer {
                Answer::Yes => Some(true),
                Answer::No => Some(false),
                Answer::Limit(why) => {
                    q.why = format!("limit: {why:?}");
                    return q;
                }
            };
            way
        }
    };
    if q.answer == Some(true) && way.is_none() {
        q.ends = "no source of plain mana is found for the plan".into();
        q.paid = Some(false);
        return q;
    }
    // Whether the play had nothing to choose from before its payment, as a target: it is not listed
    // for that, whatever can be paid.
    let mut bare = false;
    let mut script = Some(Script::default());
    while let Some(mut s) = script
        && *runs > 0
    {
        *runs -= 1;
        let end = on_copy(g, |cx| -> Result<_, StepError> {
            if let Some(way) = &way {
                let went = steps::make(cx, seat, way)?;
                if went != real::Went::Done {
                    return Ok(Err(went));
                }
            }
            held::play(cx, (seat, of), way.as_ref(), &mut s).map(Ok)
        });
        match end {
            Ok(Ok(End::Paid)) => {
                (q.ends, q.paid) = (format!("Paid: {way:?}"), Some(true));
                return q;
            }
            Ok(Ok(e)) => q.ends = format!("{e:?}: {way:?}"),
            Ok(Err(went)) => q.ends = format!("the steps: {went:?}: {way:?}"),
            // A random result of the play itself, past what the search is about.
            Err(StepError::Chance(_)) => {
                q.ends = "random".into();
                return q;
            }
            Err(e) => {
                bare |= e == StepError::OutOfRange;
                q.ends = format!("{e:?}: {way:?}");
            }
        }
        script = script.and_then(|_| s.after());
        q.paid = script.is_none().then_some(false);
    }
    if q.paid.is_none() {
        q.ends += ", not all tried";
    }
    if q.answer == Some(true) {
        another(g, seat, of, &mut q);
    }
    if bare && q.paid == Some(false) {
        q.paid = None;
    }
    q
}

/// The answer yes stands where the play ends paid by other answers than the plan has: the rules code
/// chooses some things by itself, as the pip that a creature pays for (CR 702.51a) or the mana that a
/// cost takes, and leaves some picks out of its lists.
fn another<G: Layout>(g: &mut Game<G>, seat: u8, of: Of, q: &mut Question) {
    let mut script = Some(Script::default());
    for _ in 0..RUNS {
        let Some(mut s) = script else { return };
        let end = on_copy(g, |cx| held::play(cx, (seat, of), None, &mut s));
        if let Ok(End::Paid) = end {
            (q.why, q.paid) = ("by other answers".into(), Some(true));
            return;
        }
        script = s.after();
    }
}

/// Asks about the play `code` in each way its cost can be paid, and keeps the way that says most: each way of a cost
/// choice for its own cost, and again for its alternative cost and those that a rule gives, as many as there are.
fn each_way<G: Layout>(g: &mut Game<G>, seat: u8, code: u32) -> Option<Question> {
    let mut best: Option<Question> = None;
    for way in 0..packed::OTHER {
        if one_way(g, seat, (code, way), &mut best) == Some(false) {
            break;
        }
    }
    for nth in 0..=packed::MOST {
        for choice in 0..packed::OTHER {
            let said = one_way(g, seat, (code, packed::other(nth, choice)), &mut best);
            match (said, choice) {
                (Some(true), _) => {}
                // Past the last of them.
                (None, 0) if nth > 0 => return best,
                _ => break,
            }
        }
    }
    best
}

/// Asks about the play `code` paid the way `way`, with each choice of its symbols. Whether there is such a way;
/// `None` where it has no cost to read.
fn one_way<G: Layout>(
    g: &mut Game<G>,
    seat: u8,
    (code, way): (u32, u8),
    best: &mut Option<Question>,
) -> Option<bool> {
    let mut any = None;
    for nth in 0.. {
        let symbols = on_copy(g, |cx| packed::symbols(cx, seat, (code, way), nth));
        let Some(symbols) = symbols else { break };
        let of = Of::Play {
            code,
            way,
            symbols,
            x: 0,
        };
        // A no of one way is no matter while another may be a yes.
        let q = about(g, seat, of, &mut RUNS.clone());
        if way != 0 && q.why == "not asked: Skip(NoPlay)" {
            return Some(false);
        }
        any = Some(true);
        if best.as_ref().is_none_or(|b| tells_more(&q, b)) {
            *best = Some(q);
        }
    }
    any
}

/// Asks about the play `code`, in its window too where the printed price does not say it all.
fn play<G: Layout>(g: &mut Game<G>, dec: &Decision, code: u32, listed: bool) -> Question {
    let mut q = each_way(g, dec.seat, code).unwrap_or_else(|| Question {
        code: None,
        name: String::new(),
        listed,
        answer: None,
        why: "not asked".into(),
        ends: String::new(),
        paid: None,
        made: 0,
    });
    // The plan of a listed play is made once more in its window, with everything before it answered: a
    // source can be given up for mana there after its own ability is activated (CR 602.2b, 601.2g).
    // And a no is one at the printed price: a target or a number can make another.
    if listed && q.answer == Some(true) && q.paid != Some(true) {
        let was = core::mem::take(&mut q.ends);
        q = begun(g, dec.seat, code).unwrap_or(q);
        q.ends += &format!(", before its window {was}");
    } else if listed && q.answer == Some(false) && q.paid != Some(false) {
        let then = begun(g, dec.seat, code);
        if let Some(then) = then.filter(|t| t.answer == Some(true) && t.paid == Some(true)) {
            q = Question {
                why: "at another price".into(),
                ..then
            };
        }
    }
    (q.code, q.listed) = (Some(code), listed);
    q.name = name_of(g, code);
    q
}

/// Whether `q`, of another way to pay, says more of the play than `b`: a yes counts first.
fn tells_more(q: &Question, b: &Question) -> bool {
    match (b.answer, q.answer) {
        (Some(true), Some(true)) => b.paid != Some(true),
        (Some(true), _) => false,
        (_, Some(true)) => true,
        (Some(false), None) => true,
        _ => false,
    }
}

/// The scenario's name of the object that the play `code` uses.
fn name_of<G: Layout>(g: &Game<G>, code: u32) -> String {
    let slot = match legal::operand::decode(code) {
        legal::operand::Action::Cast { slot, .. }
        | legal::operand::Action::Activate { slot, .. } => slot,
        _ => u16::MAX,
    };
    let mine = |b: &&super::Bound| b.obj.slot == slot;
    let named = g.handles.iter().find(|(_, b)| mine(b));
    named.map_or(String::new(), |(n, _)| n.clone())
}

/// Begins the play `code` and asks in its payment window, for each answer to what is asked before it,
/// until one ends paid.
fn begun<G: Layout>(g: &mut Game<G>, seat: u8, code: u32) -> Option<Question> {
    let mut script = Some(Script::default());
    let mut last = None;
    for _ in 0..RUNS {
        let Some(mut s) = script else { break };
        // The game as it is, to come back to.
        let kept = (g.g.clone(), copy(g), g.log.clone(), g.tape.clone());
        let mut walk = G::fresh_walk();
        let mut env = Env::new(&mut g.tape, &g.prog, &mut *walk);
        let mut cx = Cx::<G>::new(&mut g.g, &mut g.d, &mut g.log, &mut env);
        let end = held::begin(&mut cx, (seat, code), &mut s);
        let q = match end {
            Ok(End::Window(f)) => Some(about(g, seat, Of::Window(f), &mut RUNS.clone())),
            _ => None,
        };
        (g.g, g.d, g.log, g.tape) = kept;
        let paid = q.as_ref().is_some_and(|q| q.paid == Some(true));
        last = q.or(last);
        if paid {
            break;
        }
        script = s.after();
    }
    last
}
