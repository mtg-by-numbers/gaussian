//! `gx-core::control::cast::autopay::kept`: the rest of an automatic payment's
//! plan, kept from one tap to the next (CR 601.2g, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Automatic payment".
//!
//! The rule plans a whole payment and activates its first source, and the next
//! opening plans again from nothing. When the store differs only by that one
//! tap, the new plan is the old one without its first source: a subset that
//! pays after the tap pays before it together with the tapped source, and
//! adding the same lowest slot to two subsets keeps their order under all three
//! keys, so a better rest would have made a better whole. Only the type of a
//! flexible source may be assigned anew, so [`next`] assigns it on the pool it
//! finds.
//!
//! [`next`] proves that "only by that one tap" from what the plan reads, and
//! gives up (the rule then plans again) when any of it is not as expected:
//!
//! - the same question: seat, cost, barred source, admission mask;
//! - the pool holds what it held and what the plan said the tap adds, no more
//!   (a trigger that added mana) and no less;
//! - one event moved a tapped bit, and no facet but [`TAP_FACETS`] moved.
//!   Generations only go up, a rollback's too, so their sum stands for all;
//! - no characteristic moved, the only other way a tap could change another
//!   source (a creature, its mana abilities, its controller);
//! - no source's answer counts the board ([`Mech::steady`](super::Mech)): such a
//!   count may read tapped permanents, so a plan beside one is never kept.
//!
//! The plan lives in the `Ctx`, so it starts empty with each `step` or `apply`
//! and is never part of the game: one state gives one plan with it or without.

use gx_state::event::{facet, mana as unit};
use gx_view::derive::{Buffer, CHARS_OUT};

use super::plan::{self, Cand, Yield};
use super::{Auto, Ctx, FullLog, GameStore, Journal, Pips};
use crate::mana;
use gx_state::rng::ChanceSource;

/// Most sources left after the first that a plan is kept for; a longer one is
/// planned again until this many are left.
const MAX_REST: usize = 8;

/// The facets that a tap for mana moves: the tapped bit, the pool, the
/// activation record and the control stack its frame sits on.
const TAP_FACETS: facet::FacetSet = facet::TAPPED | facet::POOL | facet::ACT_LOG | facet::CONTROL;

/// What a plan is the answer to (the rule's arguments).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) seat: u8,
    pub(super) pips: Pips,
    pub(super) reserved: Option<u16>,
    pub(super) admit: u128,
}

/// The generations a kept plan stands on.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    tapped: u32,
    others: u32,
    chars: u32,
}

impl Stamp {
    fn now<D: Buffer + ?Sized>(d: &D) -> Self {
        let v = d.view();
        let (gens, _) = v.generations.as_chunks::<4>();
        let (mut tapped, mut others) = (0u32, 0u32);
        for (i, g) in gens.iter().take(facet::COUNT).enumerate() {
            let g = u32::from_le_bytes(*g);
            match 1u64 << i {
                facet::TAPPED => tapped = g,
                f if f & TAP_FACETS != 0 => {}
                _ => others = others.wrapping_add(g),
            }
        }
        Self {
            tapped,
            others,
            chars: v.view_generation(CHARS_OUT),
        }
    }
}

/// The sources a plan has left after its first, and the state it expects once
/// that one is tapped.
pub(crate) struct Kept {
    asked: Asked,
    pool: [u32; unit::CELLS],
    after: Stamp,
    rest: [Cand; MAX_REST],
    n: usize,
}

/// Keeps the sources of `chosen` but the one at `first`, which the rule taps
/// now for type `ty`, with the pool `cells` before that tap.
pub(super) fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    asked: Asked,
    cells: &[u32; unit::CELLS],
    (cands, chosen): (&[Cand], &[bool]),
    (first, ty): (usize, u8),
) {
    cx.kept = None;
    let mut rest = [Cand::EMPTY; MAX_REST];
    let mut n = 0;
    for (i, (c, _)) in cands
        .iter()
        .zip(chosen)
        .enumerate()
        .filter(|(_, (_, p))| **p)
    {
        if i == first {
            continue;
        }
        let Some(to) = rest.get_mut(n) else { return };
        *to = *c;
        n += 1;
    }
    let Some(tap) = cands.get(first).filter(|_| n > 0) else {
        return;
    };
    let mut after = Stamp::now(&*cx.d);
    after.tapped = after.tapped.wrapping_add(1);
    cx.kept = Some(Kept {
        asked,
        pool: pool_after(cells, tap, ty),
        after,
        rest,
        n,
    });
}

/// `cells` once `tap` has added its mana, as type `ty` when it is flexible.
fn pool_after(cells: &[u32; unit::CELLS], tap: &Cand, ty: u8) -> [u32; unit::CELLS] {
    let mut out = *cells;
    match tap.yield_ {
        Yield::Fixed { words, len, .. } => {
            for &w in words.iter().take(usize::from(len)) {
                mana::merge(&mut out, w);
            }
        }
        Yield::Flex { rest, .. } => {
            mana::merge(&mut out, unit::word(rest | u16::from(ty) << 8, 1));
        }
    }
    out
}

/// The kept plan's next source, when the store is the one the plan expects
/// (module doc); it then keeps what is left after that one.
pub(super) fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    asked: Asked,
    cells: &[u32; unit::CELLS],
) -> Option<Auto> {
    let k = cx.kept.take()?;
    if k.asked != asked || k.pool != *cells || k.after != Stamp::now(&*cx.d) {
        return None;
    }
    let rest = k.rest.get(..k.n)?;
    let (first, c) = rest.iter().enumerate().min_by_key(|(_, c)| c.key)?;
    let all = [true; MAX_REST];
    let chosen = all.get(..k.n)?;
    let (ty, abil) = match c.yield_ {
        Yield::Fixed { abil, .. } => (unit::NO_TYPE, abil),
        Yield::Flex { .. } => {
            let mut types = [unit::NO_TYPE; MAX_REST];
            let to = types.get_mut(..k.n)?;
            if !plan::assign_admit(cells, &asked.pips, rest, chosen, asked.admit, to) {
                return None;
            }
            let ty = *to.get(first)?;
            (ty, c.ability_for(ty)?)
        }
    };
    let slot = c.key as u16;
    keep(cx, asked, cells, (rest, chosen), (first, ty));
    Some(Auto::Activate(slot, abil))
}
