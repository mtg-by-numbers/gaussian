//! `gx-core::control::replace::entry::price::joint`: the prices of several permanents that enter at once
//! (CR 614.12b): a player may not pay for one with what makes the price of another unpayable.
//!
//! Only a price that is no choice can be made so: one the player may decline is not offered when it can't be
//! paid. An object is offered for a price when it, the rest of that price and every other price of that player
//! that is no choice can be paid with different objects. Those that can't all be paid anyhow bind nobody: the
//! most of them that can, in the order of the batch, are kept payable.
//!
//! Design: [07-replacement.md](../../../../../../../docs/hld/07-replacement.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::Buffer;

use super::{Ctx, FrameRef, GameStore, Off, Price, StepError, WORDS, frame_row, of, offered};

/// The most prices looked at together, and the most objects they take.
const PRICES: usize = 8;
const UNITS: usize = 24;

/// A set of slots.
type Slots = [u64; WORDS];

/// What one price still takes: `n` of the slots in `open`.
#[derive(Clone, Copy)]
struct Want {
    open: Slots,
    n: usize,
}

/// The prices looked at together, the one asked first.
struct Wants {
    all: [Want; PRICES],
    len: usize,
}

impl Wants {
    /// What may pay object `u`, counted over all the prices.
    fn open_to(&self, u: usize) -> Option<&Slots> {
        let mut u = u;
        for w in self.all.iter().take(self.len) {
            if u < w.n {
                return Some(&w.open);
            }
            u -= w.n;
        }
        None
    }

    /// Whether all of them can be paid with different objects, `without` one slot.
    fn fit(&self, without: Option<usize>) -> bool {
        let units = self.all.iter().take(self.len).map(|w| w.n).sum::<usize>();
        let mut taken = [None; UNITS];
        units <= UNITS
            && (0..units).all(|u| {
                let mut seen = [0; WORDS];
                if let Some(s) = without {
                    put(&mut seen, s, true);
                }
                self.place(u, &mut taken, &mut seen)
            })
    }

    /// Finds a slot for object `u`, moving those placed before to others where that helps.
    fn place(&self, u: usize, taken: &mut [Option<usize>; UNITS], seen: &mut Slots) -> bool {
        let Some(open) = self.open_to(u) else {
            return false;
        };
        for s in (0..64 * WORDS).filter(|&s| has(open, s)) {
            if has(seen, s) {
                continue;
            }
            put(seen, s, true);
            let by = taken.iter().position(|&t| t == Some(s));
            if by.is_none_or(|v| self.place(v, taken, seen)) {
                if let Some(t) = taken.get_mut(u) {
                    *t = Some(s);
                }
                return true;
            }
        }
        false
    }
}

fn has(w: &Slots, s: usize) -> bool {
    w.get(s / 64).is_some_and(|x| x >> (s % 64) & 1 != 0)
}

fn put(w: &mut Slots, s: usize, on: bool) {
    if let Some(x) = w.get_mut(s / 64) {
        *x = *x & !(1 << (s % 64)) | u64::from(on) << (s % 64);
    }
}

/// Takes out of `open`, what `seat` may take for the `need` objects the price `p` of row `row` still asks, each
/// that another price can't spare, and counts what is left; `None` when there is no such price. With one, the
/// objects are picked one at a time: two can each be spared and not both.
pub(super) fn spare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (row, seat): (usize, u8),
    (p, need): (&Price, usize),
    open: &mut Slots,
) -> Result<Option<usize>, StepError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 614.12b): wrong, it takes what the other needs.
    if !p.part.part().gives() || gx_state::mutant::on("enter-price-starves-the-other") {
        return Ok(None);
    }
    let own = |n| Want { open: *open, n };
    let mut wants = Wants {
        all: [own(if p.must { need } else { 0 }); PRICES],
        len: 1,
    };
    let k = cx.read(f.at as usize + Off::at(G::SLOTS).count(), 2) as usize;
    for i in (0..k).filter(|&i| i != row) {
        let Some(w) = want_of(cx, f, i, seat)? else {
            continue;
        };
        let Some(to) = wants.all.get_mut(wants.len) else {
            break;
        };
        *to = w;
        wants.len += 1;
        if !wants.fit(None) {
            wants.len -= 1;
        }
    }
    if wants.len == 1 {
        return Ok(None);
    }
    if let Some(w) = wants.all.first_mut() {
        w.n = need.saturating_sub(1);
    }
    for s in 0..64 * WORDS {
        if has(open, s) && !wants.fit(Some(s)) {
            put(open, s, false);
        }
    }
    Ok(Some(open.iter().map(|w| w.count_ones() as usize).sum()))
}

/// What the price of the mark at row `i` still takes, when it waits, is `seat`'s and is no choice.
fn want_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    i: usize,
    seat: u8,
) -> Result<Option<Want>, StepError>
where
    G::Derived: Buffer,
{
    let ev = frame_row(cx, f, &Off::at(G::SLOTS), i);
    if super::super::asks(&ev, false) != Some(crate::chosen::ENTER_PRICE_LINK) {
        return Ok(None);
    }
    let q = of(cx, f, i);
    if !q.must || !q.part.part().gives() || super::super::mark_seat(cx, f, i) != Some(seat) {
        return Ok(None);
    }
    let mut open = [0; WORDS];
    offered(cx, f, (seat, ev.a), &q.part, &mut open)?;
    let n = usize::from(q.part.n).saturating_sub(ev.c() as usize);
    Ok(Some(Want { open, n }))
}
