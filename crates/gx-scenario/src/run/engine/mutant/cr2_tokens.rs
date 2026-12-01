//! `gx-scenario::run::engine::mutant::cr2_tokens`: the wrong engines of the
//! wave-2 `tokens` lane (CR 111.10, 114, 701.40, 708). A fixture, never a
//! game. The store edits run in [`Hooks::after`](super::hooks::Hooks::after),
//! once after the action that made the object; only this group's hooks run
//! while one of its mutations is active.

use super::super::{Game, Layout};
use super::Before;
use crate::dsl::{Action, Arg, Verb};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::event::{Event, emit::CREATE_TOKEN};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::Program;
use gx_view::sba_cand::ty::PERMANENT;
use std::any::Any;

group! {
    Cr2Tokens;
    /// A predefined token's abilities do nothing: each ability's effect is
    /// blank (CR 111.10a, 111.10b, 111.10c, 111.10f, 111.10g, 111.10x).
    KindEffectsLost,
    /// A predefined token has none of its card types (CR 111.10).
    KindTypesLost,
    /// A manifested card is turned face up as soon as it is on the
    /// battlefield (CR 701.40a, 708.2a).
    ManifestFaceUp,
    /// Every player may look at a face-down permanent (CR 708.5).
    FaceDownKnownToAll,
    /// A card put onto the battlefield face down is face up as it enters,
    /// so its enters-the-battlefield ability triggers (CR 708.3).
    ManifestEntersFaceUp,
    /// An effect that gives an emblem gives none (CR 114.1, 114.2).
    EmblemNoneMade,
    /// An emblem has a card type, so it is a card in the command zone
    /// (CR 114.3, 114.5).
    EmblemIsCard,
    /// An emblem has a colour (CR 114.3).
    EmblemHasColour,
    /// An emblem's abilities do nothing in the command zone (CR 114.4).
    EmblemInert,
    /// Populate copies nothing (CR 701.36a).
    PopulateNone,
    /// A legendary token is not legendary, so the legend rule never sees
    /// it (CR 111.9).
    LegendaryTokenNameLost,
    /// Turning a face-down permanent face up leaves it face down
    /// (CR 708.8).
    TurnedUpStaysDown,
    /// A face-down permanent that leaves the battlefield is not revealed:
    /// only its controller knows what it was (CR 708.9).
    LeavingStaysHidden,
    /// A token is no legal target of a spell that targets creatures: the
    /// cast naming one is not made (CR 111.6).
    TokenNotAffected,
    /// A copy of a permanent spell enters the battlefield as a card, not a
    /// token (CR 111.13).
    CopyStaysCard,
    /// A "can't enter" prohibition is ignored, so the token is still created
    /// (CR 111.5).
    CantEnterStillCreatesToken,
    /// `CREATE_TOKEN_COPY` of an instant or sorcery card wrongly creates a
    /// token on the battlefield (CR 111.5).
    SpellCopyTokenCreates,
    /// A token that left the battlefield returns to the battlefield instead
    /// of staying in its zone and ceasing to exist (CR 111.8).
    TokenReturnsAfterLeaving,
    /// `CREATE_TOKEN_COPY` of a nonexistent (stale) object wrongly creates a
    /// token (CR 111.12).
    StaleTokenCopyCreates,
    /// Manifest ignores a prohibition on entering the battlefield and still
    /// puts the top card onto the battlefield face down (CR 701.40f).
    ManifestIgnoresCantEnter,
    /// A manifested instant or sorcery card turns face up instead of being
    /// revealed and left face down (CR 701.40g).
    SpellTurnsFaceUp,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (
        M::KindEffectsLost,
        &["111.10a", "111.10b", "111.10c", "111.10f", "111.10g", "111.10x"],
    ),
    (
        M::KindTypesLost,
        &[
            "111.10", "111.10a", "111.10b", "111.10c", "111.10d", "111.10f", "111.10g", "111.10x",
            "701.16", "701.16a", "701.7",
        ],
    ),
    (M::ManifestFaceUp, &["701.40", "701.40a", "701.40e", "708.1"]),
    (M::FaceDownKnownToAll, &["708.5"]),
    (M::ManifestEntersFaceUp, &["708.3"]),
    (M::EmblemNoneMade, &["114.1", "114.2"]),
    (M::EmblemIsCard, &["114.3", "114.4", "114.5"]),
    (M::EmblemHasColour, &["114.3"]),
    (M::EmblemInert, &["114.4"]),
    (M::PopulateNone, &["701.36", "701.36a"]),
    (M::LegendaryTokenNameLost, &["111.9"]),
    (M::TurnedUpStaysDown, &["708.8"]),
    (M::LeavingStaysHidden, &["708.9"]),
    (M::TokenNotAffected, &["111.6"]),
    (M::CopyStaysCard, &["111.13"]),
    (M::CantEnterStillCreatesToken, &["111.5"]),
    (M::SpellCopyTokenCreates, &["111.5"]),
    (M::TokenReturnsAfterLeaving, &["111.8"]),
    (M::StaleTokenCopyCreates, &["111.12"]),
    (M::ManifestIgnoresCantEnter, &["701.40f"]),
    (M::SpellTurnsFaceUp, &["701.40g"]),
];

/// Emits a token onto the battlefield for a wrong-engine mutant.
fn spawn_token<G: Layout>(g: &mut Game<G>, card: u16, face: u8, owner: u8) -> Result<(), Refusal> {
    let (slot, bf) = {
        let r = g.g.regions();
        let Some(slot) = (0..r.slots.len()).find(|&i| zone::bit(r.free, i)) else {
            return Ok(());
        };
        (slot, zone::battlefield(r.n))
    };
    let ev = Event::zone_move(
        0,
        slot as u32 | u32::from(card) << 16,
        pack_dest(bf, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(face) << 16 | u32::from(owner) << 24)
    .with_flags(CREATE_TOKEN);
    g.emit(ev)?;
    Ok(())
}

impl super::hooks::Hooks for M {
    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        if code != Opcode::CreateTokenCopy {
            return None;
        }
        let src = ObjRef::from_u32(regs[1]);
        let owner = regs[2] as u8;
        match self {
            M::StaleTokenCopyCreates => {
                let card = {
                    let r = g.g.regions();
                    if store::resolve(r.slots, src).is_some() {
                        return None;
                    }
                    r.slots
                        .get(usize::from(src.slot))
                        .map_or(0, |s| s.card)
                };
                let _ = spawn_token(g, card, 0, owner);
                Some(1)
            }
            M::SpellCopyTokenCreates => {
                let (card, face) = {
                    let r = g.g.regions();
                    let si = store::resolve(r.slots, src)?;
                    let s = r.slots.get(usize::from(si))?;
                    (s.card, s.face)
                };
                let types = g.prog.face(card, face).types;
                if types == 0 || types & PERMANENT != 0 {
                    return None;
                }
                let _ = spawn_token(g, card, face, owner);
                Some(1)
            }
            _ => None,
        }
    }
    fn decide<G: Layout>(self, g: &mut Game<G>, a: &Action) -> Option<u32> {
        if self == M::ManifestIgnoresCantEnter {
            let n = g.g.regions().slots.len();
            for si in 0..n {
                if g.g.regions().slots[si].card == gx_view::repl_index::stub::CANT_ENTER {
                    g.write_slot(si, |s| s.card = gx_view::trig_index::stub::VANILLA);
                }
            }
            return None;
        }
        if self != M::TokenNotAffected || a.verb != Verb::Cast {
            return None;
        }
        let token = a.args.iter().skip(1).any(|x| match x {
            Arg::Handle(h) => g
                .follow(h)
                .is_some_and(|si| g.g.regions().slots[si].status & status::TOKEN != 0),
            _ => false,
        });
        token.then_some(0)
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        let fresh: Vec<usize> = {
            let now = g.g.regions().slots;
            b.slots
                .iter()
                .zip(now.iter())
                .enumerate()
                .filter(|(_, (was, is))| {
                    was.status & status::FACE_DOWN == 0 && is.status & status::FACE_DOWN != 0
                })
                .map(|(i, _)| i)
                .collect()
        };
        match self {
            M::ManifestFaceUp | M::ManifestEntersFaceUp => {
                for si in fresh {
                    g.write_slot(si, |s| s.status &= !status::FACE_DOWN);
                }
            }
            M::TurnedUpStaysDown => {
                let up: Vec<usize> = {
                    let now = g.g.regions().slots;
                    b.slots
                        .iter()
                        .zip(now.iter())
                        .enumerate()
                        .filter(|(_, (was, is))| {
                            was.status & status::FACE_DOWN != 0 && is.status & status::FACE_DOWN == 0
                        })
                        .map(|(i, _)| i)
                        .collect()
                };
                for si in up {
                    g.write_slot(si, |s| s.status |= status::FACE_DOWN);
                }
            }
            M::LeavingStaysHidden => {
                let left: Vec<(usize, u8)> = {
                    let now = g.g.regions().slots;
                    b.slots
                        .iter()
                        .zip(now.iter())
                        .enumerate()
                        .filter(|(_, (was, is))| {
                            was.status & status::FACE_DOWN != 0 && is.zone != was.zone
                        })
                        .map(|(i, (was, _))| (i, was.owner()))
                        .collect()
                };
                for (si, owner) in left {
                    g.write_slot(si, |s| s.known = 1 << owner);
                }
            }
            M::CopyStaysCard => {
                let n = g.n();
                let entered: Vec<usize> = {
                    let now = g.g.regions().slots;
                    b.slots
                        .iter()
                        .zip(now.iter())
                        .enumerate()
                        .filter(|(_, (was, is))| {
                            was.zone == zone::stack(n)
                                && is.zone == zone::battlefield(n)
                                && is.status & status::TOKEN != 0
                        })
                        .map(|(i, _)| i)
                        .collect()
                };
                for si in entered {
                    g.write_slot(si, |s| s.status &= !status::TOKEN);
                }
            }
            M::FaceDownKnownToAll => {
                for si in fresh {
                    g.write_slot(si, |s| s.known = u8::MAX);
                }
            }
            M::TokenReturnsAfterLeaving => {
                let n = g.n();
                let bf = zone::battlefield(n);
                let ceased: Vec<(u16, u8, u8)> = {
                    let now = g.g.regions().slots;
                    b.slots
                        .iter()
                        .zip(now.iter())
                        .filter(|(was, is)| {
                            was.status & status::TOKEN != 0
                                && was.zone == bf
                                && is.zone == zone::NONE
                        })
                        .map(|(was, _)| (was.card, was.face, was.owner()))
                        .collect()
                };
                for (card, face, owner) in ceased {
                    spawn_token(g, card, face, owner)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}
