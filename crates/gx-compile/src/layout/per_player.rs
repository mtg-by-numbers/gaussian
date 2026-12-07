//! `gx-compile::layout::per_player`: the targets of a word announced once for
//! each opponent (CR 115.1c, "for each opponent, up to one target ... that
//! player controls") as the row's target specs.
//!
//! The front lowers the word as one `UpTo(base, 0)` target for each seat that
//! may be an opponent, the last of `Body::targets`, and keeps the word in
//! `Body::per_player` (the slot of the first and its form). Each target is
//! optional and none continues another (`upto::mask`), so the announcement
//! lists `DONE` or a candidate at each. This adds the one thing the word
//! says that the filter cannot: target `j` of the word is controlled by the
//! `j`th opponent in seat order (`atom::NTH_OPPONENT`), so a seat that is no
//! opponent in this game leaves its target with no candidate.
//!
//! Cost: one pass over the word at compile time; nothing at run time.

use gx_ir::effect::{Body, TargetForm};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_prog::filter::{Atom, MAX_ATOMS, atom, cmp};
use gx_prog::spell;

use crate::filter::Refusal;

/// The most targets one word has: six opponents (seven seats).
const MAX_WORD: usize = 6;
/// The refusal of a word that is not the shape the front lowers.
const SHAPE: &str = "compile:per player target";

/// Adds the seat test to each target of `b`'s per-opponent word in `out`, the
/// row's targets for `b.targets` (a body with no word is left as it is).
pub(super) fn patch(b: &Body, out: &mut [spell::Target]) -> Result<(), Refusal> {
    let Some((at, form)) = &b.per_player else {
        return Ok(());
    };
    let TargetForm::PerPlayer {
        spec,
        players,
        min: 0,
        max: 1,
    } = form
    else {
        return Err(SHAPE.into());
    };
    let at = usize::from(*at);
    let tail = b.targets.get(at..).unwrap_or(&[]);
    let one = |t: &gx_ir::effect::Target| {
        t.filter == spec.filter
            && t.players == spec.players
            && super::upto::plain(t.kind) == spec.kind
            && matches!(t.kind, gx_ir::effect::TargetKind::UpTo(..))
    };
    if *players != PlayerSet::Opponents(PlayerRef::You)
        || !(1..=MAX_WORD).contains(&tail.len())
        || out.len() != b.targets.len()
        || !tail.iter().all(one)
    {
        return Err(SHAPE.into());
    }
    for (j, t) in out[at..].iter_mut().enumerate() {
        if crate::toggle::on("per-opponent-seat-dropped") {
            continue;
        }
        let f = &mut t.filter;
        if usize::from(f.atoms_n) >= MAX_ATOMS {
            return Err(SHAPE.into());
        }
        f.atoms[usize::from(f.atoms_n)] = Atom {
            kind: atom::NTH_OPPONENT,
            cmp: cmp::EQ,
            value: j as i16,
            clauses: 0xff,
        };
        f.atoms_n += 1;
        *f = f.with_reads();
    }
    Ok(())
}
