//! `gx-server::deal`: a fixed deal (17 "Fixed deal"; CR 103.1, 103.3, 103.5).
//!
//! A table created with a [`Deal`] runs every transition with [`Dealt`]
//! instead of the store generator. `Dealt` is a `Tape`-flagged chance
//! source: the toss result is the deal's `toss`, the shuffle of each live
//! seat's library (one per seat in seat order, as the deal shuffles) is the
//! permutation that turns the library as created into the library the deal
//! names, and every later result comes from a generator seeded by the
//! deal's `seed`. Each result is recorded in its event, so the fold and a
//! replay never read a generator for them.

use gx_state::event::{Purpose, SourceFlag};
use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};

use gx_core::control::game::{self, Options};
use gx_core::control::{Ctx, Env, Outcome, StepError, apply, step};
use gx_state::journal::Full;

use crate::record::Collect;
use crate::session::{Dv, N, St};

/// Cards in one library at most (`table::DECK_MAX`).
pub const LIB_MAX: usize = 100;

/// A fixed deal, by card id: what a `create` message's `deal` names.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Deal {
    /// The seed of the generator behind every result after the deal.
    pub seed: u64,
    /// The seat that wins the random result (CR 103.1).
    pub toss: u8,
    /// Each seat's library, top first: its deck less its commanders, as a
    /// multiset, in the order the seat draws it.
    pub libraries: Vec<Vec<u16>>,
}

/// A chance source that plays a [`Deal`].
#[derive(Clone, Debug)]
pub struct Dealt {
    toss: u32,
    perms: [[u16; LIB_MAX]; N],
    lens: [usize; N],
    live: u8,
    dealt_n: usize,
    rng: Rng,
}

/// The `k`-th set bit index of `mask` (0-based), or `None` if fewer than `k + 1` bits are set.
fn nth_live(mask: u8, k: usize) -> Option<usize> {
    let mut seen = 0usize;
    for s in 0..N {
        if mask & (1u8 << s) != 0 {
            if seen == k {
                return Some(s);
            }
            seen += 1;
        }
    }
    None
}

fn label(names: &[String], id: u16) -> String {
    match names.get(usize::from(id).wrapping_sub(1)) {
        Some(n) if !n.is_empty() => format!("{n:?}"),
        _ => format!("card #{id}"),
    }
}

/// The permutation (`order[k]` is the old position of the card now at `k`,
/// CR 701.24a) that turns `deck` into `library`, or the first card of
/// `library` that `deck` cannot supply.
pub fn permutation(deck: &[u16], library: &[u16]) -> Result<Vec<u16>, Result<u16, usize>> {
    if deck.len() != library.len() {
        return Err(Err(deck.len()));
    }
    let mut used = vec![false; deck.len()];
    let mut order = Vec::with_capacity(deck.len());
    for &card in library {
        let at = deck
            .iter()
            .enumerate()
            .position(|(j, &d)| d == card && !used.get(j).copied().unwrap_or(true))
            .ok_or(Ok(card))?;
        if let Some(u) = used.get_mut(at) {
            *u = true;
        }
        order.push(u16::try_from(at).map_err(|_| Err(deck.len()))?);
    }
    Ok(order)
}

/// Checks seat `seat`'s library against its deck (less its commanders), in
/// the words of a refusal: the seat and the first card that does not match.
pub fn check_seat(
    seat: usize,
    deck: &[u16],
    library: &[u16],
    names: &[String],
) -> Result<Vec<u16>, String> {
    permutation(deck, library).map_err(|e| match e {
        Ok(card) => format!(
            "deal: seat {seat}: {} is not in the deck less its commanders (or listed too often)",
            label(names, card)
        ),
        Err(n) => {
            let first = deck
                .iter()
                .find(|c| !library.contains(c))
                .map_or(String::from("a card count differs"), |&c| label(names, c));
            format!(
                "deal: seat {seat}: the library has {} cards, the deck less its commanders {n}; first card not listed: {first}",
                library.len()
            )
        }
    })
}

impl Dealt {
    /// A source for `deal` over `decks` (what the session passes to the
    /// engine, top first); refused with the seat and card named.
    pub fn new(deal: &Deal, decks: &[Vec<u16>], names: &[String]) -> Result<Self, String> {
        if deal.libraries.len() != N || decks.len() != N {
            return Err(format!("deal: {N} libraries"));
        }
        if usize::from(deal.toss) >= N {
            return Err(format!("deal: toss is a seat below {N}"));
        }
        let mut perms = [[0u16; LIB_MAX]; N];
        let mut lens = [0usize; N];
        for (s, (deck, lib)) in decks.iter().zip(&deal.libraries).enumerate() {
            if deck.len() > LIB_MAX {
                return Err(format!("deal: seat {s}: more than {LIB_MAX} cards"));
            }
            let p = check_seat(s, deck, lib, names)?;
            if let (Some(row), Some(l)) = (perms.get_mut(s), lens.get_mut(s)) {
                for (o, &v) in row.iter_mut().zip(&p) {
                    *o = v;
                }
                *l = p.len();
            }
        }
        Ok(Self {
            toss: u32::from(deal.toss),
            perms,
            lens,
            live: ((1u16 << N) - 1) as u8,
            dealt_n: 0,
            rng: Rng::new(Xoshiro256::from_seed(deal.seed)),
        })
    }

    /// Whether no opening deal shuffle has been served yet.
    pub fn dealing(&self) -> bool {
        self.dealt_n == 0
    }

    /// Marks `seat` as having left before the opening deal shuffles begin
    /// (CR 103.1, 800.4a). Ignored once the deal has started.
    pub fn leave(&mut self, seat: u8) {
        if self.dealing() && usize::from(seat) < N {
            self.live &= !(1u8 << seat);
        }
    }
}

impl ChanceSource for Dealt {
    const FLAG: SourceFlag = SourceFlag::Tape;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        if purpose == Purpose::Seating && self.dealt_n == 0 && self.toss < bound {
            // The toss is asked once, before any shuffle.
            return Ok(self.toss);
        }
        self.rng.chance(purpose, bound)
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        // One stored permutation per seat still live at the deal, in seat
        // order; every later shuffle (mulligans, in-game) draws from `seed`.
        let total = self.live.count_ones() as usize;
        if self.dealt_n >= total {
            return self.rng.shuffle(order);
        }
        let draw = self.dealt_n;
        self.dealt_n += 1;
        let Some(seat) = nth_live(self.live, draw) else {
            return Err(ChanceError::BadResult { draw: draw as u32 });
        };
        let (Some(row), Some(&len)) = (self.perms.get(seat), self.lens.get(seat)) else {
            return Err(ChanceError::BadResult { draw: draw as u32 });
        };
        if len != order.len() {
            return Err(ChanceError::BadResult { draw: draw as u32 });
        }
        for (o, &v) in order.iter_mut().zip(row) {
            *o = v;
        }
        Ok(())
    }
}

/// The game's start: the choosing or the drawing variant, with or without
/// commanders (CR 103.1, 903.6).
pub(crate) fn begin<C: ChanceSource>(
    cx: &mut Ctx<'_, '_, Full, Collect, St, C>,
    setup: &game::Setup<'_>,
    lists: &[&[u16]],
    options: Options,
    cmdr: bool,
    ask: bool,
) -> Result<(), StepError> {
    match (cmdr, ask) {
        (true, true) => gx_core::control::commander::start_choosing(cx, setup, lists, options),
        (true, false) => gx_core::control::commander::start_with(cx, setup, lists, options),
        (false, true) => game::start_choosing(cx, setup, options),
        (false, false) => game::start_with(cx, setup, options),
    }
}

/// One engine transition over chance source `C`: `step`, or `apply` of
/// `(tag, index)`.
pub(crate) fn transition<C: ChanceSource>(
    g: &mut St,
    d: &mut Dv,
    log: &mut Collect,
    env: &mut Env<'_, C>,
    answer: Option<(u32, u16)>,
) -> Result<Outcome, StepError> {
    match answer {
        None => step::<Full, Collect, St, C>(g, d, log, env),
        Some((tag, i)) => apply::<Full, Collect, St, C>(g, d, log, env, tag, i),
    }
}
