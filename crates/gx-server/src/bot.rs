//! `gx-server::bot`: bot seats that play from the wire messages alone.
//!
//! A bot reads the same `decision` line a person's client reads and answers
//! with one option id, so a bot seat exercises the protocol end to end.
//!
//! - [`Policy::Fixed`] is the bench driver's fixed policy
//!   (`gx-bench::real_game`): keep; play a land at the first precombat-main
//!   priority of its own turn with an empty stack (CR 116.2a, 305.1), cast
//!   the first castable spell at its postcombat-main priority with an empty
//!   stack, pass otherwise; pay from the mana window in listed order; target
//!   an opponent seat, then an object an opponent owns; attack with
//!   everything, block nothing. Played over the wire it gives the driver's
//!   game exactly.
//! - [`Policy::Random`] picks a listed option uniformly, from its own
//!   seeded generator (deterministic per seed and seat).
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_core::control::step::id as stepid;
use gx_state::rng::Xoshiro256;

use crate::session::Answer;
use crate::wire::{Ask, Opt};

/// A bot's policy and its own memory.
#[derive(Clone, Debug)]
pub enum Policy {
    /// The bench driver's policy; the turn of each seat's last land.
    Fixed {
        /// The turn this bot last played a land in.
        land_turn: Option<i64>,
    },
    /// Uniform over the listed options.
    Random(Xoshiro256),
}

impl Policy {
    /// The fixed policy.
    pub fn fixed() -> Self {
        Policy::Fixed { land_turn: None }
    }

    /// The random policy, seeded by `seed` and `seat`.
    pub fn random(seed: u64, seat: u8) -> Self {
        Policy::Random(Xoshiro256::from_seed(
            seed ^ (u64::from(seat) + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15),
        ))
    }

    /// The policy named `name` (`fixed` or `random`).
    pub fn named(name: &str, seed: u64, seat: u8) -> Option<Self> {
        match name {
            "fixed" => Some(Self::fixed()),
            "random" => Some(Self::random(seed, seat)),
            _ => None,
        }
    }

    /// The answer to `ask`.
    pub fn choose(&mut self, ask: &Ask) -> Answer {
        let i = match self {
            Policy::Fixed { land_turn } => fixed(land_turn, ask),
            Policy::Random(r) => {
                let n = ask.options.len().max(1) as u64;
                (r.next_u64() % n) as usize
            }
        };
        let id = ask
            .options
            .get(i)
            .or(ask.options.first())
            .map_or(0, |o| o.id);
        Answer {
            tag: ask.tag,
            ids: vec![id],
        }
    }
}

fn find(o: &[Opt], act: &str) -> Option<usize> {
    o.iter().position(|x| x.act == act)
}

/// The fixed policy's index into `ask.options` (the driver's `choose`).
fn fixed(land_turn: &mut Option<i64>, ask: &Ask) -> usize {
    let o = &ask.options;
    match ask.kind.as_str() {
        "mulligan" => find(o, "keep").unwrap_or(0),
        "priority" => priority(land_turn, ask),
        "declare_attackers" => find(o, "attack").or(find(o, "done")).unwrap_or(0),
        "declare_blockers" => find(o, "done").unwrap_or(0),
        "choose" => find(o, "done")
            .or(find(o, "mana"))
            .unwrap_or_else(|| target(ask)),
        _ => 0,
    }
}

fn priority(land_turn: &mut Option<i64>, ask: &Ask) -> usize {
    let mine = i64::from(ask.seat) == ask.active && ask.stack == 0;
    if mine && ask.step == i64::from(stepid::MAIN1) && *land_turn != Some(ask.turn) {
        *land_turn = Some(ask.turn);
        find(&ask.options, "play_land").unwrap_or(0)
    } else if mine && ask.step == i64::from(stepid::MAIN2) {
        find(&ask.options, "cast").unwrap_or(0)
    } else {
        0
    }
}

/// A target: an opponent seat, then an object an opponent owns.
fn target(ask: &Ask) -> usize {
    let seat = i64::from(ask.seat);
    let choose = |x: &&Opt| x.act == "choose";
    let opp_seat = ask
        .options
        .iter()
        .position(|x| choose(&x) && x.n.is_some_and(|n| n < 16 && n != seat));
    let opp_obj = || {
        ask.options.iter().position(|x| {
            choose(&x) && x.n.is_some_and(|n| n >= 16 && n - 16 < 0xffff) && x.own != Some(seat)
        })
    };
    opp_seat.or_else(opp_obj).unwrap_or(0)
}
