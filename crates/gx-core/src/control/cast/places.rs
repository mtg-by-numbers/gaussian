//! `gx-core::control::cast::places`: the targets that a copy takes over, put into the places of the
//! players they were chosen for (CR 707.10, 707.10c).
//!
//! "For each opponent, ... target ... that player controls" has a place for each player, and a place
//! names its player by the seats counted from the controller ([`atom::SEAT_OFFSET`]). A copy that another
//! player controls keeps the targets, but its places count from another seat. So each target moves to
//! the place that names the same player from there. What was chosen for the copy's own controller has no
//! such place among those of the opponents: it goes to the one that is left, that of the original's
//! controller, where it is no legal target (CR 608.2b) and may be changed. In a word "for each player"
//! the first place is the controller's own.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::{Atom, Filter, atom, cmp, patch};
use gx_prog::spell::Target;
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use super::candidates::upto;
use super::{Ctx, GameStore, StepError, splice, targets_run};

/// The most places a word has: one for each seat.
const PLACES: usize = 8;

/// The player a place is for, as seats after the controller; `None`: it is not for one opponent.
fn offset(t: &Target) -> Option<usize> {
    let of = t.filter.atoms.iter().take(usize::from(t.filter.atoms_n));
    let mut of = of.filter(|a| a.kind == atom::SEAT_OFFSET && a.cmp == cmp::EQ);
    usize::try_from(of.next()?.value).ok()
}

/// Whether `own`, the place before the first opponent's `first`, is the controller's own place in the same
/// word "for each player": the same words but for the player.
fn is_own(own: &Filter, first: &Filter) -> bool {
    let atoms = |f: &Filter| {
        let mut out = [None; gx_prog::filter::MAX_ATOMS];
        let live = f.atoms.iter().take(usize::from(f.atoms_n));
        let rest = live.filter(|a| a.kind != atom::SEAT_OFFSET);
        for (to, a) in out.iter_mut().zip(rest) {
            *to = Some(Atom { clauses: 0, ..*a });
        }
        out
    };
    let bits = |f: &Filter| f.clauses.map(|c| (c.mask, c.want));
    let live = |f: &Filter| usize::from(f.n);
    own.clauses
        .iter()
        .take(live(own))
        .any(|c| c.patch == patch::CTRL_EQ)
        && atoms(own) == atoms(first)
        && bits(own) == bits(first)
        && own.subs == first.subs
        && own.ops == first.ops
}

/// The places of the word whose first opponent's place is `at`, by seats after the controller; the
/// controller's own is entry 0 in a word "for each player".
fn word(
    at: usize,
    n: usize,
    mask: u16,
    spec: &mut impl FnMut(usize) -> Option<Target>,
) -> [Option<usize>; PLACES] {
    let mut out = [None; PLACES];
    for (k, to) in out.iter_mut().enumerate().skip(1) {
        let i = at + k - 1;
        *to = (i < n && spec(i).as_ref().and_then(offset) == Some(k)).then_some(i);
    }
    let own = at.checked_sub(1).filter(|&i| {
        upto::optional(mask, i) == upto::optional(mask, at)
            && spec(i)
                .zip(spec(at))
                .is_some_and(|(o, f)| o.zones == f.zones && is_own(&o.filter, &f.filter))
    });
    if let Some(to) = out.first_mut() {
        *to = own;
    }
    out
}

/// Moves the targets of `copy` to the places that name the same players (module doc). `shift` is how many
/// seats after the copy's controller the original's sits: 0, and nothing moves.
pub fn reseat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    copy: ObjRef,
    shift: usize,
) -> Result<(), StepError> {
    let seats = cx.seats().min(PLACES);
    // Engine point (CR 707.10c): wrong, a kept target is judged as one for another player.
    if shift == 0 || shift >= seats || gx_state::mutant::on("copied-target-changes-its-player") {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let Some(spell) = super::spell_of(cx.g, prog, copy.slot) else {
        return Ok(());
    };
    let mask = upto::mask_of(cx, copy.slot);
    let (was, n) = targets_run(cx.g, copy);
    let mut now = was;
    for at in 0..n.min(PLACES) {
        let mut spec = |i| splice::spec_at(cx.g, prog, copy, Some(&spell), i);
        if spec(at).as_ref().and_then(offset) != Some(1) {
            continue;
        }
        let places = word(at, n, mask, &mut spec);
        for (from, place) in places.iter().enumerate().take(seats) {
            let to = (shift + from) % seats;
            let left = || places.get(shift).copied().flatten();
            let to = places.get(to).copied().flatten().or_else(left);
            if let (Some(i), Some(to)) = (*place, to)
                && let (Some(&t), Some(slot)) = (was.get(i), now.get_mut(to))
            {
                *slot = t;
            }
        }
    }
    for (i, (&t, &old)) in now.iter().zip(&was).enumerate().take(n) {
        if t != old {
            let bt = cx.batch()?;
            let ev = Event::new(K::StackWord, bt)
                .with_a(copy.to_u32())
                .with_b(t)
                .with_c(stack_word::c(stack_word::TARGETS, i as u8, n as u8));
            cx.emit_with(&ev, &[])?;
        }
    }
    Ok(())
}
