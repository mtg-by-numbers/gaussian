//! `gx-search::determinise::answers`: what the other players may have chosen secretly (CR 101.4).
//!
//! Design: [12-state-blob.md](../../../../docs/hld/12-state-blob.md) ("Redact").

use gx_core::control::choose::role::{SecretOf, is_secret, secret_of};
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

/// Gives each answer of `g` that `seat` doesn't know one that its question offers: a word, a player who may be chosen
/// (CR 701.38b), or a number, from 0 up to the highest life total, at most the largest there is. The one place where a
/// world gets such answers: whoever deals one asks it, with the program, when the redeal [has any](super::Redeal::has_secrets).
/// It reads what `seat` may see alone: the text, the rows and whose they are, not their values.
pub fn draw_answers(g: &mut St, prog: &dyn Program, seat: u8, ws: u64) {
    let r = g.regions();
    let bound = bound(r.seats.iter().map(|s| s.life));
    let known = secret::known(r.seat_facts, seat);
    let left = core::mem::offset_of!(gx_state::store::d13_multiplayer::SeatHeader, left);
    let left = r.header.seat_fields.get(left).copied().unwrap_or(0);
    let live = ((1u16 << r.n) - 1) as u8 & !left;
    let stack = (&*r.frames, r.control.used, r.control.top);
    let mut rng = Xoshiro256::from_seed(seed::child(ws, ANSWERS));
    let rows = r
        .links
        .iter_mut()
        .filter(|l| l.link == SECRET_LINK && l.owner != 0);
    for l in rows.filter(|l| secret::hidden(l.value, known)) {
        let answer = match secret_of(prog, stack, r.slots, l.owner) {
            Some(SecretOf::Numbers(lo, hi)) if lo != 0 => {
                u16::from(lo) + rng.below(u32::from(hi - lo) + 1) as u16
            }
            Some(SecretOf::Seats { others }) => {
                let own = u8::from(others) << secret::seat(l.value);
                let mut rest = live & !own;
                for _ in 0..rng.below(rest.count_ones().max(1)) {
                    rest &= rest - 1;
                }
                u16::from(rest.isolate_lowest_one())
            }
            _ => rng.below(bound) as u16,
        };
        l.value = secret::covered(l.value) | answer;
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
    let n = u32::try_from(n).unwrap_or(1);
    // A word, a player or a number of few is any of those offered; one from 0 up is as in [`draw_answers`].
    let of = if n <= u32::from(gx_prog::op::NUMBER_MOST) + 1 {
        n.max(1)
    } else {
        bound.min(n)
    };
    Some(Xoshiro256::from_seed(seed::child(at, ANSWERS)).below(of) as u16)
}
