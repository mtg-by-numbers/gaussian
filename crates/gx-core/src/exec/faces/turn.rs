//! The test of a transform, convert or flip (CR 701.27, 701.28, 710; 11
//! "Legality checks on face events"): the object and face a `SET_FACE` of
//! one of those changes turns a permanent to, or none.

use gx_state::event::EmitStore;
use gx_state::event::emit::face_change;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Face, layout};
use gx_view::chars;

use super::super::{Exec, live};
use super::SPELL_TYPES;

/// Engine points (CR 701.27a, 701.28a): wrong, a transform or a convert
/// does nothing.
fn noop(code: u8) -> bool {
    (code == face_change::TRANSFORM && gx_state::mutant::on("transform-noop"))
        || (code == face_change::CONVERT && gx_state::mutant::on("convert-noop"))
}

impl Exec<'_> {
    /// The object and face a face change turns `si` to, or none (11's legality table).
    pub(super) fn face_target<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        v: &gx_view::derive::View<'_>,
        si: usize,
        code: u8,
        want: u8,
    ) -> Option<(ObjRef, u8)> {
        let r = g.regions();
        let s = r.slots.get(si)?;
        if s.zone != zone::battlefield(r.n) || noop(code) {
            return None;
        }
        // CR 701.27g, 701.28f: an ability of a permanent that tries to
        // transform or convert it does so only if it has not transformed or
        // converted since the ability was put onto the stack: its face
        // change stamped a later timestamp than the ability's own.
        let own = self
            .ctx
            .slots
            .get(gx_prog::op::Ctx::Source as usize)
            .copied()
            .unwrap_or(0);
        if matches!(code, face_change::TRANSFORM | face_change::CONVERT)
            && self.since.is_some_and(|ts| s.timestamp > ts)
            && live(g, own) == Some(si)
            // Engine point (CR 701.27g, 701.28f): wrong, a stale ability
            // turns the permanent over again.
            && !gx_state::mutant::on("stale-transform-runs")
        {
            return None;
        }
        let r = g.regions();
        let s = r.slots.get(si)?;
        let face = match code {
            // CR 712.12a, 713.1c: face-down permanents, meld cards and piled
            // permanents cannot transform or convert.
            face_change::TRANSFORM | face_change::CONVERT
                if (s.status & status::FACE_DOWN == 0
                    // Engine point (CR 712.12a): wrong, a face-down permanent
                    // transforms.
                    || gx_state::mutant::on("face-down-transforms"))
                    && s.pile == 0
                    // CR 707.8a, 712.9: a token made single-faced has no
                    // other face.
                    && !chars::single_faced_token(r.patches, s)
                    && (self.work.derive.prog.layout(s.card) != layout::MELD
                        // Engine point (CR 713.1c): wrong, a meld card transforms.
                        || gx_state::mutant::on("meld-card-transforms"))
                    && !crate::control::daynight::bound(self.work.derive.prog, v, s, si) =>
            {
                // Engine point (CR 701.28a): converting turns a permanent to its
                // back face whichever face is up, never back to the front.
                u8::from(
                    s.face == 0
                        || (code == face_change::CONVERT
                            && gx_state::mutant::on("convert-always-back"))
                        // Engine point (CR 701.27a): wrong, a transform never
                        // turns a permanent back to its front face.
                        || (code == face_change::TRANSFORM
                            && gx_state::mutant::on("transform-one-way")),
                )
            }
            // CR 710.4: flipping is one way (and a piled permanent cannot flip).
            face_change::FLIP if s.status & status::FLIPPED == 0 && s.pile == 0 => want,
            _ => return None,
        };
        let row = self.prog_face(s.card, face);
        // CR 712.7, 701.27d: a card with no such face does not change.
        // Engine point (CR 701.27d, 701.28d): wrong, a card with one face turns.
        if row == Face::default() && !gx_state::mutant::on("plain-cards-turn") {
            return None;
        }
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
        ))
    }
}
