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
use gx_prog::spell::Timing;
use gx_prog::subtype_kinds::ty::{INSTANT, SORCERY};
use gx_state::event::{Event, EventKind, emit::CREATE_TOKEN};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, face_down};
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
    /// An effect that gives an emblem gives none (CR 114.1, 114.2, 408.2).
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
    /// Populate never checks for a creature token to copy: it makes a
    /// blank token even when the seat controls none (CR 701.36b).
    PopulateWithoutToken,
    /// A legendary token is not legendary, so the legend rule never sees
    /// it (CR 111.9).
    LegendaryTokenNameLost,
    /// Turning a face-down permanent face up leaves it face down
    /// (CR 708.8).
    TurnedUpStaysDown,
    /// A face-down permanent that leaves the battlefield is not revealed:
    /// only its controller knows what it was (CR 708.9).
    LeavingStaysHidden,
    /// A face-down permanent that leaves the battlefield is revealed with its
    /// face-down characteristics: the revealed object stays face down, so it
    /// reads as the nameless 2/2 (CR 708.12).
    RevealedStaysFaceDown,
    /// The turn-face-up special action is offered only at sorcery timing, in
    /// a main phase with nothing on the stack, instead of any time its
    /// controller has priority (CR 708.7, 116.2b).
    TurnUpOnlyMainPhase,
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
    /// token on the battlefield (CR 111.5, 304.4, 307.4).
    SpellCopyTokenCreates,
    /// Instant and sorcery faces lose those card types, so nothing knows they
    /// cannot enter (CR 400.4a, 304.4, 307.4).
    SpellTypesUnread,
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
    /// A cloaked permanent has the plain 2/2 profile without ward {2}
    /// (CR 701.58a).
    CloakNoWard,
    /// Cloaking two cards from a library cloaks only the first (CR 701.58e).
    CloakOnlyOnce,
    /// Cloaking two cards from a library cloaks both in one simultaneous batch
    /// instead of one at a time (CR 701.58e).
    CloakSimultaneous,
    /// A prohibited cloak still puts the card onto the battlefield face down
    /// (CR 701.58f).
    ProhibitedCloakStillEnters,
    /// Turning a cloaked instant or sorcery face up turns it face up instead
    /// of revealing it and leaving it face down (CR 701.58g).
    TurnUpAllowsSpell,
    /// Manifest dread does not put the unchosen card into its owner's
    /// graveyard (CR 701.62, 701.62a).
    DreadNoGraveyard,
    /// The "manifests dread" trigger listens for a permanent becoming tapped,
    /// so manifesting dread never triggers it (CR 701.62b).
    DreadTriggerSilent,
    /// A Shard token's ability draws before it scries (CR 111.10e).
    ShardDrawsFirst,
    /// A Powerstone or Vibranium token's mana carries class 0 instead of its
    /// spending restriction (CR 111.10h, 106.6, 106.6a).
    RestrictionIgnored,
    /// A Role token's static abilities are dropped (CR 111.10j, 111.10k).
    RoleStaticDropped,
    /// An attached token creation does not attach the created token to its
    /// target creature (CR 111.10j, 111.10k, 303.4f).
    RoleNotAttached,
    /// A Role token's power/toughness pump or enchantment-count bonus is
    /// dropped (CR 111.10m, 111.10p, 111.10q).
    RoleBonusLost,
    /// A Wicked Role token's graveyard trigger is silent (CR 111.10q).
    WickedNoDrain,
    /// A Virtuous Role token counts zero enchantments (CR 111.10p).
    VirtuousCountsNone,
    /// A Royal Role token drops its granted ward {1} (CR 111.10m).
    RoyalNoWard,
    /// A Sorcerer Role token's attack scry trigger is silent (CR 111.10n).
    SorcererNoScry,
    /// A Young Hero Role token's attack counter trigger is silent (CR 111.10r).
    YoungHeroNoCounter,
    /// A Role token's granted attack trigger is held by the Role Aura itself,
    /// not by the creature it enchants, so the Aura's controller controls it
    /// (CR 603.3a, 613.1f, 111.10n).
    GrantTriggerOnRole,
    /// A Mutagen token's ability does not put a +1/+1 counter on its target (CR 111.10v).
    MutagenCounterLost,
    /// A Lander token puts the found basic land onto the battlefield untapped
    /// instead of tapped (CR 111.10u).
    LanderEntersUntapped,
    /// A Lander token's ability is activated only as a sorcery (CR 111.10u
    /// gives it no such restriction).
    LanderAtSorcerySpeed,
    /// A Map token's explore puts a +1/+1 counter on the creature even when a
    /// land is revealed, as well as putting the land into hand (CR 111.10s).
    ExploreCounterOnLand,
    /// Incubate creates the Incubator token with no +1/+1 counters, so
    /// transforming it leaves a 0/0 creature that dies (CR 701.53, 701.53a).
    IncubateNoCounters,
    /// An Incubator token's transform ability does nothing (CR 111.10i,
    /// 701.53, 701.53b).
    IncubatorTransformLost,
    /// An Incubator token's transform ability is activated only as a sorcery
    /// (CR 111.10i, 701.53b give it no such restriction).
    IncubatorAtSorcerySpeed,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::KindTypesLost, &["111.10d"]),
    (
        M::KindEffectsLost,
        &[
            "111.10a", "111.10b", "111.10c", "111.10f", "111.10e", "111.10g", "111.10j", "111.10k",
            "111.10m", "111.10n", "111.10p", "111.10q", "111.10r", "111.10s", "111.10u", "111.10v",
            "111.10x", "701.53b",
        ],
    ),
    // Not 701.16a: the mutation breaks the predefined Clue kind's types, and
    // a real card's Clue is made from its printed face, which never reads
    // the kind table; "investigate N times" is proven by the `cr_compile_c`
    // investigate mutants.
    (M::KindTypesLost, &["701.16"]),
    (
        M::KindTypesLost,
        &[
            "111.10", "111.10a", "111.10b", "111.10c", "111.10d", "111.10e", "111.10f", "111.10g",
            "111.10j", "111.10k", "111.10m", "111.10n", "111.10p", "111.10q", "111.10r", "111.10s",
            "111.10u", "111.10v", "111.10x", "701.16", "701.53b", "701.7",
        ],
    ),
    (M::ManifestFaceUp, &["701.40", "701.40a", "701.40e", "708.1"]),
    (M::FaceDownKnownToAll, &["708.5"]),
    (M::ManifestEntersFaceUp, &["708.3"]),
    (M::EmblemNoneMade, &["114.1", "114.2", "408.2"]),
    (M::EmblemIsCard, &["114.3", "114.4", "114.5"]),
    (M::EmblemHasColour, &["114.3"]),
    (M::EmblemInert, &["114.4", "113.6p"]),
    (M::PopulateNone, &["701.36", "701.36a"]),
    (M::PopulateWithoutToken, &["701.36b"]),
    (M::LegendaryTokenNameLost, &["111.9"]),
    (M::TurnedUpStaysDown, &["708.8"]),
    (M::LeavingStaysHidden, &["708.9"]),
    (M::RevealedStaysFaceDown, &["708.12"]),
    (M::TurnUpOnlyMainPhase, &["708.7"]),
    (M::TokenNotAffected, &["111.6"]),
    (M::CopyStaysCard, &["111.13"]),
    (M::CantEnterStillCreatesToken, &["111.5"]),
    (M::SpellCopyTokenCreates, &["111.5", "304.4", "307.4"]),
    (M::SpellTypesUnread, &["400.4", "400.4a", "304.4", "307.4"]),
    (M::TokenReturnsAfterLeaving, &["111.8"]),
    (M::ManifestIgnoresCantEnter, &["701.40f"]),
    (M::SpellTurnsFaceUp, &["701.40g"]),
    (M::CloakNoWard, &["701.58", "701.58a"]),
    (M::CloakOnlyOnce, &["701.58e"]),
    (M::CloakSimultaneous, &["701.58e"]),
    (M::ProhibitedCloakStillEnters, &["701.58f"]),
    (M::TurnUpAllowsSpell, &["701.58g"]),
    (M::DreadNoGraveyard, &["701.62", "701.62a"]),
    (M::DreadTriggerSilent, &["701.62b"]),
    (M::ShardDrawsFirst, &["111.10e"]),
    (M::RoleStaticDropped, &["111.10j", "111.10k"]),
    (M::RoleBonusLost, &["111.10m", "111.10n", "111.10p", "111.10q"]),
    (M::WickedNoDrain, &["111.10q"]),
    (M::VirtuousCountsNone, &["111.10p"]),
    (M::RoyalNoWard, &["111.10m"]),
    (M::SorcererNoScry, &["111.10n"]),
    (M::YoungHeroNoCounter, &["111.10r"]),
    (M::GrantTriggerOnRole, &["111.10n"]),
    (M::MutagenCounterLost, &["111.10v"]),
    (M::LanderEntersUntapped, &["111.10u"]),
    (M::LanderAtSorcerySpeed, &["111.10u"]),
    (M::ExploreCounterOnLand, &["111.10s"]),
];

/// The scenario whose hand-built Incubator token the incubate mutants break.
const HAND: &str = "incubate-creates-an-incubator-with-counters";

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // The hand-built token only; a real card's is `cr_compile_incubate`'s.
    (
        M::IncubateNoCounters,
        &["701.53", "701.53a"],
        &[HAND],
    ),
    (
        M::IncubatorTransformLost,
        &["111.10i", "701.53", "701.53b"],
        &[HAND],
    ),
    (
        M::IncubatorAtSorcerySpeed,
        &["111.10i", "701.53b"],
        &[HAND],
    ),
    (
        M::StaleTokenCopyCreates,
        &["111.12"],
        &["a-token-copy-of-a-gone-object-creates-nothing"],
    ),
    // Role tokens only: CR 303.4f for an Aura card put onto the battlefield
    // is chosen for elsewhere (`AuraHostNotChosen`).
    (
        M::RoleNotAttached,
        &["111.10j", "111.10k", "303.4f"],
        &[
            "a-role-token-is-created-attached-to-a-creature",
            "a-monster-role-gives-plus-one-trample",
            "a-cursed-role-sets-base-one-one",
        ],
    ),
    // Spending restrictions only: CR 106.6 also covers rider mana that pays
    // any cost and adds an effect to a matching spell (`RiderIgnored`,
    // `RiderAnySpell`).
    (
        M::RestrictionIgnored,
        &["111.10h", "106.6", "106.6a"],
        &[
            "a-powerstone-token-mana-still-pays-for-an-ability",
            "a-powerstone-token-cannot-pay-for-a-nonartifact-spell",
            "a-vibranium-token-is-indestructible-and-makes-restricted-mana",
            "mana-spent-only-on-a-subtype-spell",
            "mana-spent-on-a-subtype-spell-or-its-sources-ability",
            "a-real-red-mana-pays-only-a-creature-spell",
            "a-real-dragon-creature-mana-pays-no-kindred-spell",
        ],
    ),
];

/// The module each declared wrong engine breaks (`Mutation::homes`); required
/// for mutations that kill a scenario citing a section-303 id (`cite_homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::KindEffectsLost, "gx-prog::table"),
    (M::KindTypesLost, "gx-prog::table"),
    (M::RoleStaticDropped, "gx-prog::table"),
    (M::RoleNotAttached, "gx-prog::table"),
    (M::RoleNotAttached, "gx-core::control::choose"),
    (M::RoleBonusLost, "gx-prog::table"),
    (M::WickedNoDrain, "gx-prog::table"),
    (M::VirtuousCountsNone, "gx-prog::table"),
    (M::RoyalNoWard, "gx-prog::table"),
    (M::SorcererNoScry, "gx-prog::table"),
    (M::YoungHeroNoCounter, "gx-prog::table"),
    (M::GrantTriggerOnRole, "gx-prog::table"),
    (M::MutagenCounterLost, "gx-prog::table"),
    (M::LanderEntersUntapped, "gx-prog::table"),
    (M::LanderAtSorcerySpeed, "gx-prog::table"),
    (M::TurnUpOnlyMainPhase, "gx-core::control::special"),
];

/// The main-phase steps of the turn plan (`02` step order: untap, upkeep,
/// draw, main1, begin-combat, ...).
const MAIN1: u8 = 3;
const MAIN2: u8 = 9;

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
    fn row(self, _ctx: &super::hooks::FaceCtx<'_>, face: &mut Face, _timing: &mut Timing) {
        if self == M::SpellTypesUnread {
            face.types &= !(INSTANT | SORCERY);
        }
    }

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
        if self == M::TurnUpOnlyMainPhase {
            // CR 708.7 broken: the special action is answered only in a main
            // phase with an empty stack, so a turn-up with a spell on the
            // stack or outside a main phase does nothing.
            let [Arg::Handle(_), Arg::Word(w)] = a.args.as_slice() else {
                return None;
            };
            if a.verb != Verb::Play || w != "up" {
                return None;
            }
            let (main, busy) = {
                let r = g.g.regions();
                let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
                (
                    matches!(r.turn_plan.cursor, MAIN1 | MAIN2),
                    !stack.is_empty(),
                )
            };
            return (busy || !main).then_some(0);
        }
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
            M::RevealedStaysFaceDown => keep_left_face_down(g, b),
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
            M::TokenReturnsAfterLeaving => respawn_ceased_tokens(g, b)?,
            M::ProhibitedCloakStillEnters => cloak_despite_prohibition(g, b)?,
            M::TurnUpAllowsSpell => turn_up_revealed_spells(g, b)?,
            M::DreadNoGraveyard => return_dread_graveyard(g, b, &fresh)?,
            _ => {}
        }
        Ok(())
    }
}

/// The `RevealedStaysFaceDown` fixture (CR 708.12): a face-down permanent
/// that left its zone is put back face down, so it is never revealed.
fn keep_left_face_down<G: Layout>(g: &mut Game<G>, b: &Before) {
    let left: Vec<usize> = {
        let now = g.g.regions().slots;
        b.slots
            .iter()
            .zip(now.iter())
            .enumerate()
            .filter(|(_, (was, is))| was.status & status::FACE_DOWN != 0 && is.zone != was.zone)
            .map(|(i, _)| i)
            .collect()
    };
    for si in left {
        g.write_slot(si, |s| s.status |= status::FACE_DOWN);
    }
}

/// The `TokenReturnsAfterLeaving` fixture (CR 111.8): a token that left the
/// battlefield and ceased to exist is put back on the battlefield.
fn respawn_ceased_tokens<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    let bf = zone::battlefield(n);
    let ceased: Vec<(u16, u8, u8)> = {
        let now = g.g.regions().slots;
        b.slots
            .iter()
            .zip(now.iter())
            .filter(|(was, is)| {
                was.status & status::TOKEN != 0 && was.zone == bf && is.zone == zone::NONE
            })
            .map(|(was, _)| (was.card, was.face, was.owner()))
            .collect()
    };
    for (card, face, owner) in ceased {
        spawn_token(g, card, face, owner)?;
    }
    Ok(())
}

/// The `ProhibitedCloakStillEnters` fixture (CR 701.58f): when a spell
/// leaves the stack while `Stub Cant Enter` is on the battlefield, put the
/// top card of its owner's library onto the battlefield face down with cloak.
fn cloak_despite_prohibition<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let (seat, top, bf) = {
        let r = g.g.regions();
        let (stack, bf) = (zone::stack(r.n), zone::battlefield(r.n));
        let barred = r
            .slots
            .iter()
            .any(|s| s.zone == bf && s.card == gx_view::repl_index::stub::CANT_ENTER);
        if !barred {
            return Ok(());
        }
        let Some(owner) = b.slots.iter().enumerate().find_map(|(i, was)| {
            (was.zone == stack && r.slots.get(i).is_some_and(|s| s.zone != stack))
                .then_some(was.owner())
        }) else {
            return Ok(());
        };
        let lib = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(owner)));
        let Some(&slot) = lib.first() else {
            return Ok(());
        };
        let inc = r.slots[usize::from(slot)].incarnation;
        (owner, ObjRef { slot, incarnation: inc }, bf)
    };
    let _ = seat;
    let after = ObjRef {
        slot: top.slot,
        incarnation: top.incarnation.wrapping_add(1),
    };
    g.emit(Event::zone_move(
        0,
        top.to_u32(),
        pack_dest(bf, Pos::Top),
        Cause::Effect,
    ))?;
    g.emit(
        Event::new(EventKind::TurnFaceDown, 0)
            .with_a(after.to_u32())
            .with_cause(face_down::CLOAK),
    )?;
    Ok(())
}

/// The `TurnUpAllowsSpell` fixture (CR 701.58g): a face-down permanent that
/// was revealed instead of turning face up is turned face up anyway.
fn turn_up_revealed_spells<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let revealed: Vec<ObjRef> = {
        let r = g.g.regions();
        let bf = zone::battlefield(r.n);
        b.slots
            .iter()
            .zip(r.slots.iter())
            .enumerate()
            .filter(|(_, (was, is))| {
                was.zone == bf
                    && is.zone == bf
                    && was.status & status::FACE_DOWN != 0
                    && is.status & status::FACE_DOWN != 0
                    && is.known != was.known
            })
            .map(|(i, (_, is))| ObjRef {
                slot: i as u16,
                incarnation: is.incarnation,
            })
            .collect()
    };
    for o in revealed {
        g.emit(Event::new(EventKind::TurnFaceUp, 0).with_a(o.to_u32()))?;
    }
    Ok(())
}

/// The `DreadNoGraveyard` fixture (CR 701.62, 701.62a): when a card moved
/// from a library to a graveyard alongside a new face-down permanent, move
/// it back onto the top of its owner's library.
fn return_dread_graveyard<G: Layout>(
    g: &mut Game<G>,
    b: &Before,
    fresh: &[usize],
) -> Result<(), Refusal> {
    if fresh.is_empty() {
        return Ok(());
    }
    let milled: Vec<(ObjRef, u8)> = {
        let r = g.g.regions();
        b.slots
            .iter()
            .zip(r.slots.iter())
            .enumerate()
            .filter(|(_, (was, is))| {
                let owner = usize::from(is.owner());
                was.zone == zone::library(owner) && is.zone == zone::graveyard(owner)
            })
            .map(|(i, (_, is))| {
                (
                    ObjRef {
                        slot: i as u16,
                        incarnation: is.incarnation,
                    },
                    is.owner(),
                )
            })
            .collect()
    };
    for (o, owner) in milled {
        let lib = zone::library(usize::from(owner));
        g.emit(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(lib, Pos::Top),
            Cause::Effect,
        ))?;
    }
    Ok(())
}
