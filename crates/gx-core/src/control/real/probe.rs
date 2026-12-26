//! `gx-core::control::real::probe`: makes real steps inside every listing of a test run and takes
//! them back (debug builds, `gx_state::mutant::trial`). The listing goes on afterwards with what it
//! holds, so whatever a trial leaves behind shows as another list, another answer or a failed
//! assertion.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md) "Real steps inside a listing".

use gx_state::mutant::trial as switch;
use gx_state::zone;

use super::*;
use crate::legal::{self, Sink};

/// Answers one step is given at most.
const ASKS: usize = 6;
/// Entries of a question's list that the probe chooses among.
const SOME: usize = 3;

/// The counts of [`gx_state::mutant::trial`], by place.
pub mod place {
    /// Trials made.
    pub const TRIALS: usize = 0;
    /// Steps made to their end.
    pub const DONE: usize = 1;
    /// Questions answered.
    pub const ASKED: usize = 2;
    /// Steps whose mana cost the pool does not pay.
    pub const SHORT: usize = 3;
    /// Steps with a random or hidden result.
    pub const UNSEEN: usize = 4;
    /// Steps that cannot be made.
    pub const FAILS: usize = 5;
    /// Steps given up for their length.
    pub const FAR: usize = 6;
    /// Trials the engine had no room for.
    pub const STALLS: usize = 7;
    /// Second steps made after a first.
    pub const SECOND: usize = 8;
    /// A question of a step with an empty list.
    pub const EMPTY: usize = 9;
}

/// Tries every mana ability of `seat`'s permanents, each alone and the first with each other one
/// after it, where the switch is on and the place is one of those that are tried ([`switch::here`]).
pub fn here<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    if !switch::armed() || !switch::here() {
        return Ok(());
    }
    switch::arm(false);
    let r = every(cx, seat);
    switch::arm(true);
    r
}

fn every<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<(), StepError> {
    let mut first: Option<(u16, u8, [u32; ASKS], usize)> = None;
    let mut at = 0;
    while let Some(slot) = nth(cx, at) {
        at += 1;
        for i in 0..u8::MAX {
            let prog = cx.env.derive.prog;
            let Some(ab) = activate::ability_of(cx.g, &*cx.d, prog, slot, i) else {
                break;
            };
            if !ab.mana {
                continue;
            }
            let mut says = [0; ASKS];
            let Some(n) = alone(cx, seat, (slot, i), None, &mut says)? else {
                continue;
            };
            match first {
                None => first = Some((slot, i, says, n)),
                Some(f) => {
                    let mut then = [0; ASKS];
                    if alone(cx, seat, (slot, i), Some(&f), &mut then)?.is_some() {
                        switch::count(place::SECOND);
                    }
                }
            }
        }
    }
    Ok(())
}

/// The permanent at place `at` of the battlefield.
fn nth<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Option<u16> {
    let r = cx.g.regions();
    zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n))
        .get(at)
        .copied()
}

type First = (u16, u8, [u32; ASKS], usize);

/// Makes the step, after `before` if there is one, with an answer more in each trial until it asks
/// nothing; the number of answers when it was made to its end.
fn alone<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, ability): (u16, u8),
    before: Option<&First>,
    says: &mut [u32; ASKS],
) -> Result<Option<usize>, StepError> {
    for n in 0..=ASKS {
        let step = Step {
            slot,
            ability,
            says: says.get(..n).unwrap_or(&[]),
        };
        let none: &[u32] = &[];
        let lead = before.map_or(step, |(slot, ability, says, n)| Step {
            slot: *slot,
            ability: *ability,
            says: says.get(..*n).unwrap_or(none),
        });
        let both = [lead, step];
        let path = if before.is_some() {
            &both[..]
        } else {
            &both[1..]
        };
        let made = trial(cx, seat, path, |cx, went| {
            look(cx, seat);
            (went, next(cx, went, n + at(slot)))
        });
        switch::count(place::TRIALS);
        let (went, code) = match made {
            Ok(m) => m,
            Err(StepError::Stall(_)) => {
                switch::count(place::STALLS);
                return Ok(None);
            }
            Err(e) => return Err(e),
        };
        switch::count(match went {
            Went::Done => place::DONE,
            Went::Asks(_) => place::ASKED,
            Went::Short => place::SHORT,
            Went::Unseen => place::UNSEEN,
            Went::Fails => place::FAILS,
            Went::Far => place::FAR,
        });
        match (went, code) {
            (Went::Done, _) => return Ok(Some(n)),
            (Went::Asks(_), Some(code)) => match says.get_mut(n) {
                Some(s) => *s = code,
                None => return Ok(None),
            },
            (Went::Asks(_), None) => {
                switch::count(place::EMPTY);
                return Ok(None);
            }
            _ => return Ok(None),
        }
    }
    Ok(None)
}

fn at(slot: u16) -> usize {
    usize::from(slot)
}

/// Reads the board as a search does there: every view and the mana `seat` could have. What it leaves in
/// `derived` was made from a board that is gone when the trial ends.
pub fn look<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) {
    for v in aside::VIEWS {
        if cx.pull(v).is_err() {
            return;
        }
    }
    let mut s = crate::mana::Supply::of(crate::mana::pool(cx.g, seat));
    activate::potential_into(cx, seat, &mut s);
}

/// One of the first entries of the list the trial's question has, by `pick`.
pub fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    went: Went,
    pick: usize,
) -> Option<u32> {
    let Went::Asks(ask) = went else { return None };
    let top = cx.top()?;
    let mut buf = [0u32; SOME];
    let mut sink = Sink::head(&mut buf);
    legal::try_enumerate(cx, top, ask.kind, &mut sink).ok()?;
    let n = (sink.count() as usize).min(SOME);
    buf.get(pick.checked_rem(n)?).copied()
}

/// Answers the pending priority decision of frame `at` with the mana ability `code` as [`trial`] makes
/// it, and leaves it made: a test plays on from there and holds the game against the one the
/// player's own answers give.
pub fn made<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, at): (u8, u16),
    code: u32,
    says: &[u32],
) -> Result<Went, StepError> {
    let (slot, ability) = activate::split(legal::arg_of(code));
    cx.answer(at, code)?;
    let step = Step {
        slot,
        ability,
        says,
    };
    steps(cx, seat, &[step])
}

/// The generation of every facet.
pub(super) type Generations = [u32; 64];

/// Reads them, for [`undone_wrongly`].
pub(super) fn generations<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Generations {
    let mut gens = [0; 64];
    if switch::wrong().is_some() {
        let d = cx.d.regions();
        for (bit, g) in gens.iter_mut().enumerate() {
            *g = d.generation(bit);
        }
    }
    gens
}

/// Takes a trial back in the wrong way a test asks for, and says whether it did.
pub(super) fn undone_wrongly<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    m: Guard,
    gens: &Generations,
) -> Result<bool, StepError> {
    let Some(how) = switch::wrong() else {
        return Ok(false);
    };
    if how == switch::Wrong::KeepsAll {
        gx_state::event::commit_guard::<J, L, G>(cx.g, cx.log, m)
            .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
        return Ok(true);
    }
    undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
    if how == switch::Wrong::RestoresAll {
        let mut d = cx.d.regions();
        for (bit, &g) in gens.iter().enumerate() {
            d.put_back_wrongly(bit, g);
        }
    }
    Ok(true)
}
