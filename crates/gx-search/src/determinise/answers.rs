//! `gx-search::determinise::answers`: what the other players may have chosen secretly (CR 101.4).
//!
//! Design: [12-state-blob.md](../../../../docs/hld/12-state-blob.md) ("Redact").

use gx_core::control::choose::role::is_secret;
use gx_core::control::{Decision, DecisionKind};
use gx_policy::seed;
use gx_state::event::EmitStore;
use gx_state::event::emit::{SECRET_LINK, secret};
use gx_state::rng::Xoshiro256;
use gx_view::ce::part::Program;

use super::St;

/// The largest number a question offers (`gx_prog::op::ANY_MOST`).
const MOST: i32 = gx_prog::op::ANY_MOST as i32;

/// A stream of its own, so that no card is dealt otherwise in a game without such a choice, nor by one.
const ANSWERS: u64 = u64::from_be_bytes(*b"answers\0");

/// Gives each answer of `g` that `seat` doesn't know a number drawn evenly from 0 to the highest life total, at most
/// the largest there is. It reads what `seat` may see alone: the rows and whose they are, not their values.
pub fn draw_answers(g: &mut St, seat: u8, ws: u64) {
    let r = g.regions();
    let bound = bound(r.seats.iter().map(|s| s.life));
    let known = secret::known(r.seat_facts, seat);
    let mut rng = Xoshiro256::from_seed(seed::child(ws, ANSWERS));
    let rows = r
        .links
        .iter_mut()
        .filter(|l| l.link == SECRET_LINK && l.owner != 0);
    for l in rows.filter(|l| secret::hidden(l.value, known)) {
        l.value = secret::covered(l.value) | rng.below(bound) as u16;
    }
}

/// How many numbers are drawn from, for seats with these life totals.
fn bound(life: impl Iterator<Item = i32>) -> u32 {
    life.max().unwrap_or(0).clamp(0, MOST) as u32 + 1
}

/// The option an opponent of the searching seat takes at the question `dec` for a secret number, of `n` listed from
/// 0; `None` at any other question. A tree has no edge for it: below one, the searching seat would answer as if it
/// knew the number. `at` says which question of the search it is.
pub fn unseen_answer(
    g: &mut St,
    prog: &dyn Program,
    dec: &Decision,
    n: usize,
    at: u64,
) -> Option<u16> {
    let r = g.regions();
    if dec.kind != DecisionKind::Choose
        || !is_secret(prog, r.frames, r.control.used, r.slots, dec.frame)
    {
        return None;
    }
    let bound = bound(r.seats.iter().map(|s| s.life));
    let of = bound.min(u32::try_from(n).unwrap_or(1)).max(1);
    Some(Xoshiro256::from_seed(seed::child(at, ANSWERS)).below(of) as u16)
}
