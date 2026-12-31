//! `gx-core::control::cast::costmods::typed`: the parts of the cost modifiers that read the
//! battlefield by type (CR 702.41a), the derived power and toughness of a candidate (CR 604.3),
//! and the source and spell objects they name (CR 113.6b, 601.2f, 903.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use super::Active;
use crate::control::{Ctx, GameStore, StepError};
use gx_prog::costmod::CostMod;
use gx_prog::costmod::flag;
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::tally::ANY_OPPONENT;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::chars::ch_flag;
use gx_view::derive::Program;
use gx_view::derive::{Buffer, ViewId};

impl Active {
    /// [`Self::count_typed`] for the rows that count permanents by a filter, from none on: the board is
    /// not as it was when they were collected (CR 601.2a, 601.2f).
    pub(super) fn count_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        a: &mut Active,
    ) -> Result<(), StepError> {
        let prog = cx.env.derive.prog;
        let mut some = false;
        for row in a.rows.iter_mut().take(a.n) {
            // What an effect kept is not found again (CR 608.2h).
            let kept = |m: &CostMod| m.flags & flag::PER_NUMBER != 0 && !row.of_power(m);
            if row.of(prog).is_some_and(|m| counted_later(m) && !kept(m)) {
                (row.scale, some) = (0, true);
            }
        }
        if some {
            Self::count_typed(cx, 0, a)?;
        }
        Ok(())
    }

    /// CR 601.2f, 702.41a: each kept row from `first` on whose modifier counts a card
    /// type ("spells you cast have affinity for artifacts") takes, as its scale, the
    /// phased-in permanents of those types its controller controls: one walk of the
    /// battlefield for all of them. A modifier counted by the power of its source (CR 208.1) or by
    /// a tally of this turn (CR 500.4) takes that number.
    pub(super) fn count_typed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        first: usize,
        a: &mut Active,
    ) -> Result<(), StepError> {
        let prog = cx.env.derive.prog;
        cx.pull(ViewId::Chars)?;
        for row in a.rows.iter_mut().take(a.n).skip(first) {
            if let Some(m) = row.of(prog).filter(|m| m.flags & flag::PER_TALLY != 0) {
                row.scale = times(tally_of(cx.g, row.ctl, m.tally));
            }
        }
        let v = cx.d.view();
        let r = cx.g.regions();
        let any_controller = gx_state::mutant::on("granted-affinity-counts-every-controller");
        let bf = zone::battlefield(r.n);
        for &si in zone::segment(r.order, r.zones, r.index, bf) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            let Some(e) = chars::get(&v, usize::from(si)) else {
                continue;
            };
            if s.status & status::PHASED_OUT != 0 {
                continue;
            }
            let types = chars::types(&e);
            for row in a.rows.iter_mut().take(a.n).skip(first) {
                let Some(m) = row.of(prog) else {
                    continue;
                };
                if row.of_power(m) && row.slot == si {
                    row.scale = times(e.power.into());
                }
                let hit = if m.flags & flag::PER_FILTER != 0 {
                    // CR 601.2f, 109.5: the filter's own "you" is the modifier's controller.
                    let o = ObjRef {
                        slot: si,
                        incarnation: s.incarnation,
                    };
                    let fcx = FilterCx {
                        controller: row.ctl,
                        ..FilterCx::EMPTY
                    };
                    let mut c = chars::candidate(prog, &e, o.to_u32(), &m.counted, Some(s));
                    crate::facts::fill_turn_history(&mut c, &m.counted, &r, usize::from(si));
                    pf::test(&m.counted, &c, &fcx)
                        || gx_state::mutant::on("filtered-cost-count-ignores-filter")
                } else {
                    m.per_type & types != 0 && (e.controller() == row.ctl || any_controller)
                };
                if hit {
                    row.scale = row.scale.saturating_add(1);
                }
            }
        }
        Ok(())
    }
}

/// Whether how often the pips of `m` are taken is found by [`Active::count_typed`].
pub(super) fn counted_later(m: &CostMod) -> bool {
    m.per_type != 0 || m.flags & (flag::PER_FILTER | flag::PER_TALLY | flag::PER_NUMBER) != 0
}

/// `n` as a number of times the pips of a modifier are taken: none for less than 0 (CR 107.1b).
pub(super) fn times(n: i32) -> u8 {
    // Engine point (CR 601.2f): wrong, a number is taken once.
    if gx_state::mutant::on("cost-number-taken-once") {
        return 1;
    }
    u8::try_from(n.max(0)).unwrap_or(u8::MAX)
}

/// The tally `id` of this turn of `seat`, or with `ANY_OPPONENT` that of all the other players, one who
/// left the game included (CR 800.4i).
pub(in crate::control::cast) fn tally_of<G: GameStore>(g: &mut G, seat: u8, id: u16) -> i32 {
    let one = id & !ANY_OPPONENT;
    // Engine point (CR 102.3): wrong, "your opponents" are the player.
    let n = if id == one || gx_state::mutant::on("cost-tally-reads-its-controller") {
        crate::exec::tally::read(g, seat.into(), one).unwrap_or(0)
    } else {
        crate::act::entering::spell_fact::opponents(g, seat, one, u32::MAX).into()
    };
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// Derived `(power, toughness)` from `chars` (already pulled by
/// [`Active::collect`]) for a face-up card evaluated on its current face
/// (`s.face == face`), so all-zone counted P/T CDAs agree with `stage::TOTAL`
/// (CR 604.3, 613.4a, 601.2f).
pub(super) fn chars_pt<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    face: u8,
    face_down: Option<u8>,
) -> Option<(i16, i16)> {
    if face_down.is_some() {
        return None;
    }
    let same_face =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .is_some_and(|s| s.face == face);
    if !same_face {
        return None;
    }
    chars::get(&cx.d.view(), usize::from(slot)).map(|e| (e.power, e.toughness))
}

/// What the card in `slot` is as the spell `seat` would cast it as: with its face `face` up, or the
/// face-down profile `down` (CR 601.3e, 613.1). `None` in a game where no effect reaches a zone off
/// the battlefield: the spell is what its face says. A stall is one the views of the same decision
/// report, so here it is `None` too.
#[inline]
pub(in crate::control) fn as_spell<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    down: Option<u8>,
) -> Option<ChEntry> {
    use gx_prog::side::{ZONE_SCOPE, flag};
    if cx.env.derive.prog.side_flags() & flag(ZONE_SCOPE) == 0 {
        return None;
    }
    let by = chars::Would::Spell {
        by: seat,
        face,
        down,
    };
    would_be(cx, slot, by)
}

#[cold]
#[inline(never)]
fn would_be<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    spell: chars::Would,
) -> Option<ChEntry> {
    let env = &mut *cx.env;
    let at = (usize::from(slot), spell);
    let (prog, work) = (&env.derive.prog, &mut env.derive.work);
    chars::as_spell(&*cx.g, &mut *cx.d, prog, work, at)
        .ok()
        .flatten()
}

/// Whether the card in `slot` carries the commander marker, for a modifier that reads it (`reads`).
pub(super) fn is_commander<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    reads: bool,
    slot: u16,
) -> bool {
    reads
        && cx
            .g
            .regions()
            .slots
            .get(usize::from(slot))
            .is_some_and(chars::is_commander)
}

/// The object in `slot`, as a candidate names a spell, for a modifier that reads it (`reads`); 0 else, or for a slot that is gone.
pub(super) fn slot_obj<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    reads: bool,
    slot: u16,
) -> u32 {
    if !reads {
        return 0;
    }
    cx.g.regions().slots.get(usize::from(slot)).map_or(0, |s| {
        ObjRef {
            slot,
            incarnation: s.incarnation,
        }
        .to_u32()
    })
}

/// The printed face a modifier of the source slot `si` is read from, or `None` when
/// the slot has none. A card in the command zone is read as printed (CR 113.6b, 903.6).
/// Cheap: the caller checks the modifier list before [`source_ctl`].
pub(in crate::control::cast) fn source_face(
    prog: &dyn Program,
    (copies, v): (bool, &gx_view::derive::View<'_>),
    (s, si): (&gx_state::store::d01_store_identity_zones::Slot, u16),
    in_command: bool,
) -> Option<(u16, u8)> {
    if in_command {
        let off = gx_state::mutant::on("command-zone-cost-mod-unlisted");
        return (!off).then_some((s.card, s.face));
    }
    chars::ability_face(prog, copies, s, v.chars, usize::from(si))
}

/// The seat a modifier of the source slot `si` counts for, or `None` when the source
/// works none: a card in the command zone has no controller, so its owner counts
/// (CR 113.6b, 113.8, 903.6); a permanent that lost all abilities works none (CR 613.1f).
pub(in crate::control::cast) fn source_ctl(
    v: &gx_view::derive::View<'_>,
    (s, si): (&gx_state::store::d01_store_identity_zones::Slot, u16),
    in_command: bool,
) -> Option<u8> {
    if in_command {
        return Some(s.owner());
    }
    let e = chars::get(v, usize::from(si))?;
    (e.flags & ch_flag::LOST_ALL == 0).then(|| e.controller())
}

/// Adds `m.pips * scale` into `(inc, red, only)`.
pub(super) fn add_mod_pips(
    m: &gx_prog::costmod::CostMod,
    scale: u8,
    (inc, red, only): (
        &mut gx_prog::spell::Pips,
        &mut gx_prog::spell::Pips,
        &mut gx_prog::spell::Pips,
    ),
) {
    let to = if m.flags & gx_prog::costmod::flag::INCREASE != 0 {
        inc
    } else if m.flags & gx_prog::costmod::flag::COLOURED_ONLY != 0 {
        only
    } else {
        red
    };
    for (t, p) in to.iter_mut().zip(m.pips) {
        *t = t.saturating_add(p.saturating_mul(scale));
    }
}
