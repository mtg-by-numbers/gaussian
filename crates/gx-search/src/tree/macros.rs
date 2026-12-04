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
        Variant::All | Variant::Plan => None,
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
    let mut out = Cands::default();
    for v in [Variant::Base, Variant::None, Variant::All] {
        if usize::from(out.n) >= cap.max(1) {
            out.cut += 1;
            continue;
        }
        let step = macro_step(v, g, dec, codes, base);
        if step == NO_STEP {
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
