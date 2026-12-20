//! `offers`: the order check of a payment path (#6397; CR 601.2g, 601.2h, 702.51a, 702.126a).
//! The search takes the payment window as the judge of what is payable, so a window that accepts
//! an order the rules forbid would make an action look payable. Each path the search completes
//! is checked here, from the battlefield after each answer.
//!
//! The path is cut at its action's own payment window (the frame of its first `Mana` decision):
//! each answer there begins a part that runs to the next one, so a mana ability's part holds its
//! own cost choices and any window of its own. Mana abilities are activated before the total
//! cost is paid (601.2g), and a convoke or improvise tap is part of paying it (702.51a,
//! 702.126a), so the path is `ILLEGAL` when a mana ability's part gives up (moves off the
//! battlefield) a permanent an earlier part that was no mana ability tapped, or when a mana
//! ability's source was given up by an earlier part. A mana ability that only reads or adds to
//! a permanent tapped to pay is no finding: making its mana first is a legal order.

use gx_core::control::{Decision, DecisionKind, Outcome, Topic};
use gx_core::legal::{class_of, operand};

use super::{Arena, Verdict};

/// A permanent on the battlefield: its slot, the slot's incarnation, whether it is tapped.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Obj {
    pub slot: u16,
    pub incarnation: u16,
    pub tapped: bool,
}

/// One answer of a path: the decision answered, the code chosen (`u32::MAX` when the caller
/// chose it and its code is unknown; those are priority answers), the battlefield after it.
#[derive(Clone, Debug)]
pub struct Step {
    pub d: Decision,
    pub code: u32,
    pub after: Vec<Obj>,
}

/// Whether a path whose codes are `codes` can be `ILLEGAL` at all: some mana ability, and a
/// convoke or improvise action or a second mana ability. Most paths have neither, and the
/// check replays only the others.
pub fn may_be_illegal(codes: &[u32]) -> bool {
    let mana = codes
        .iter()
        .filter(|&&c| class_of(c) == gx_core::legal::class::MANA)
        .count();
    mana > 1
        || (mana == 1
            && codes
                .iter()
                .any(|&c| gx_core::control::cast::convoke::is_code(c)))
}

fn has(field: &[Obj], o: &Obj) -> bool {
    field
        .iter()
        .any(|x| x.slot == o.slot && x.incarnation == o.incarnation)
}

/// Why the path from `before` through `steps` is in an order the rules forbid; `None` when it
/// is not.
pub fn illegal(before: &[Obj], steps: &[Step]) -> Option<String> {
    let window = steps
        .iter()
        .find(|s| s.d.kind != DecisionKind::Priority && s.d.topic == Topic::Mana)?
        .d
        .frame;
    let starts: Vec<usize> = (0..steps.len())
        .filter(|&k| steps[k].d.topic == Topic::Mana && steps[k].d.frame == window)
        .collect();
    // Permanents tapped to pay by a part that is no mana ability, and permanents given up.
    let (mut paid, mut gone): (Vec<Obj>, Vec<Obj>) = (vec![], vec![]);
    for (n, &k) in starts.iter().enumerate() {
        let end = starts.get(n + 1).map_or(steps.len(), |&e| e) - 1;
        let from = if k == 0 { before } else { &steps[k - 1].after };
        let to = &steps[end].after;
        let left: Vec<Obj> = from.iter().filter(|o| !has(to, o)).copied().collect();
        let code = steps[k].code;
        if let operand::Action::Mana { slot, .. } = operand::decode(code) {
            let here = from.iter().any(|o| o.slot == slot);
            if let Some(g) = gone.iter().find(|g| g.slot == slot && !here) {
                return Some(format!(
                    "answer {k}: mana ability {code:#010x} of slot {:#x}, already given up",
                    g.slot
                ));
            }
            if let Some(p) = left.iter().find(|o| has(&paid, o)) {
                return Some(format!(
                    "answer {k}: mana ability {code:#010x} gives up slot {:#x}, tapped to pay",
                    p.slot
                ));
            }
        } else {
            let was_tapped = |o: &Obj| from.iter().any(|x| x.tapped && has(&[*x], o));
            paid.extend(to.iter().filter(|o| o.tapped && !was_tapped(o)).copied());
        }
        gone.extend(left);
    }
    None
}

/// `Completed` for the path `path` (with codes `codes`) from `start` at `d0` that completes,
/// or `Illegal` when its order is one the rules forbid ([`illegal`]): it is replayed on
/// `work`, the battlefield read after each answer, when it may be ([`may_be_illegal`]).
pub fn finish<A: Arena>(
    start: &A,
    work: &mut A,
    d0: &Decision,
    path: &[u16],
    codes: &[u32],
) -> Verdict {
    if !may_be_illegal(codes) {
        return Verdict::Completed;
    }
    work.restore(start);
    let before = work.field();
    let (mut d, mut steps) = (*d0, vec![]);
    for (&i, &code) in path.iter().zip(codes) {
        let r = work.answer(&d, i);
        steps.push(Step {
            d,
            code,
            after: work.field(),
        });
        match r {
            Ok(Outcome::Decision(n)) => d = n,
            _ => break,
        }
    }
    match illegal(&before, &steps) {
        Some(why) => {
            if super::TRACE.load(std::sync::atomic::Ordering::Relaxed) {
                eprintln!("  {path:?} ILLEGAL: {why}");
            }
            Verdict::Illegal(why)
        }
        None => Verdict::Completed,
    }
}
