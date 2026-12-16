//! `gx-core::control::cast::costmods::typed`: the parts of the cost modifiers that read the
//! battlefield by type (CR 702.41a), the derived power and toughness of a candidate (CR 604.3),
//! and the source and spell objects they name (CR 113.6b, 601.2f, 903.3).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use super::Active;
use crate::control::{Ctx, GameStore, StepError};
use gx_prog::costmod::flag;
use gx_prog::filter::{self as pf, FilterCx};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::chars::ch_flag;
use gx_view::derive::Program;
use gx_view::derive::{Buffer, ViewId};

impl Active {
    /// CR 601.2f, 702.41a: each kept row from `first` on whose modifier counts a card
    /// type ("spells you cast have affinity for artifacts") takes, as its scale, the
    /// phased-in permanents of those types its controller controls: one walk of the
    /// battlefield for all of them.
    pub(super) fn count_typed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        first: usize,
        a: &mut Active,
    ) -> Result<(), StepError> {
        let prog = cx.env.derive.prog;
        cx.pull(ViewId::Chars)?;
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
                let Some(m) = prog
                    .cost_mods(row.card, row.meta & 15)
                    .get(usize::from(row.meta >> 4))
                else {
                    continue;
                };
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
