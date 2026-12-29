//! The replacement effects an object was given (CR 113.10, 614.1a): the definitions of the statics in its
//! layer-6 grants ([`crate::chars::granted_routines`]). "Loses all abilities" takes those given before it out
//! of the grants (CR 613.1f, 613.7), and its own definitions besides, so neither is asked for here.
//!
//! Cost: a program that gives none ([`Program::gives_replacement`]) answers one flag test a refresh, and so
//! does a game while no object has a grant, with one read of the pool's header more; no slot is looked at then.

use super::{Build, NIL, ReplDef, entry_of};
use crate::ce::part::Program;
use crate::chars;
use crate::derive::DeriveError;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};

/// The grants of a game in which some object may have been given a replacement effect.
#[derive(Clone, Copy)]
pub struct Given<'a> {
    prog: &'a dyn Program,
    spill: &'a [u8],
    chars: &'a [u8],
    bf: u8,
}

impl<'a> Given<'a> {
    /// `None` when no object can have one now.
    #[inline]
    pub fn of(
        prog: &'a dyn Program,
        (chars, spill): (&'a [u8], &'a [u8]),
        n: usize,
    ) -> Option<Self> {
        (prog.gives_replacement() && chars::granted_high_water(spill) != 0).then(|| Self {
            prog,
            spill,
            chars,
            bf: zone::battlefield(n),
        })
    }

    /// The definitions the permanent `slot` at `si` was given, oldest grant first.
    pub fn defs(self, slot: &Slot, si: usize) -> impl Iterator<Item = ReplDef> + use<'a> {
        let there = slot.zone == self.bf && slot.status & status::PHASED_OUT == 0;
        let (head, count) = match there && !gx_state::mutant::on("given-replacement-dropped") {
            true => chars::grants_at(self.chars, si),
            false => (0, 0),
        };
        chars::granted_routines(self.spill, head, count)
            .filter_map(move |r| self.prog.granted_static(r))
            .flat_map(|g| g.repl.iter().copied())
    }
}

/// [`Given::defs`], none for `None`.
#[inline]
pub fn defs<'a>(
    given: Option<Given<'a>>,
    slot: &Slot,
    si: usize,
) -> impl Iterator<Item = ReplDef> + use<'a> {
    given.map(|g| g.defs(slot, si)).into_iter().flatten()
}

/// Whether slot `si` was given one.
#[inline]
pub(super) fn here(given: Option<Given<'_>>, slot: &Slot, si: usize) -> bool {
    given.is_some_and(|g| some(g, slot, si))
}

#[cold]
#[inline(never)]
fn some(g: Given<'_>, slot: &Slot, si: usize) -> bool {
    g.defs(slot, si).next().is_some()
}

/// Adds the entries of slot `si`, whose object is `src`.
#[inline]
pub(super) fn add(
    b: &mut Build<'_>,
    given: Option<Given<'_>>,
    (slot, si, src): (&Slot, usize, u32),
) -> Result<(), DeriveError> {
    given.map_or(Ok(()), |g| put(b, g, (slot, si, src)))
}

#[cold]
#[inline(never)]
fn put(
    b: &mut Build<'_>,
    g: Given<'_>,
    (slot, si, src): (&Slot, usize, u32),
) -> Result<(), DeriveError> {
    for def in g.defs(slot, si) {
        b.add(&entry_of(&def, src, NIL), def.zq, Some(si))?;
    }
    Ok(())
}
