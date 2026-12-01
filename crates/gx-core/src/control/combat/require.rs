//! `gx-core::control::combat::require`: attack requirements (CR 508.1d) and
//! goad (CR 701.15), the reader the declare-attackers frame asks.
//!
//! A requirement is a bit of the object's `chars` entry, set by the layer
//! walk's last sweep like the restrictions (`ch_flag::MUST_ATTACK`: "attacks
//! each combat if able"). A goad is a rule part with `p == 1` made into an
//! effect record lasting until its controller's next turn (CR 701.15a): the
//! record's controller is the goading player, its scope the goaded creature,
//! so several goaders are several records, each ending at its own goader's
//! turn (CR 701.15c; a repeat by one goader counts once, 701.15d). A goaded creature has two requirements per goad: it attacks (508.1d)
//! and it attacks a player other than that goader (701.15b).
//!
//! The declaration is one `ATTACK` at a time in slot order, so the maximum
//! rule (508.1d, "obey as many requirements as possible") reads: while a
//! candidate with a requirement stands at or after the cursor, no later slot
//! is offered and `DONE` is not (the requirement would be dropped while it
//! can be obeyed), and a goaded candidate is offered only the targets that
//! obey the most goads (a seat's goad is obeyed by every target but that
//! seat; a planeswalker is no player and obeys none).
//!
//! Attack costs (508.1g to 508.1j) are not built, so no requirement is ever
//! made unaffordable (508.1d); with no costs, restrictions the same frame
//! already holds (`rule::may_attack`) are the only thing that makes a
//! creature unable.
//!
//! Cost: a flag read per candidate when the program has a rule; a scan of
//! the effect records only for a creature with the requirement.

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::Op;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;

use super::{TARGET_OBJ, Unit};
use crate::control::{Ctx, GameStore};

/// A rule part's `p` that marks a goad (CR 701.15).
pub const GOAD: i16 = 1;

/// Seats a goad can name.
const SEATS: usize = 8;

/// Whether creature `u` attacks each combat if able (CR 508.1d).
#[inline]
pub(super) fn must_attack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
) -> bool {
    if !cx.env.derive.prog.has_rules() {
        return false;
    }
    let v = cx.d.view();
    chars::get(&v, usize::from(u.obj.slot)).is_some_and(|e| e.flags & ch_flag::MUST_ATTACK != 0)
}

/// Which targets a required attacker may be sent at: the ones that obey the
/// most goads on it (CR 701.15b, 508.1d).
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Pref {
    /// Goads held, per goading seat.
    goads: [u8; SEATS],
    /// Goads held in all.
    total: u8,
    /// The most goads any live player target obeys.
    best: u8,
}

impl Pref {
    /// Whether attacking `t` (a seat, or [`TARGET_OBJ`] and a slot) obeys as
    /// many goads as any target does.
    pub(super) fn allows(&self, t: u32) -> bool {
        if self.total == 0 {
            return true;
        }
        let obeyed = if t < TARGET_OBJ {
            self.total - self.goads.get(t as usize).copied().unwrap_or(0)
        } else {
            0
        };
        obeyed >= self.best
    }
}

/// The preference of required attacker `u` of `seat`: its goads, read from
/// the effect records, against the live opponents.
pub(super) fn pref<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
) -> Pref {
    let mut p = Pref::default();
    let prog = cx.env.derive.prog;
    let me = u.obj.to_u32();
    {
        let r = cx.g.regions();
        for (k, rec) in r.ce.iter().enumerate() {
            let free = r
                .ce_free
                .get(k / 32)
                .is_some_and(|w| w & (1 << (k % 32)) != 0);
            if free || rec.scope != me {
                continue;
            }
            let goad = prog
                .part(rec.routine, rec.part)
                .is_some_and(|x| x.op == Op::Rule && x.p == GOAD);
            // CR 701.15d: a second goad by the same player adds nothing.
            if goad
                && let Some(c) = p.goads.get_mut(usize::from(rec.controller()))
                && *c == 0
            {
                *c = 1;
                p.total += 1;
            }
        }
    }
    let live = cx.live_mask();
    for s in 0..cx.seats().min(SEATS) {
        if s != usize::from(seat) && live & (1 << s) != 0 {
            let obeyed = p.total - p.goads.get(s).copied().unwrap_or(0);
            p.best = p.best.max(obeyed);
        }
    }
    p
}
