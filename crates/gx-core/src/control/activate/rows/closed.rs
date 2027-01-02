//! `gx-core::control::activate::rows::closed`: which steps of a payment do no more than a
//! [`State`](crate::payment::table::State) holds.
//!
//! Nothing here knows a card. It asks the views and the program for what could feel a step: a
//! replacement of its event, a condition or a scope that reads what it changes, a trigger that adds
//! mana, and what an object gives to others while it is there. When in doubt a step is open, and the
//! rules code makes it.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use core::cell::Cell;

use gx_prog::filter::Filter;
use gx_prog::op::spec::facet;
use gx_prog::spell::Ability;
use gx_prog::static_cond::zone_bit;
use gx_prog::touch::{OTHERS_LIFE, Touch};
use gx_state::event::emit::attached_to;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self, Forgets};
use gx_state::rng::ChanceSource;
use gx_view::ce::part::Static;
use gx_view::derive::{Buffer, Program, ViewId};
use gx_view::{ce, chars, repl_index};

use super::super::super::question::steady::{self, PAYS};
use super::super::costs::tap;
use super::super::{Ctx, GameStore, SLOT_WORDS, StepError, each};
use super::Rest;
use super::heard::Triggers;
use super::total;
use crate::replace;

/// What the mana abilities of a seat could change.
#[derive(Clone, Copy, Debug)]
pub(super) struct Can {
    /// See [`Board`].
    pub(super) does: Touch,
    /// See [`Board`].
    pub(super) far: bool,
    /// The objects that a cost could take besides its source, or tap.
    pub(super) taken: [u32; SLOT_WORDS],
    /// Those that a cost could make leave, the source too.
    pub(super) gone: [u32; SLOT_WORDS],
    /// A size could matter to what is paid for, or to a mana ability ([`total::sized`]).
    pub(super) sized: bool,
}

/// What the board says about every step. What no row can bring about is not looked for, and stands as
/// `false`.
pub(super) struct Board {
    /// Mana is replaced as it is added (CR 106.12b, 614.1a).
    pub(super) mana: bool,
    /// The triggered mana abilities that hear what mana abilities do (CR 605.1b, 106.12a).
    pub(super) triggers: Triggers,
    /// Something reads what is tapped.
    pub(super) tap: bool,
    /// The objects of [`Self::gone`] whose leaving something reads: what is on the battlefield, in a hand,
    /// in a graveyard.
    pub(super) there: [u32; SLOT_WORDS],
    /// Something reads the payer's life, which the mana abilities change, or replaces a loss of life.
    pub(super) life: bool,
    /// Something reads the life of others, which the mana abilities change.
    pub(super) others: bool,
    /// Something reads counters.
    pub(super) counters: bool,
    /// Something reads a hand.
    pub(super) hand: bool,
    /// What the mana abilities of the seat could change, and the way of a card to the stack.
    pub(super) does: Touch,
    /// Some mana ability puts a counter on another object than its source, or takes one from there.
    pub(super) far: bool,
    /// The objects that a cost of a mana ability could make leave their zone.
    pub(super) gone: [u32; SLOT_WORDS],
    /// Whether there is one.
    pub(super) leaves: bool,
    /// Whether some land has an amount that is counted or hangs on a condition, once it was asked.
    lands: Cell<Option<bool>>,
}

impl Board {
    /// [`steady::lands_count`], walked for once: the board stays as it is while the rows are built.
    pub(super) fn lands_count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
    ) -> bool {
        let count = self.lands.get().unwrap_or_else(|| steady::lands_count(cx));
        self.lands.set(Some(count));
        count
    }
}

/// Reads it for `seat`; `can` is what its mana abilities could change.
pub(super) fn board<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    can: &Can,
) -> Result<Board, StepError> {
    for v in [ViewId::Ce, ViewId::Chars, ViewId::ReplIndex] {
        cx.pull(v)?;
    }
    let watched = |cx: &mut Ctx<'_, '_, J, L, G, C>, k| tap::watched(cx, k);
    let leaves = can.gone.iter().any(|&w| w != 0);
    // Sizes that only fall, which nobody reads, are no reason to open a tap.
    let falls = !can.sized && total::shrinks(cx);
    let felt = steady::felt(cx, seat, can.does, falls);
    let counters = can.does.facets & facet::COUNTERS != 0;
    let there = if felt.zones == 0 || !leaves {
        [0; SLOT_WORDS]
    } else {
        steady::missed(cx, seat, (can.does, falls), &can.gone)
    };
    Ok(Board {
        mana: watched(cx, EventKind::AddMana),
        triggers: Triggers::read(cx, can)?,
        tap: felt.meets(PAYS) || watched(cx, EventKind::Tap),
        there,
        life: can.does.facets & (facet::LIFE | OTHERS_LIFE) != 0
            && (felt.meets(Touch::HURTS) || watched(cx, EventKind::LoseLife)),
        others: felt.meets(Touch::of(OTHERS_LIFE)),
        counters: counters && (felt.facets & facet::COUNTERS != 0 || scoped(cx, facet::COUNTERS)),
        hand: felt.zones & zone_bit::HAND != 0,
        does: can.does,
        far: can.far,
        gone: can.gone,
        leaves,
        lands: Cell::new(None),
    })
}

/// Whether an effect is on the objects whose `reads` it asks for.
fn scoped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    reads: u64,
) -> bool {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    let of = |f: &Filter| (f.self_reads | f.ctx_reads) & reads != 0;
    ce::entries(&v).any(|e| prog.part_filter(e.routine, e.part).is_some_and(of))
}

/// Mana abilities kept from the first look at them to the second.
const KEPT: usize = 48;

/// The first mana abilities of a seat, and how many there are.
pub(super) struct Found<'e> {
    at: [Option<((u16, u8), Ability<'e>)>; KEPT],
    n: usize,
}

impl<'e> Found<'e> {
    pub(super) const NONE: Self = Self {
        at: [None; KEPT],
        n: 0,
    };

    /// Whether there is no ability at all.
    pub(super) const fn none(&self) -> bool {
        self.n == 0
    }

    /// Keeps `ab`, if there is room.
    pub(super) fn keep(&mut self, at: (u16, u8), ab: &Ability<'e>) {
        if let Some(to) = self.at.get_mut(self.n) {
            *to = Some((at, *ab));
        }
        self.n += 1;
    }

    /// [`abilities`] again: what was kept, or where that is not all of them, each one read anew.
    pub(super) fn again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, 'e, J, L, G, C>,
        seat: (u8, Option<Rest>),
        mut f: impl FnMut(
            &mut Ctx<'_, '_, J, L, G, C>,
            (u16, u8),
            &Ability<'e>,
        ) -> Result<(), StepError>,
    ) -> Result<(), StepError> {
        if self.n > KEPT {
            return abilities(cx, seat, f);
        }
        let mut all = self.at.iter().take(self.n).flatten();
        all.try_for_each(|(at, ab)| f(cx, *at, ab))
    }
}

/// Calls `f` with each mana ability of the permanents of `seat` that is worth a look, and with the one that
/// is under way, by source.
pub(super) fn abilities<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    (seat, rest): (u8, Option<Rest>),
    mut f: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, (u16, u8), &Ability<'e>) -> Result<(), StepError>,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    each(cx, seat, true, |cx, slot| {
        let mut want = super::super::mana_mask(cx, slot)?;
        want |= rest
            .filter(|r| r.slot == slot)
            .map_or(0, |r| 1 << r.ability);
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            if let Some(ab) = super::super::ability_of(cx.g, &*cx.d, prog, slot, i)
                && ab.mana
            {
                f(cx, (slot, i), &ab)?;
            }
        }
        Ok(true)
    })
}

/// Whether the object in `slot` gives nothing to another while it is there: no static ability but one for
/// itself alone, no replacement effect, no other effect that lasts as long as it does, nothing attached
/// to it and it to nothing.
pub(super) fn inert<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let (r, v, prog, at) = (
        cx.g.regions(),
        cx.d.view(),
        cx.env.derive.prog,
        usize::from(slot),
    );
    let Some(s) = r.slots.get(at) else {
        return false;
    };
    if trial::forgets(Forgets::Givers) {
        return true;
    }
    // A merged permanent has the abilities of all its cards (CR 702.140e).
    if s.attached != 0 || s.pile != 0 || attached_to(r.slots, at).next().is_some() {
        return false;
    }
    let face = chars::ability_face(prog, chars::copies(v.ce_orders), s, v.chars, at);
    let mut its = ce::entries(&v).filter(|e| e.src == u32::from(slot));
    !face.is_some_and(|f| gives(prog, f))
        && its.all(|e| e.record == ce::NO_RECORD && steady::of_itself(prog.part(e.routine, e.part)))
}

/// Whether a face has an ability that does something for others while its object is where it is.
pub(super) fn gives(prog: &dyn Program, (card, face): (u16, u8)) -> bool {
    let alone = |s: &Static| steady::all_of_itself(prog, s);
    !prog.statics(card, face).iter().all(alone)
        || !prog.repl_defs(card, face).is_empty()
        || !prog.player_rules(card, face).is_empty()
        || !prog.cost_mods(card, face).is_empty()
}

/// Whether nothing replaces `ev` or says that it can't happen (CR 614.1, 614.17b).
pub(super) fn plain<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ev: &Event,
) -> Result<bool, StepError> {
    for v in [ViewId::Chars, ViewId::ReplIndex] {
        cx.pull(v)?;
    }
    let idx = repl_index::read(&*cx.d).map_err(crate::control::derive_error)?;
    let v = cx.d.view();
    let prog = cx.env.derive.prog;
    let found = replace::probe(cx.g, prog, &idx, &v, ev, &repl_index::EMPTY, &[]);
    Ok(found == repl_index::EMPTY)
}
