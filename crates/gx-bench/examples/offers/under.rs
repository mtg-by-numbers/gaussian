//! `offers --under`: the other direction (issue #5170; CR 601.2g, 605.3a, 106.4). At a sampled
//! priority decision the listed casts and activations are L. On a copy the seat is given a large
//! pool of every type of mana by the ordinary `AddMana` event and the decision is listed again,
//! L+. An action of L+ that L lacks is one only the mana test kept out. For each, mana abilities
//! that are listed are activated on copies of the original position, one at a time, depth first
//! (every order, since one may need what another added), the position listed again after each; when the action
//! is listed and `search` completes it from there, it is under-offered (`UNDER`). An action of
//! L+ that no set of mana abilities reaches within the budget is counted and never a finding:
//! the pool alone made it castable (a card that reads the mana spent, an alternative cost).

use std::collections::BTreeSet;

use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng};
use gx_core::legal::{self, class, class_of, operand};
use gx_core::mana;
use gx_state::event::mana as m;
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_view::ce::part::Program;

use super::{Arena, Fault, Report, Verdict, abandon, search};

/// Units of each type the flooded pool holds.
pub const POOL: u8 = 50;

/// `d`'s legal list over a copy of the position with `POOL` units of every type of mana (that
/// may pay generic costs) added to the pool of `d`'s seat.
pub fn flood(g: &n4::Store, d: &n4::Derived, prog: &dyn Program, dec: &Decision) -> Vec<u32> {
    with_pool(g, d, prog, dec, [POOL; m::TYPES])
}

/// [`flood`] with `units` of each type.
pub fn with_pool(
    g: &n4::Store,
    d: &n4::Derived,
    prog: &dyn Program,
    dec: &Decision,
    units: [u8; m::TYPES],
) -> Vec<u32> {
    let (mut g, mut d) = (Box::new(*g), Box::new(*d));
    let mut x = Box::new(Scratch::ZERO);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, prog, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), n4::Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
    for (ty, n) in (0..).zip(units).filter(|u| u.1 != 0) {
        if mana::add(&mut cx, dec.seat, m::key(0, ty, m::GENERIC), n).is_err() {
            return vec![];
        }
    }
    let Some(f) = cx.frame(dec.frame) else {
        return vec![];
    };
    let mut out = vec![0; 1024];
    let mut sink = legal::Sink::all(&mut out);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    let n = (sink.count() as usize).min(out.len());
    out.truncate(n);
    out
}

/// How the way to one action ended.
#[derive(Debug, PartialEq, Eq)]
pub enum Reach {
    /// Listed after these mana abilities (codes), and `search` completes it.
    Found(Vec<u32>),
    /// Every set of mana abilities within the budget was tried: none gets there.
    Unreached,
    /// The budget ended the search with no way found.
    OverLimit,
}

/// Deepest sequence of answers `reach` follows.
const DEPTH: usize = 12;

/// Depth first over the answers that lead from the priority decision `d0`: at a priority
/// decision the listed mana abilities (one may need what an earlier one added, so the order
/// counts), at a question every answer but `ABANDON` (`DONE` first), so each choice of a colour
/// is tried. `live` is the original position, `work` and `aux` are copies to play on. `set` is
/// the codes answered so far.
pub fn reach<A: Arena>(
    (live, work, aux): (&A, &mut A, &mut A),
    d0: &Decision,
    target: u32,
    set: &mut Vec<u32>,
    left: &mut u32,
) -> Reach {
    if *left == 0 {
        return Reach::OverLimit;
    }
    *left -= 1;
    work.restore(live);
    let mut d = *d0;
    for &c in set.iter() {
        let at = work.list(&d).iter().position(|&x| x == c);
        match at.map(|i| work.answer(&d, i as u16)) {
            Some(Ok(Outcome::Decision(next))) => d = next,
            _ => return Reach::Unreached,
        }
    }
    let codes = work.list(&d);
    let mut over = false;
    let priority = d.kind == DecisionKind::Priority;
    if let Some(t) = codes.iter().position(|&c| priority && c == target) {
        aux.restore(work);
        match search(&*aux, work, &d, &mut vec![t as u16], left) {
            Verdict::Completed => return Reach::Found(set.clone()),
            Verdict::OverLimit => over = true,
            _ => {}
        }
    }
    let mut next: Vec<u32> = codes
        .into_iter()
        .filter(|&c| {
            if priority {
                class_of(c) == class::MANA
            } else {
                !abandon(c)
            }
        })
        .collect();
    next.sort_by_key(|&c| class_of(c) != class::DONE);
    if set.len() >= DEPTH {
        next.clear();
    }
    for c in next {
        set.push(c);
        let v = reach((live, work, aux), d0, target, set, left);
        set.pop();
        match v {
            Reach::Found(_) => return v,
            Reach::OverLimit => over = true,
            Reach::Unreached => {}
        }
    }
    if over {
        Reach::OverLimit
    } else {
        Reach::Unreached
    }
}

/// What `--under` counts on top of the report's coverage, and the findings.
#[derive(Default)]
pub struct Under {
    /// Casts and activations L lists.
    pub listed: u64,
    /// Actions L+ lists and L does not.
    pub tried: u64,
    pub under: u64,
    pub over_limit: u64,
    /// No set of mana abilities reaches it: listed only because of the pool.
    pub unreached: u64,
    pub abilities: BTreeSet<(u8, u16, u8, u8)>,
    /// One per finding, with the mana abilities used.
    pub found: Vec<(Fault, Vec<u32>)>,
}

/// Checks one priority decision `d` of `live`.
pub fn check_decision<A: Arena>(
    (live, work, aux): (&mut A, &mut A, &mut A),
    d: &Decision,
    at: (u64, u64),
    budget: u32,
    r: &mut Report,
) {
    r.decisions += 1;
    let plain = live.list(d);
    let rich = live.flooded(d);
    r.under.listed += plain
        .iter()
        .filter(|&&c| matches!(class_of(c), class::CAST | class::ACTIVATE))
        .count() as u64;
    for &c in rich.iter().filter(|c| !plain.contains(c)) {
        let (slot, ab, mode) = match operand::decode(c) {
            operand::Action::Cast { slot, face, mode } => (slot, face, mode),
            operand::Action::Activate { slot, ability } => (slot, ability, 0),
            _ => continue,
        };
        let card = live.card(slot);
        r.under.tried += 1;
        let mut left = budget;
        match reach((&*live, work, aux), d, c, &mut vec![], &mut left) {
            Reach::Found(used) => {
                r.under.under += 1;
                r.under.abilities.insert((class_of(c), card, ab, mode));
                let f = Fault {
                    seed: at.0,
                    decision: at.1,
                    code: c,
                    card,
                    board: live.board(),
                    error: String::new(),
                    table: r.table,
                };
                r.under.found.push((f, used));
            }
            Reach::OverLimit => r.under.over_limit += 1,
            Reach::Unreached => r.under.unreached += 1,
        }
    }
}

/// The `UNDER` lines and the counts.
pub fn print(r: &Report, replay: impl Fn(&Fault) -> String) {
    let u = &r.under;
    for (f, used) in &u.found {
        println!(
            "UNDER seed={} decision={} action={:#010x} card={} mana={} board=[{}]\n  replay: {}",
            f.seed,
            f.decision,
            f.code,
            f.card,
            used.iter()
                .map(|c| format!("{c:#010x}"))
                .collect::<Vec<_>>()
                .join(","),
            f.board,
            replay(f)
        );
    }
    println!(
        "offers --under: decisions={} listed={} tried={} under={} over_limit={} unreached={} abilities={}",
        r.decisions,
        u.listed,
        u.tried,
        u.under,
        u.over_limit,
        u.unreached,
        u.abilities.len()
    );
}
