//! `gx-scenario::run::engine::mutant::cr2_layouts`: the wrong engines of the
//! wave-2 `layouts` lane (CR 701.27, 701.28, 709, 710, 712, 716, 717, 719). Most effects
//! are made in the card table (`program::cr2_layouts`) and in the face row
//! ([`Hooks::row`](super::hooks::Hooks::row)); `StaleTransformRuns` edits the
//! store after an action, outside `emit` (a fixture, never a game). Only this
//! group's hooks run while one of its mutations is active.

use super::Before;
use crate::dsl::Action;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::op::Opcode;
use gx_prog::spell::Timing;
use gx_state::event::emit::cast_as;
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
    /// A split card's mana value is its first half's alone (CR 709.4, 709.4b, 202.3d).
    SplitHalfValue,
    /// A split half is evaluated at the whole card's cost (CR 709.3a, 202.3d).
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
    /// Putting a card onto the battlefield transformed or converted enters
    /// it front face up and ignores that it has no back face or a spell
    /// back face (CR 712.11a, 712.11b, 701.27j, 701.28h).
    PutTransformedIgnored,
    /// Putting a card onto the battlefield transformed or converted skips
    /// the double-faced layout check, so a non-double-faced card with a
    /// second face reads face 1 as a double-faced back face (CR 712.11a).
    PutTransformedIgnoresLayout,
    /// A permanent that can't transform still converts: a spell that left the
    /// stack in the action turns each other front-up permanent over (CR
    /// 701.28g).
    ConvertIgnoresCantTransform,
    /// The "transforms" trigger listens for a permanent becoming tapped, so
    /// a transform or convert never triggers it (CR 701.27f).
    TransformsReadAsTapped,
    /// A modal double-faced card's land back face cannot be played as a land
    /// (CR 712.9).
    MdfcBackLandUnplayable,
    /// A modal double-faced card played as its back land enters front face up
    /// (CR 712.9).
    MdfcBackLandEntersFront,
    /// A Prototype card swaps its normal and prototype cast costs so each face
    /// is evaluated at the other's cost (CR 719.2, 719.3).
    PrototypeWholeCost,
    /// A Prototype card reads as a plain card: it has no prototype cast
    /// (CR 702.160, 702.160a).
    PrototypeAsNormal,
    /// A Prototype spell on the stack has the normal card's mana value (CR 719.3a).
    PrototypeStackWhole,
    /// A Prototype card shows the prototype's power outside the stack (CR 719.4).
    PrototypeShown,
    /// A resolved prototyped permanent loses `cast_as` and shows its normal
    /// face on the battlefield (CR 719.3b).
    PrototypeIgnoredOnBattlefield,
    /// A prototyped permanent reads only the prototype face's static abilities
    /// instead of keeping the normal face's printed abilities (CR 719.5).
    PrototypeAbilitiesLost,
    /// A Class enchantment's statics ignore level gating and all apply at level 1
    /// (CR 717.2a).
    ClassLevelsIgnored,
    /// A Class level-2 bar has instant timing and no sorcery bar gate (CR 717.2a).
    ClassBarAtInstantSpeed,
    /// A Class level-3 bar requires level 1 instead of level 2, so it skips
    /// levels (CR 717.2a).
    ClassBarSkipsLevels,
    /// A Class enchantment's level-1 statics require level 2 instead of applying
    /// at level 1 (CR 717.1, 717.2d).
    ClassStartsAtZero,
    /// A face-down cast costs the card's own mana cost (CR 702.37b, 708.4).
    FaceDownCostsPrinted,
    /// A spell cast face down resolves face up (CR 708.4).
    FaceDownResolvesUp,
    /// A card with no morph also lists the face-down cast (CR 702.37a).
    FaceDownFromAnyCard,
    /// A card with a face-down cast loses its normal cast: the spell cast
    /// normally enters the stack face down (CR 702.37, 708.4).
    FaceDownReplacesPrinted,
    /// A transforming back face reads its own mana value instead of its front face's (CR 202.3b).
    BackCostOwn,
    /// A split or two-face card adds a combined two-face entry to the choosable
    /// card-name set (CR 709.4a, 710.5, 712.16, 716.5).
    NameListsCombinedFaces,
    /// A split or two-face card contributes only its front/first face name to
    /// the choosable card-name set (CR 709.4a, 710.5, 712.16, 716.5).
    NameDropsBackFace,
    /// A def that only serves as a token's or emblem's face is offered in the
    /// format card-name universe, though a token is not a card (CR 201.4,
    /// 111.3, 114.1).
    NameListsTokenFaces,
    /// A double-faced spell cast transformed is put on the stack front face up
    /// (CR 712.8a).
    TransformedCastShowsFront,
    /// A token copy of a prototyped permanent takes the card's normal values
    /// instead of its prototype characteristics (CR 719.2a).
    PrototypeNotCopiable,
    /// A flip card not yet flipped shows its flipped half's power and toughness
    /// (CR 710.1a).
    FlipShowsBottomHalf,
    /// A card-name choice stops at the in-game shortlist `S` instead of
    /// offering the format card-name universe (CR 201.4).
    NameUniverseCapped,
}

/// The engine point a variant also turns on: the mana cost of a granted
/// ability's source read from its other face (`act_sets::source_cost`).
pub const POINTS: &[(M, &str)] = &[
    (M::BackShown, "source-cost-reads-back-face"),
    (M::PrototypeWholeCost, "source-cost-reads-prototype"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::TransformNoop, &["701.27a"]),
    (M::TransformNoop, &["701.27c"]),
    (M::PlainCardsTurn, &["712.7"]),
    (M::TransformNoop, &["701.27", "701.27a", "701.27c", "712.15"]),
    (M::ConvertNoop, &["701.28", "701.28a", "701.28c"]),
    (M::PlainCardsTurn, &["701.27d", "701.28d", "712.7"]),
    (M::SpellFacesTurn, &["701.27e", "701.28e"]),
    (M::SplitHalfValue, &["709.4", "709.4b", "202.3d"]),
    (M::SplitWholeCost, &["709.3a", "202.3d"]),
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
    (M::FlipShowsBottomHalf, &["710.1a"]),
    (M::StaleTransformRuns, &["701.27g", "701.28f"]),
    (
        M::PutTransformedIgnored,
        &["701.27j", "701.28h", "712.11a", "712.11b"],
    ),
    (M::PutTransformedIgnoresLayout, &["712.11a"]),
    (M::ConvertIgnoresCantTransform, &["701.28g"]),
    (M::TransformsReadAsTapped, &["701.27f"]),
    (M::MdfcBackLandUnplayable, &["712.9"]),
    (M::MdfcBackLandEntersFront, &["712.9"]),
    (M::PrototypeWholeCost, &["719.2", "719.3"]),
    (M::PrototypeAsNormal, &["702.160"]),
    (M::PrototypeStackWhole, &["719.3a"]),
    (M::PrototypeShown, &["719.4"]),
    (M::PrototypeIgnoredOnBattlefield, &["719.3b"]),
    (M::PrototypeAbilitiesLost, &["719.5"]),
    (M::ClassLevelsIgnored, &["717.2", "717.2a"]),
    (M::ClassBarAtInstantSpeed, &["717.2a"]),
    (M::ClassBarSkipsLevels, &["717.2a"]),
    (M::ClassStartsAtZero, &["717.1", "717.2d"]),
    (M::FaceDownCostsPrinted, &["702.37b"]),
    (M::FaceDownResolvesUp, &["708.4"]),
    (M::FaceDownFromAnyCard, &["702.37a"]),
    (M::FaceDownReplacesPrinted, &["702.37"]),
    (M::BackCostOwn, &["202.3b"]),
    (M::NameListsCombinedFaces, &["709.4a", "710.5", "712.16", "716.5"]),
    (M::NameDropsBackFace, &["709.4a", "710.5", "712.16", "716.5", "721.5", "723.5"]),
    (M::TransformedCastShowsFront, &["712.6b", "712.8a"]),
    (M::PrototypeNotCopiable, &["719.2a"]),
    (M::NameUniverseCapped, &["201.4"]),
];

/// This group's claim-scoped wrong engines, each with the CR ids its scenario
/// must fail on and the scenario file stems it must kill. `NameListsTokenFaces`
/// is scoped: the other CR 201.4 scenarios define no token face, so it leaves
/// them passing.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::NameListsTokenFaces,
    &["201.4"],
    &["a-token-only-def-is-not-a-nameable-card"],
)];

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

    fn row(self, ctx: &super::hooks::FaceCtx<'_>, face: &mut Face, _timing: &mut Timing) {
        // The sorcery face of a double-faced card reads as a creature.
        if self == M::SpellFacesTurn && ctx.name == "Sorcery Side" {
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
        if self == M::ConvertIgnoresCantTransform {
            return convert_anyway(g, b);
        }
        if self == M::FaceDownResolvesUp {
            return face_down_resolves_up(g, b);
        }
        if self == M::FaceDownReplacesPrinted {
            return face_down_replaces_printed(g, b);
        }
        if self == M::MdfcBackLandEntersFront {
            return reset_modal_land_face(g, b);
        }
        if self == M::PrototypeIgnoredOnBattlefield {
            return reset_prototype_on_battlefield(g, b);
        }
        if self == M::TransformedCastShowsFront {
            return reset_transformed_cast_on_stack(g, b);
        }
        if self == M::PrototypeNotCopiable {
            return reset_prototype_token_copy(g, b);
        }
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

    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        // `PUT_ONTO_BATTLEFIELD o, seat, #flags`: the wrong engine reads no
        // flag, so every card enters front face up.
        if self != M::PutTransformedIgnored || code != Opcode::PutOntoBattlefield {
            return None;
        }
        let bf = zone::battlefield(g.g.regions().n);
        let to = zone::pack_dest(bf, zone::Pos::Top);
        let ev = Event::zone_move(0, regs[0], to, zone::Cause::Effect);
        g.emit(ev).ok()?;
        Some(1)
    }
}

/// The `ConvertIgnoresCantTransform` fixture: a spell that left the stack in
/// the action turns each other front-up permanent over.
fn convert_anyway<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let mut turned = Vec::new();
    {
        let r = g.g.regions();
        let (stack, bf) = (zone::stack(r.n), zone::battlefield(r.n));
        let left = b
            .slots
            .iter()
            .enumerate()
            .any(|(i, a)| a.zone == stack && r.slots.get(i).is_some_and(|s| s.zone != stack));
        for (i, was) in b.slots.iter().enumerate().take(r.slots.len()) {
            let now = r.slots[i];
            let real = now.card < gx_view::repl_index::stub::FIRST;
            if left && real && was.zone == bf && now.zone == bf && now.face == 0 {
                turned.push(ObjRef {
                    slot: i as u16,
                    incarnation: now.incarnation,
                });
            }
        }
    }
    for o in turned {
        let ev = Event::new(EventKind::SetFace, 0)
            .with_a(o.to_u32())
            .with_c(1)
            .with_cause(1);
        g.emit(ev)?;
    }
    Ok(())
}

/// The `MdfcBackLandEntersFront` fixture: any permanent that entered the
/// battlefield back face up without `TRANSFORMED` (played as a modal back-face
/// land, CR 712.9) is reset to its front face.
fn reset_modal_land_face<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let bf = zone::battlefield(g.n());
    let reset: Vec<usize> = {
        let r = g.g.regions();
        b.slots
            .iter()
            .enumerate()
            .take(r.slots.len())
            .filter_map(|(i, was)| {
                let now = r.slots[i];
                (was.zone != bf
                    && now.zone == bf
                    && now.face != 0
                    && now.status & status::TRANSFORMED == 0)
                    .then_some(i)
            })
            .collect()
    };
    for i in reset {
        g.write_slot(i, |s| s.face = 0);
    }
    Ok(())
}

/// The `PrototypeIgnoredOnBattlefield` fixture: any permanent that entered the
/// battlefield as a prototype (CR 719.3b) loses `cast_as` and resets to its
/// normal face.
fn reset_prototype_on_battlefield<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let bf = zone::battlefield(g.n());
    let reset: Vec<usize> = {
        let r = g.g.regions();
        b.slots
            .iter()
            .enumerate()
            .take(r.slots.len())
            .filter_map(|(i, was)| {
                let now = r.slots[i];
                (was.zone != bf
                    && now.zone == bf
                    && now.cast_as == gx_state::event::emit::cast_as::PROTOTYPE)
                    .then_some(i)
            })
            .collect()
    };
    for i in reset {
        g.write_slot(i, |s| {
            s.cast_as = 0;
            s.face = 0;
        });
    }
    Ok(())
}
/// [`M::FaceDownReplacesPrinted`]: a card with a face-down cast that was just
/// cast normally enters the stack face down (CR 702.37, 708.4).
fn face_down_replaces_printed<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    use gx_view::derive::Program;
    let stack = zone::stack(g.n());
    let hit: Vec<usize> = {
        let r = g.g.regions();
        b.slots
            .iter()
            .enumerate()
            .take(r.slots.len())
            .filter_map(|(i, was)| {
                let now = r.slots[i];
                (was.zone != stack
                    && now.zone == stack
                    && now.cast_as == 0
                    && g.prog.has_face_down_cast(now.card))
                .then_some(i)
            })
            .collect()
    };
    for i in hit {
        g.write_slot(i, |s| {
            s.cast_as = cast_as::FACE_DOWN;
            s.status |= status::FACE_DOWN;
            s.down = gx_view::ce::part::face_down::PLAIN;
        });
    }
    Ok(())
}

/// [`M::FaceDownResolvesUp`]: a spell cast face down that left the stack for the
/// battlefield in the action is turned face up (CR 708.4).
fn face_down_resolves_up<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    for si in 0..b.slots.len() {
        let old = b.slots[si];
        let now = g.g.regions().slots[si];
        if old.cast_as == cast_as::FACE_DOWN
            && old.zone == zone::stack(n)
            && now.zone == zone::battlefield(n)
        {
            g.write_slot(si, |s| {
                s.status &= !status::FACE_DOWN;
                s.down = 0;
            });
        }
    }
    Ok(())
}

/// The `TransformedCastShowsFront` fixture: any spell that just entered the
/// stack cast transformed (CR 712.8a) is put front face up.
fn reset_transformed_cast_on_stack<G: Layout>(
    g: &mut Game<G>,
    b: &Before,
) -> Result<(), Refusal> {
    let stack = zone::stack(g.n());
    let reset: Vec<usize> = {
        let r = g.g.regions();
        b.slots
            .iter()
            .enumerate()
            .take(r.slots.len())
            .filter_map(|(i, was)| {
                let now = r.slots[i];
                (was.zone != stack
                    && now.zone == stack
                    && now.cast_as == cast_as::TRANSFORMED)
                    .then_some(i)
            })
            .collect()
    };
    for i in reset {
        g.write_slot(i, |s| {
            s.face = 0;
            s.cast_as = 0;
        });
    }
    Ok(())
}

/// The `PrototypeNotCopiable` fixture: any token copy of a prototype card that
/// just entered the battlefield showing its prototype face (CR 719.2a) is
/// reset to the normal card's face.
fn reset_prototype_token_copy<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    use gx_view::ce::part::{Program, copy_val, layout};
    let bf = zone::battlefield(g.n());
    let reset: Vec<usize> = {
        let r = g.g.regions();
        b.slots
            .iter()
            .enumerate()
            .take(r.slots.len())
            .filter_map(|(i, was)| {
                let now = r.slots[i];
                (was.zone != bf
                    && now.zone == bf
                    && now.status & status::TOKEN != 0
                    && now.face != 0
                    && g.prog.layout(now.card) == layout::PROTOTYPE)
                    .then_some(i)
            })
            .collect()
    };
    for i in reset {
        g.write_slot(i, |s| {
            s.face = 0;
            let patch = copy_val::patch(s.base);
            s.base = copy_val::pack(s.card, 0, patch);
        });
    }
    Ok(())
}

