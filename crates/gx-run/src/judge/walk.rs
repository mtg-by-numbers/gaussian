//! `judge::walk`: the `regret` tool's pass over a `gxgame/1` record (regret
//! R1b): a recorded game played again from its choices, and every sampled
//! decision of the selected seats judged where it was made.
//!
//! Design: module map row `gx-run` in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map); the judge is
//! [`super`]'s. Report-only.
//!
//! - **The record is checked first.** [`walk`] replays the game through
//!   [`record::replay`], turn hash by turn hash, before it judges anything:
//!   a build whose engine plays the record differently is refused by the
//!   first turn that differs, never judged.
//! - **Which decisions.** The searched points (`gx_search::sim::walk::searched`)
//!   of the seats whose listed arm [`Select::seats`] holds, of the kinds
//!   [`Select::kinds`] holds, in the rotations [`Select::rotations`] holds;
//!   every `every`-th of those, `max` a game, with two candidates or more.
//!   With everything selected these are `leaf_screen`'s sibling points.
//! - **What a point holds.** The candidates ([`super::candidates`], the
//!   recorded choice first), then the reference answer and each proposing
//!   search arm's choice placed among them or after them ([`super::place`]),
//!   each valued by the same worlds ([`super::playouts`]); the three regrets
//!   of the recorded choice ([`super::Judged::regret`]); the class tuple in
//!   the census's names (`pair::census`): kind, whose turn, step, stack.
//! - **Signals** (R2, `--signals true`): each candidate's registered
//!   evaluator signals per seat after a settle ([`super::signals`]).

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::class_of;
use gx_log::game::{Game, Header};
use gx_policy::seed;
use gx_search::sim::walk::searched;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::{Judged, Playouts, Regret, Searcher, candidates, place, playouts, reference};
use crate::pair::census::step_name;
use crate::pair::game::{Live, N, Tables};
use crate::pair::record;

/// Where the header keeps the active seat.
const ACTIVE: usize = core::mem::offset_of!(SeatHeader, active);

/// The searched kinds, by name: a priority, a target, one attacker, one
/// blocker (`searched`'s rule).
pub const KINDS: [&str; 4] = ["priority", "target", "attack", "block"];

/// Which decisions of a record are judged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Select {
    /// The listed arms whose seats are judged, a bit each.
    pub seats: u8,
    /// The rotations judged, a bit each.
    pub rotations: u8,
    /// The kinds judged, a bit per [`KINDS`] entry.
    pub kinds: u8,
    /// Every `every`-th selected searched point.
    pub every: u64,
    /// At most this many points a game.
    pub max: u32,
}

impl Default for Select {
    fn default() -> Self {
        Select {
            seats: 0xF,
            rotations: 0xF,
            kinds: 0xF,
            every: 12,
            max: 12,
        }
    }
}

/// The judge a run asks.
#[derive(Clone, Debug)]
pub struct Spec<'a> {
    /// Its playouts: the policy, the worlds, the cap.
    pub playouts: Playouts<'a>,
    /// The reference policy's name, or none.
    pub reference: Option<&'a str>,
    /// Salt of the worlds: 0 draws them from the game seed as
    /// `leaf_screen` does; another value draws another set (judge noise).
    pub salt: u64,
    /// Each candidate's signals after a settle ([`super::signals`], R2);
    /// off by default.
    pub signals: bool,
}

/// One judged candidate.
#[derive(Clone, Debug, PartialEq)]
pub struct Cand {
    /// Its index in the legal list.
    pub index: u16,
    /// Its action class (`gx_core::legal::class`).
    pub class: u8,
    /// The answering seat's mean win share over every world.
    pub v: Option<f64>,
    /// Over the even worlds, and over the odd ones (the cross-fit halves).
    pub even: Option<f64>,
    pub odd: Option<f64>,
    /// Its signals after a settle, when the run asks ([`Spec::signals`]).
    pub sig: Option<super::signals::Sig>,
}

/// One judged decision.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub seed: u64,
    pub rotation: u8,
    /// The listed arm at the answering seat.
    pub arm: u8,
    pub seat: u8,
    /// Decisions answered before it.
    pub k: u64,
    pub turn: u32,
    /// `<kind>.<whose>.<step>.<stack>`: the census's names.
    pub class: String,
    /// Worlds the redeal kept.
    pub worlds: u32,
    /// The reference answer's candidate, when there is one.
    pub reference: Option<usize>,
    /// Each proposing search arm's candidate.
    pub proposals: Vec<usize>,
    /// The recorded choice's (candidate 0's) regrets.
    pub regret: Option<Regret>,
    pub cands: Vec<Cand>,
}

/// A searched decision's kind name ([`KINDS`]); `None` for a kind no
/// search is asked.
pub fn kind_name(d: &Decision) -> Option<&'static str> {
    match d.kind {
        DecisionKind::Priority => Some(KINDS[0]),
        DecisionKind::Choose if d.topic == Topic::Target => Some(KINDS[1]),
        DecisionKind::DeclareAttackers => Some(KINDS[2]),
        DecisionKind::DeclareBlockers => Some(KINDS[3]),
        _ => None,
    }
}

/// The class tuple at `live`'s posed decision.
pub fn class_key(live: &Live) -> String {
    let g = &*live.g;
    let active = g.header.seat_fields[ACTIVE];
    let whose = if live.dec.answerer == active {
        "own"
    } else {
        "other"
    };
    let stack = if g.zone_slots(zone::stack(N)).is_empty() {
        "empty"
    } else {
        "resp"
    };
    let kind = kind_name(&live.dec).unwrap_or("other");
    let step = step_name(g.turn_plan.cursor);
    format!("{kind}.{whose}.{step}.{stack}")
}

impl Select {
    /// Whether a decision of the seat listed `arm`-th, in `rotation`, is one
    /// the run judges.
    fn takes(&self, rotation: u8, arm: usize, d: &Decision) -> bool {
        let kind = kind_name(d).and_then(|k| KINDS.iter().position(|x| *x == k));
        self.rotations & (1 << rotation) != 0
            && self.seats & (1 << arm) != 0
            && kind.is_some_and(|k| self.kinds & (1 << k) != 0)
    }
}

/// Judges the selected decisions of the recorded game `g` of run `h`,
/// appending one row each to `rows`; `searchers` propose. `Err` names a
/// replay that differs from the record (nothing of the game is judged then)
/// or a stall.
pub fn walk(
    t: &Tables,
    h: &Header,
    g: &Game,
    sel: &Select,
    spec: &Spec<'_>,
    searchers: &mut [Searcher<'_>],
    rows: &mut Vec<Row>,
) -> Result<(), String> {
    record::replay(t, h, g)?;
    let shift = record::replay_shift(t, h, g);
    let rot = g.rotation;
    let mut live = Live::begin_rotated(t, g.seed, shift)?;
    let mut prev: Option<Decision> = None;
    let (mut points, mut taken) = (0u64, 0u32);
    for &i in &g.choices {
        let codes = live.codes(t);
        let last = prev.replace(live.dec);
        let seat = usize::from(live.dec.answerer);
        let arm = (seat + N - usize::from(rot) % N) % N;
        if searched(&live.dec, last.map(|p| (p.kind, p.answerer, p.frame)))
            && sel.takes(rot, arm, &live.dec)
        {
            points += 1;
            let cands = candidates(&codes, i);
            if points.is_multiple_of(sel.every.max(1)) && taken < sel.max && cands.len() >= 2 {
                taken += 1;
                let at = Point {
                    game: g,
                    arm: arm as u8,
                    last: last.as_ref(),
                    codes: &codes,
                };
                rows.push(point(t, &mut live, &at, cands, spec, searchers)?);
            }
        }
        if !live.apply(t, i)? {
            break;
        }
    }
    Ok(())
}

/// Where a judged point sits.
struct Point<'a> {
    game: &'a Game,
    arm: u8,
    last: Option<&'a Decision>,
    codes: &'a [u32],
}

/// One judged decision at `live`.
fn point(
    t: &Tables,
    live: &mut Live,
    at: &Point<'_>,
    cands: Vec<u16>,
    spec: &Spec<'_>,
    searchers: &mut [Searcher<'_>],
) -> Result<Row, String> {
    // The game seed, not the recorded number (`pair::game::seed_of`).
    let seed = live.seed;
    let mut choices = Vec::new();
    if let Some(name) = spec.reference {
        choices.push(reference(name, t, seed, live, at.codes)?);
    }
    for s in searchers.iter_mut() {
        choices.push(s.choose(t, seed, live, at.last, at.codes));
    }
    let (placed, extra) = place(&cands, &choices);
    let edges: Vec<u16> = cands.iter().chain(&extra).copied().collect();
    let worlds_seed = match spec.salt {
        0 => seed,
        s => seed::child(seed, s),
    };
    let j: Judged = playouts(&spec.playouts, t, worlds_seed, live, &edges);
    let (reference, proposals) = match spec.reference {
        Some(_) => (placed.first().copied(), placed[1..].to_vec()),
        None => (None, placed),
    };
    let (all, even, odd) = (j.truth(), j.means(|r| r % 2 == 0), j.means(|r| r % 2 == 1));
    let cands = edges
        .iter()
        .enumerate()
        .map(|(k, &e)| Cand {
            index: e,
            class: class_of(at.codes[usize::from(e)]),
            v: all[k],
            even: even[k],
            odd: odd[k],
            sig: spec
                .signals
                .then(|| super::signals::after(t, seed, live, e, &spec.playouts)),
        })
        .collect();
    Ok(Row {
        seed: at.game.seed,
        rotation: at.game.rotation,
        arm: at.arm,
        seat: live.dec.answerer,
        k: live.decisions,
        turn: live.g.turn_plan.turn_no,
        class: class_key(live),
        worlds: j.worlds.len() as u32,
        reference,
        proposals,
        regret: j.regret(0, reference),
        cands,
    })
}
