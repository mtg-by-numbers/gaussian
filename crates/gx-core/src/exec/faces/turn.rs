//! The test of a transform, convert or flip (CR 701.27, 701.28, 710; 11
//! "Legality checks on face events"): the object and face a `SET_FACE` of
//! one of those changes turns a permanent to, or none.

use gx_state::event::EmitStore;
use gx_state::event::emit::face_change;
use gx_state::event::emit::pile::PILE_MERGE;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d11_copy_faces::{Patch, Pile};
use gx_state::zone::{self, status};
use gx_view::ce::part::{Face, copy_val, layout};
use gx_view::chars;
use gx_view::derive::Program;

use super::super::{Exec, live};
use super::SPELL_TYPES;

/// Engine points (CR 701.27a, 701.28a, 710.1): wrong, a transform, a convert or
/// a flip does nothing.
pub(in crate::exec) fn noop(code: u8) -> bool {
    (code == face_change::TRANSFORM && gx_state::mutant::on("transform-noop"))
        || (code == face_change::CONVERT && gx_state::mutant::on("convert-noop"))
        || (code == face_change::FLIP && gx_state::mutant::on("flip-noop"))
}

/// Engine point (CR 701.27d, 701.28d): wrong, a card with one face turns.
fn plain_turns() -> bool {
    gx_state::mutant::on("plain-cards-turn")
}

/// CR 701.27a, 701.27d: a double-faced card alone turns over.
fn turns_over(l: u8) -> bool {
    layout::double_faced(l)
        // Engine points: wrong, a meld card (CR 713.1c), a flip card (CR 710.1)
        // or a card with one face (CR 701.27d) transforms.
        || (l == layout::MELD && gx_state::mutant::on("meld-card-transforms"))
        || (l == layout::FLIP && gx_state::mutant::on("flip-card-transforms"))
        || (l == layout::NORMAL && plain_turns())
}

/// The target face for `TRANSFORM` or `CONVERT` of slot `s`, or `None` when legality refuses it.
fn transform_to(
    prog: &dyn gx_view::derive::Program,
    v: &gx_view::derive::View<'_>,
    patches: &[gx_state::store::d11_copy_faces::Patch],
    (si, s): (usize, &gx_state::store::d01_store_identity_zones::Slot),
    (code, same): (u8, bool),
) -> Option<u8> {
    // Engine point (CR 712.12a): wrong, a face-down permanent transforms.
    let ok = (s.status & status::FACE_DOWN == 0 || gx_state::mutant::on("face-down-transforms"))
        // CR 707.8a, 712.9: a token made single-faced has no other face.
        && !chars::single_faced_token(patches, s)
        // CR 712.12a, 713.1c: a meld card has no other face to turn to.
        && (same || turns_over(prog.layout(s.card)))
        && !crate::control::daynight::bound(prog, v, &[], (s, si));
    if !ok {
        return None;
    }
    let cur_back = if same {
        s.status & status::TRANSFORMED != 0
    } else {
        s.face != 0
    };
    // Engine points: wrong, converting always turns it to its back face (CR 701.28a), a transform never
    // turns it back to its front face (CR 701.27a).
    Some(u8::from(
        !cur_back
            || (code == face_change::CONVERT && gx_state::mutant::on("convert-always-back"))
            || (code == face_change::TRANSFORM && gx_state::mutant::on("transform-one-way")),
    ))
}

/// The parts of the merged permanent `s` that turn as it transforms, converts or, with `flips`, flips, one bit
/// a part from the top, and the face it shows after (CR 731.2h, 731.2i); `None` when no part turns: each
/// double-faced one that lies face up and whose other face can be up (CR 701.27d, 701.27e), or each flip card.
pub(crate) fn turned_parts(
    prog: &dyn Program,
    pile: &Pile,
    s: &Slot,
    flips: bool,
) -> Option<(u8, u32)> {
    use gx_state::event::emit::pile::{
        COMP_FACE_DOWN, comp_card, comp_face, comp_flags, pile_comp,
    };
    // CR 712.12a: face down, it can't transform.
    if s.status & status::FACE_DOWN != 0 {
        return None;
    }
    let mut mask = 0u32;
    for i in 0..usize::from(pile.len) {
        let c = pile_comp(pile, i);
        let (card, to) = (comp_card(c), comp_face(c) ^ 1);
        let l = prog.layout(card);
        let turns = if flips {
            l == layout::FLIP && to == 1
        } else {
            let row = prog.face(card, to);
            turns_over(l) && to <= 1 && row != Face::default() && row.types & SPELL_TYPES == 0
        };
        mask |= u32::from(turns && comp_flags(c) & COMP_FACE_DOWN == 0) << i;
    }
    // CR 707.2: a top card that is a copy of another goes on showing what it copies.
    let shown = comp_card(pile_comp(pile, 0)) == s.card;
    (mask != 0).then_some((s.face ^ u8::from(shown && mask & 1 != 0), mask))
}

/// [`Exec::face_target`] of the merged permanent `s` in slot `si`; a melded one turns nothing (CR 713.1c).
#[cold]
#[inline(never)]
fn merged_target(
    (prog, v, piles, patches): (&dyn Program, &gx_view::derive::View<'_>, &[Pile], &[Patch]),
    (si, s): (usize, &Slot),
    code: u8,
) -> Option<(ObjRef, u8, u8, u32)> {
    let pile = piles.get(usize::from(s.pile.checked_sub(1)?))?;
    let flips = code == face_change::FLIP;
    let stays = if flips {
        s.status & status::FLIPPED != 0
    } else {
        crate::control::daynight::bound(prog, v, patches, (s, si))
    };
    if pile.flags & PILE_MERGE == 0 || stays {
        return None;
    }
    let (face, parts) = turned_parts(prog, pile, s, flips)?;
    let o = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    };
    Some((o, face, 0, parts))
}

impl Exec<'_> {
    /// The object and the face its own card shows once it is flipped (CR 710.2): the
    /// lower half of a flip card. A permanent that copies a flip card flips too and
    /// keeps its own card's face, for flipped is its status and what it copies is
    /// shown by that status (CR 110.5b, 707.2). Anything else has nothing to flip.
    fn flip_target(
        &self,
        v: &gx_view::derive::View<'_>,
        si: usize,
        s: &Slot,
    ) -> Option<(ObjRef, u8)> {
        let flips = |card| self.work.derive.prog.layout(card) == layout::FLIP;
        let own = flips(s.card);
        // Engine point (CR 710.4): wrong, only a permanent whose own card is a flip card flips.
        let copied = !gx_state::mutant::on("copy-of-a-flip-card-never-flips")
            && chars::get(v, si).is_some_and(|e| flips(copy_val::card(e.copy)));
        (own || copied).then(|| {
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            };
            (o, if own { s.face ^ 1 } else { s.face })
        })
    }

    /// The object, face and `SetFace` flags a face change turns `si` to, with the parts of a merged permanent
    /// that turn ([`turned_parts`]), or none (11's legality table).
    pub(super) fn face_target<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        v: &gx_view::derive::View<'_>,
        si: usize,
        code: u8,
    ) -> Option<(ObjRef, u8, u8, u32)> {
        let r = g.regions();
        let s = r.slots.get(si)?;
        if s.zone != zone::battlefield(r.n) || noop(code) {
            return None;
        }
        // CR 701.27g, 701.28f: an ability of a permanent that tries to transform or convert it
        // does so only if it has not transformed or converted since the ability was stacked.
        let own = self
            .ctx
            .slots
            .get(gx_prog::op::Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        if matches!(code, face_change::TRANSFORM | face_change::CONVERT)
            && self.since.is_some_and(|ts| s.timestamp > ts)
            && live(g, own) == Some(si)
            && !gx_state::mutant::on("stale-transform-runs")
        {
            return None;
        }
        let (r, (piles, _)) = g.regions_piles();
        let s = r.slots.get(si)?;
        if s.pile != 0 {
            return merged_target((self.work.derive.prog, v, piles, r.patches), (si, s), code);
        }
        let same = matches!(code, face_change::TRANSFORM | face_change::CONVERT)
            && chars::same_faces_token(r.patches, s);
        let face = match code {
            face_change::TRANSFORM | face_change::CONVERT => {
                transform_to(self.work.derive.prog, v, r.patches, (si, s), (code, same))?
            }
            // CR 710.4: flipping is one way.
            face_change::FLIP
                if s.status & status::FLIPPED == 0
                    // Engine point (CR 710.4): wrong, a second flip turns it back.
                    || gx_state::mutant::on("flips-back") =>
            {
                return self.flip_target(v, si, s).map(|(o, f)| (o, f, 0, 0));
            }
            _ => return None,
        };
        let row = if same {
            if s.face & copy_val::PROFILE != 0 {
                Face::default()
            } else {
                self.prog_face(s.card, s.face)
            }
        } else {
            let row = self.prog_face(s.card, face);
            // CR 712.7, 701.27d: a card with no such face does not change.
            if row == Face::default() && !plain_turns() {
                return None;
            }
            row
        };
        // CR 701.27e, 701.28e: nor to an instant or sorcery face.
        // Engine point (CR 701.27e, 701.28e): wrong, it may be turned to one.
        if row.types & SPELL_TYPES != 0 && !gx_state::mutant::on("spell-faces-turn") {
            return None;
        }
        Some((
            ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            },
            face,
            if same { face_change::SAME_FACE_FLAG } else { 0 },
            0,
        ))
    }
}
