//! `gx-scenario::run::engine::mutant::cr2_layouts`: the wrong engines of the
//! wave-2 `layouts` lane (CR 701.27, 701.28, 709, 710, 712, 716). Most effects
//! are made in the card table (`program::cr2_layouts`) and in the face row
//! ([`Hooks::row`](super::hooks::Hooks::row)); `StaleTransformRuns` edits the
//! store after an action, outside `emit` (a fixture, never a game). Only this
//! group's hooks run while one of its mutations is active.

use super::Before;
use crate::dsl::Action;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::spell::Timing;
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::Face;
use std::any::Any;

/// The creature type bit (`gx_compile::layout::types::CREATURE`; this crate
/// has no compile dependency, as the sibling groups' own copies).
const CREATURE: u16 = 1 << 3;

group! {
    Cr2Layouts;
    /// A transform does nothing (CR 701.27a, 701.27c, 712.15).
    TransformNoop,
    /// A convert does nothing (CR 701.28a, 701.28c).
    ConvertNoop,
    /// A card that is not double-faced has a back face to turn to (CR 701.27d,
    /// 701.28d, 712.7).
    PlainCardsTurn,
    /// An instant or sorcery face may be turned to (CR 701.27e, 701.28e).
    SpellFacesTurn,
    /// A split card's mana value is its first half's alone (CR 709.4, 709.4b).
    SplitHalfValue,
    /// A split half is evaluated at the whole card's cost (CR 709.3a).
    SplitWholeCost,
    /// A modal double-faced card has one face to cast (CR 712.6e, 712.8b, 712.8c).
    ModalAsNormal,
    /// A nonmodal double-faced card shows its back face outside the stack
    /// (CR 712.6a, 712.6c, 712.8, 712.10, 712.11).
    BackShown,
    /// An Adventure is evaluated at the creature's cost (CR 716.3a).
    AdventureWholeCost,
    /// An Adventure spell on the stack has the creature card's mana value (CR 716.3b).
    AdventureStackWhole,
    /// An Adventurer card shows the Adventure's power outside the stack (CR 716.4).
    AdventureShown,
    /// A face-down double-faced permanent transforms (CR 712.12a).
    FaceDownTurns,
    /// A flip card's front face has no mana value to keep (CR 710.1c).
    FrontCostDropped,
    /// A flip does nothing (CR 710.1).
    FlipNoop,
    /// A flipped permanent flips back (CR 710.4).
    FlipsBack,
    /// An ability of a permanent that already transformed since the ability
    /// was put onto the stack transforms it again as it resolves (CR 701.27g,
    /// 701.28f).
    StaleTransformRuns,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::TransformNoop, &["701.27", "701.27a", "701.27c", "712.15"]),
    (M::ConvertNoop, &["701.28", "701.28a", "701.28c"]),
    (M::PlainCardsTurn, &["701.27d", "701.28d", "712.7"]),
    (M::SpellFacesTurn, &["701.27e", "701.28e"]),
    (M::SplitHalfValue, &["709.4", "709.4b"]),
    (M::SplitWholeCost, &["709.3a"]),
    (M::ModalAsNormal, &["712.6e", "712.8b", "712.8c"]),
    (
        M::BackShown,
        &["712.6a", "712.6c", "712.8", "712.10", "712.11"],
    ),
    (M::AdventureWholeCost, &["716.3a"]),
    (M::AdventureStackWhole, &["716.3b"]),
    (M::AdventureShown, &["716.4"]),
    (M::FaceDownTurns, &["712.12a"]),
    (M::FrontCostDropped, &["710.1c"]),
    (M::FlipNoop, &["710.1", "710.1b", "710.1c", "710.2", "710.4"]),
    (M::FlipsBack, &["710.4"]),
    (M::StaleTransformRuns, &["701.27g", "701.28f"]),
];

impl super::hooks::Hooks for M {
    fn decide<G: Layout>(self, g: &mut Game<G>, _a: &Action) -> Option<u32> {
        // The face-down status is gone before any action runs.
        if self == M::FaceDownTurns {
            for si in 0..g.g.regions().slots.len() {
                g.write_slot(si, |s| s.status &= !status::FACE_DOWN);
            }
        }
        None
    }

    fn row(self, d: &crate::dsl::Def, face: &mut Face, _timing: &mut Timing) {
        // The sorcery face of a double-faced card reads as a creature.
        if self == M::SpellFacesTurn && d.name == "Sorcery Side" {
            face.types = CREATURE;
            face.power = 7;
            face.toughness = 7;
        }
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self != M::StaleTransformRuns {
            return Ok(());
        }
        // Each permanent that was transformed before the action and whose
        // own ability left the stack in it flips again, as if the ability's
        // instruction were never ignored.
        let mut flips = Vec::new();
        {
            let r = g.g.regions();
            let (stack, bf) = (zone::stack(r.n), zone::battlefield(r.n));
            for (i, was) in b.slots.iter().enumerate().take(r.slots.len()) {
                let me = ObjRef {
                    slot: i as u16,
                    incarnation: was.incarnation,
                }
                .to_u32();
                let now = r.slots[i];
                if was.zone != bf
                    || now.zone != bf
                    || now.incarnation != was.incarnation
                    || was.status & status::TRANSFORMED == 0
                    || now.status & status::TRANSFORMED == 0
                {
                    continue;
                }
                let resolved = b.slots.iter().enumerate().any(|(j, a)| {
                    a.zone == stack
                        && a.stack_source == me
                        && r.slots.get(j).is_some_and(|_| zone::bit(r.free, j))
                });
                if resolved {
                    flips.push((me, u32::from(now.face == 0)));
                }
            }
        }
        for (o, face) in flips {
            g.emit(Event::new(EventKind::SetFace, 0).with_a(o).with_c(face))?;
        }
        Ok(())
    }
}
