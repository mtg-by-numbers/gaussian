//! `gx-search::tree::macros`: whole attack and block declarations as single
//! tree edges.
//!
//! gaussian poses one decision per attacker or blocker (D16,
//! `docs/hld/10-combat.md`), so a tree edge per creature would multiply the
//! tree's depth. At the first decision of a declaration (CR 508.1, 509.1;
//! `walk::searched`) the candidates are three macro variants instead:
//!
//! - [`Variant::Base`]: the base policy answers every decision of the
//!   declaration;
//! - [`Variant::None`]: `DONE` at once; unavailable when the list has no
//!   `DONE` (an attack requirement, CR 508.1d);
//! - [`Variant::All`], attackers only: at each step the first listed attack
//!   whose defender is the live opponent with the lowest life (ties: the
//!   lowest seat relative to the attacker), then `DONE` when none is left.
//!
//! With `Config::attack_focus`, an attack declaration also offers
//! [`Variant::At1`] to [`Variant::At3`]: the base policy's attackers, each at
//! the opponent `k` seats after the answering seat. The base chooses who
//! attacks and when to stop; the variant only moves the target, and a
//! creature whose attack at that seat is not listed keeps the base's
//! (CR 508.1d). Such a variant asks the base at every step
//! ([`needs_base`]).
//!
//! A cast's payment plans are macro edges too ([`super::pay`],
//! `Config::payment_plans`): [`Variant::Plan`] names one, and which plan is
//! meant comes from the edge key's signature (bits 8-23), not from the
//! variant; its step rule is [`super::pay::plan_step`].
//!
//! A variant is available when its first step is legal in the world at hand.
//! A step that fails part-way is finished by the base policy and counted
//! (`macro_failed`). [`macro_step`] is the one rule, so a driver that plays a
//! chosen variant after the first step follows exactly what the search did.

use gx_core::control::{Decision, DecisionKind};
use gx_core::legal::operand::{Action, Ref, decode};

use crate::determinise::St;
use crate::sim::{SEATS, leaf};

use super::key::{Cand, Cands, EdgeKey, MACRO, OBJ_NONE, rel};

/// A declaration's macro variant; its value is its key's aux byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Variant {
    /// The base policy declares.
    Base = 0,
    /// Declare nothing.
    None = 1,
    /// Every attacker the rule finds, at the weakest live opponent.
    All = 2,
    /// A cast's payment plan ([`super::pay`]); the key's signature names
    /// which plan, and [`super::pay::plan_step`] plays it.
    Plan = 3,
    /// The base's attackers at the opponent 1 seat after the answerer.
    At1 = 4,
    /// The base's attackers at the opponent 2 seats after the answerer.
    At2 = 5,
    /// The base's attackers at the opponent 3 seats after the answerer.
    At3 = 6,
}

/// The attack-focus variants, nearest seat first.
pub const FOCUS: [Variant; 3] = [Variant::At1, Variant::At2, Variant::At3];

impl Variant {
    /// The seats after the answering seat an attack-focus variant aims at.
    pub const fn focus(self) -> Option<u8> {
        match self {
            Variant::At1 => Some(1),
            Variant::At2 => Some(2),
            Variant::At3 => Some(3),
            _ => None,
        }
    }
}

/// Whether `v`'s step rule reads the base policy's answer at every step, so a
/// driver that plays `v` must pass it to [`macro_step`] (not [`NO_STEP`]).
pub const fn needs_base(v: Variant) -> bool {
    v.focus().is_some()
}

/// [`macro_step`]'s answer when the variant has no legal step here.
pub const NO_STEP: u16 = u16::MAX;

/// Whether `dec` is a declaration decision.
pub fn declaration(dec: &Decision) -> bool {
    matches!(
        dec.kind,
        DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers
    )
}

/// The key of `v` at a declaration of `dec.answerer`, searched by `searching`.
pub const fn macro_key(dec: &Decision, searching: u8, v: Variant) -> EdgeKey {
    EdgeKey::pack(
        dec.kind as u8,
        rel(dec.answerer, searching),
        MACRO,
        OBJ_NONE,
        0,
        v as u8,
    )
}

/// The defender [`Variant::All`] attacks: the live opponent of `seat` with the
/// lowest life, ties to the lowest seat relative to `seat`.
fn weakest(g: &St, seat: u8) -> Option<u8> {
    let live = leaf::live(g);
    let mut best: Option<(i32, u8)> = None;
    for k in 1..SEATS as u8 {
        let s = (seat + k) % SEATS as u8;
        if live & (1 << s) == 0 {
            continue;
        }
        let life = g.seats[usize::from(s)].life;
        if best.is_none_or(|(l, _)| life < l) {
            best = Some((life, s));
        }
    }
    best.map(|(_, s)| s)
}

/// The first listed `DONE` (never an abandon).
fn done(codes: &[u32]) -> Option<u16> {
    codes
        .iter()
        .position(|&c| decode(c) == Action::Done)
        .map(|i| i as u16)
}

/// The attack-focus rule: the listed attack of the base's creature at seat
/// `to` when there is one, else the base's own step.
fn refocus(codes: &[u32], base: u16, to: u8) -> Option<u16> {
    let b = *codes.get(usize::from(base))?;
    let Action::Attack { slot, .. } = decode(b) else {
        return Some(base);
    };
    let moved = codes.iter().position(|&c| {
        matches!(decode(c), Action::Attack { slot: s, target: Ref::Seat(t) }
            if s == slot && t == to)
    });
    Some(moved.map_or(base, |i| i as u16))
}

/// The code index `v` plays at declaration decision `dec` in `g`, given the
/// base policy's answer `base` there, or [`NO_STEP`] when the variant has no
/// legal step.
pub fn macro_step(v: Variant, g: &St, dec: &Decision, codes: &[u32], base: u16) -> u16 {
    let step = match v {
        Variant::Base => Some(base).filter(|&b| usize::from(b) < codes.len()),
        Variant::None => done(codes),
        Variant::All if dec.kind == DecisionKind::DeclareAttackers => {
            let to = weakest(g, dec.answerer);
            codes
                .iter()
                .position(|&c| {
                    matches!(decode(c), Action::Attack { target: Ref::Seat(t), .. }
                        if Some(t) == to)
                })
                .map(|i| i as u16)
                .or_else(|| done(codes))
        }
        Variant::At1 | Variant::At2 | Variant::At3
            if dec.kind == DecisionKind::DeclareAttackers =>
        {
            let to = v.focus().map(|k| (dec.answerer + k) % SEATS as u8);
            let live = leaf::live(g);
            match to {
                Some(t) if live & (1 << t) != 0 => refocus(codes, base, t),
                _ => Some(base).filter(|&b| usize::from(b) < codes.len()),
            }
        }
        Variant::All | Variant::Plan | Variant::At1 | Variant::At2 | Variant::At3 => None,
    };
    step.unwrap_or(NO_STEP)
}

/// The macro candidates at the first decision of a declaration, in key order
/// (`Base` first): each variant whose first step is legal here.
pub fn macro_candidates(
    g: &St,
    dec: &Decision,
    searching: u8,
    codes: &[u32],
    base: u16,
    cap: usize,
) -> Cands {
    macro_candidates_for(g, dec, codes, (searching, base), (cap, false))
}

/// [`macro_candidates`] with `(searching, base)` and `(cap, focus)`, and the
/// attack-focus variants when `focus`: each
/// whose seat is live and whose first step is a listed attack that differs
/// from every candidate before it, so no two candidates share a first code.
pub fn macro_candidates_for(
    g: &St,
    dec: &Decision,
    codes: &[u32],
    (searching, base): (u8, u16),
    (cap, focus): (usize, bool),
) -> Cands {
    let mut out = Cands::default();
    let base_attacks = focus
        && dec.kind == DecisionKind::DeclareAttackers
        && codes
            .get(usize::from(base))
            .is_some_and(|&c| matches!(decode(c), Action::Attack { .. }));
    let live = leaf::live(g);
    let list: &[Variant] = if base_attacks {
        &[
            Variant::Base,
            Variant::None,
            Variant::All,
            Variant::At1,
            Variant::At2,
            Variant::At3,
        ]
    } else {
        &[Variant::Base, Variant::None, Variant::All]
    };
    for &v in list {
        if v.focus().is_some_and(|k| {
            let t = (dec.answerer + k) % SEATS as u8;
            live & (1 << t) == 0
        }) {
            continue;
        }
        if usize::from(out.n) >= cap.max(1) {
            out.cut += 1;
            continue;
        }
        let step = macro_step(v, g, dec, codes, base);
        if step == NO_STEP {
            continue;
        }
        let shared = out.c[..usize::from(out.n)].iter().any(|c| c.code == step);
        if v.focus().is_some() && (shared || !focus_moved(codes, base, step)) {
            continue;
        }
        out.c[usize::from(out.n)] = Cand {
            key: macro_key(dec, searching, v),
            code: step,
            variant: Some(v),
        };
        out.n += 1;
    }
    out
}

/// Whether `step` is an attack at a seat other than the base's first target.
fn focus_moved(codes: &[u32], base: u16, step: u16) -> bool {
    let at = |i: u16| match codes.get(usize::from(i)).map(|&c| decode(c)) {
        Some(Action::Attack { target, .. }) => Some(target),
        _ => None,
    };
    at(step).is_some() && at(step) != at(base)
}
