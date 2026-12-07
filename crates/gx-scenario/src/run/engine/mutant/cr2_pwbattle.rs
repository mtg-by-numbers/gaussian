//! `gx-scenario::run::engine::mutant::cr2_pwbattle`: the wrong engines of the
//! wave-2 `pwbattle` lane (planeswalkers and battles). Only this group's
//! hooks run while one of its mutations is active.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::spell::Timing;
use gx_state::event::emit::{protector_of, with_protector};
use gx_state::event::{Event, EventKind};
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::ce::part::{Face, Program, attach};
use gx_view::derive::Buffer;
use gx_view::sba_cand::counter;
use std::any::Any;

/// Battle card-type bit (02-signature `types` bit 1).
const BATTLE: u16 = 1 << 1;
/// Instant card-type bit (02-signature `types` bit 6).
const INSTANT: u16 = 1 << 6;
/// Planeswalker card-type bit (02-signature `types` bit 11).
const PLANESWALKER: u16 = 1 << 11;

group! {
    Cr2Pwbattle;
    /// No card is a battle: nothing attacks one, damage to it removes no
    /// defense counters and none with 0 defense is put into a graveyard
    /// (CR 310.5, 310.6, 310.8, 120.3h).
    NoBattleType,
    /// A battle is controlled by the seat after its owner, so its protector
    /// is another seat (CR 310.9b).
    ProtectorMoved,
    /// A battle's protector is not the defending player for blocks: its
    /// controller is, so the protector's creatures are not offered to block
    /// the battle (CR 310.9d).
    ProtectorCannotBlock,
    /// A protector may attack the battle it protects, as though it were not
    /// the defending player (CR 310.9b).
    ProtectorMayAttack,
    /// A new protector is written beside the old one instead of replacing it:
    /// the first protector stays (CR 310.9f).
    ProtectorKeptOldest,
    /// A battle is cast at instant speed (CR 310.1).
    BattlesAtInstantSpeed,
    /// A battle reads as an Equipment: it stays attached to its host (CR 310.10).
    BattleStaysAttached,
    /// Defense counters vanish from a battle the moment they are put there:
    /// its defense is not its counters (CR 310.4c, 122.1g).
    DefenseNotCounters,
    /// Loyalty counters vanish from a planeswalker: its loyalty is not its
    /// counters (CR 306.5c, 122.1e).
    LoyaltyNotCounters,
    /// A planeswalker enters with no loyalty counters (CR 209.1, 306.5, 306.5b).
    NoLoyaltyEntry,
    /// A battle enters with no defense counters (CR 210.1, 310.4, 310.4b).
    NoDefenseEntry,
    /// A planeswalker spell resolves as an instant does: to the graveyard (CR 306.2).
    PlaneswalkerSpellFizzles,
    /// A battle spell resolves as an instant does: to the graveyard (CR 310.2).
    BattleSpellFizzles,
    /// Every battle's protector is cleared to none after each action
    /// (CR 310.9, 310.9a, 310.11, 704.5x, 704.5y).
    ProtectorCleared,
    /// Every battle's protector is forced to its controller (proves CR 310.12a only).
    ProtectorIsController,
    /// The Siege subtype is ignored (CR 310.7, 310.12, 310.12a, 310.12b, 704.5v).
    SiegeNotSiege,
    /// A def's `enters-with` counters are left off its entry (CR 614.1c, 122.6).
    EnterCountersIgnored,
    /// An `enters-with ... x` amount reads 0, not the spell's X (CR 107.3m).
    EnterXIgnored,
    /// A permanent's own enters-tapped replacement is dropped: it enters
    /// untapped, CR 614.1d.
    EnterTappedIgnored,
    /// Transforming back faces lose their spell row so Sieges cannot be cast
    /// transformed by their defeat trigger (CR 310.12b).
    SiegeBackFaceUncastable,
    /// Entering replacements see the object as it was before the move, not as
    /// it will exist on the battlefield: a card turned face up as it enters
    /// skips its own entry, a card turned face down as it enters keeps its
    /// front face's (CR 614.12).
    EntryReadsTheOldFace,
    /// A def's `grant-entry` records are left off its row: other permanents
    /// enter with no granted counters (CR 614.1c).
    EntryGrantsIgnored,
    /// A `grant-entry chosen` record is read as a grant naming no type: every
    /// other permanent its controller puts onto the battlefield gets the
    /// counters, not only those of the creature type it chose (CR 614.1c,
    /// 607.2).
    EntryGrantIgnoresChosenType,
    /// An `enters-tapped-unless-opponents` condition is dropped: the
    /// permanent enters untapped however many opponents its controller has
    /// (CR 614.1c, 102.2).
    EnterConditionIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (
        M::NoBattleType,
        &["310.5", "310.6", "310.8", "120.3h", "704.5w"],
    ),
    (M::ProtectorMoved, &["310.9b", "310.9c"]),
    (M::ProtectorCannotBlock, &["310.9d"]),
    (M::ProtectorKeptOldest, &["310.9f"]),
    (M::BattlesAtInstantSpeed, &["310.1"]),
    (M::BattleStaysAttached, &["310.10"]),
    (M::DefenseNotCounters, &["310.4c", "122.1g"]),
    (M::LoyaltyNotCounters, &["306.5c", "122.1e"]),
    (M::NoLoyaltyEntry, &["209.1", "306.5", "306.5b"]),
    (M::NoDefenseEntry, &["210.1", "310.4", "310.4b"]),
    (M::PlaneswalkerSpellFizzles, &["306.2"]),
    (M::BattleSpellFizzles, &["310.2"]),
    (
        M::ProtectorCleared,
        &["310.9", "310.9a", "310.11", "704.5x", "704.5y"],
    ),
    (M::ProtectorIsController, &["310.12a"]),
    (
        M::SiegeNotSiege,
        &["310.7", "310.12", "310.12a", "310.12b", "704.5v"],
    ),
    (M::SiegeBackFaceUncastable, &["310.12b"]),
    (M::EnterXIgnored, &["107.3m"]),
    (M::EnterTappedIgnored, &["614.1d"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ProtectorMayAttack,
        &["310.9b"],
        &["the-protector-cannot-attack-its-battle"],
    ),
    (
        M::EnterCountersIgnored,
        &["614.1c", "122.6"],
        &[
            "a-permanent-enters-with-counters-already-on-it",
            "an-x-spell-enters-with-x-counters",
        ],
    ),
    (
        M::EntryReadsTheOldFace,
        &["614.12"],
        &[
            "a-face-down-exiled-walker-enters-face-up-with-loyalty",
            "a-face-down-exiled-battle-enters-face-up-with-defense",
            "a-manifested-card-ignores-its-front-face-entry",
        ],
    ),
    (
        M::EntryGrantsIgnored,
        &["614.1c", "708.2a"],
        &[
            "other-angels-enter-with-a-counter-per-angel",
            "a-face-down-creature-gets-a-creature-entry-grant",
        ],
    ),
    (
        M::EntryGrantIgnoresChosenType,
        &["614.1c", "607.2"],
        &["other-creatures-of-the-chosen-type-enter-with-a-counter"],
    ),
    (
        M::EnterConditionIgnored,
        &["614.1c", "102.3"],
        &["enters-tapped-unless-two-opponents-counts-those-still-in-the-game"],
    ),
];

impl Hooks for M {
    fn row(self, _ctx: &super::hooks::FaceCtx<'_>, face: &mut Face, timing: &mut Timing) {
        match self {
            M::NoBattleType => face.types &= !BATTLE,
            M::BattlesAtInstantSpeed if face.types & BATTLE != 0 => *timing = Timing::Instant,
            M::BattleStaysAttached if face.types & BATTLE != 0 => {
                face.types &= !BATTLE;
                face.attach = attach::EQUIPMENT;
            }
            M::PlaneswalkerSpellFizzles if face.types & PLANESWALKER != 0 => {
                face.types = INSTANT;
            }
            M::BattleSpellFizzles if face.types & BATTLE != 0 => {
                face.types = INSTANT;
            }
            _ => {}
        }
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self == M::EntryReadsTheOldFace {
            return entry_reads_old_face(g, b);
        }
        if self == M::ProtectorCannotBlock {
            return protector_cannot_block(g);
        }
        if self == M::ProtectorMayAttack {
            protector_may_attack(g);
            return Ok(());
        }
        if self == M::ProtectorKeptOldest {
            protector_kept_oldest(g, b);
            return Ok(());
        }
        let (bit, id) = match self {
            M::ProtectorMoved
            | M::ProtectorCleared
            | M::ProtectorIsController
            | M::DefenseNotCounters => (BATTLE, counter::DEFENSE),
            M::LoyaltyNotCounters => (PLANESWALKER, counter::LOYALTY),
            _ => return Ok(()),
        };
        gx_view::chars::pull(&*g.g, &mut *g.d, &g.prog, &mut *g.walk).ok();
        let n = g.n();
        let bf = zone::battlefield(n);
        for si in 0..g.g.regions().slots.len() {
            let s = g.g.regions().slots[si];
            let typed = s.zone == bf
                && gx_view::chars::get(&g.d.view(), si)
                    .is_some_and(|e| gx_view::chars::types(&e) & bit != 0);
            if !typed {
                continue;
            }
            if self == M::ProtectorMoved {
                let to = (s.owner() + 1) % n as u8;
                g.write_slot(si, |x| {
                    x.set_controller(to);
                    x.cmdr = gx_state::event::emit::with_protector(x.cmdr, Some(to));
                });
            } else if self == M::ProtectorCleared {
                g.write_slot(si, |x| {
                    x.cmdr = gx_state::event::emit::with_protector(x.cmdr, None);
                });
            } else if self == M::ProtectorIsController {
                let ctl = s.controller();
                g.write_slot(si, |x| {
                    x.cmdr = gx_state::event::emit::with_protector(x.cmdr, Some(ctl));
                });
            } else if gx_view::sba_cand::counters_in(g.g.facts().counter_spill, &s, id) > 0 {
                let o = ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                };
                let c = u32::from(id) | 0xFFFF << 8;
                let ev = Event::new(EventKind::RemoveCounters, 0)
                    .with_a(o.to_u32())
                    .with_c(c);
                g.emit(ev)?;
            }
        }
        Ok(())
    }
}

/// A non-Siege battle whose protector is its own controller is re-designated
/// to another seat, so its protector may attack it (CR 310.9b broken).
fn protector_may_attack<G: Layout>(g: &mut Game<G>) {
    let n = g.n();
    let bf = zone::battlefield(n);
    let n = n as u8;
    let who: Vec<usize> = g
        .g
        .regions()
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.zone == bf && protector_of(s.cmdr) == Some(s.controller()))
        .map(|(si, _)| si)
        .collect();
    for si in who {
        let ctl = g.g.regions().slots[si].controller();
        let to = (ctl + 1) % n;
        g.write_slot(si, |x| x.cmdr = with_protector(x.cmdr, Some(to)));
    }
}

/// Restores each battle's protector before the action, so a new protector
/// never replaces the old one (CR 310.9f broken).
fn protector_kept_oldest<G: Layout>(g: &mut Game<G>, b: &Before) {
    let bf = zone::battlefield(g.n());
    let keep: Vec<(usize, u8)> = {
        let r = g.g.regions();
        r.slots
            .iter()
            .zip(&b.slots)
            .enumerate()
            .filter_map(|(si, (now, old))| {
                let p = protector_of(old.cmdr)?;
                (now.zone == bf
                    && now.incarnation == old.incarnation
                    && protector_of(now.cmdr) != Some(p))
                .then_some((si, p))
            })
            .collect()
    };
    for (si, p) in keep {
        g.write_slot(si, |x| x.cmdr = with_protector(x.cmdr, Some(p)));
    }
}

/// Clears the protector of every battle an attacker is attacking, after the
/// attack is declared: the battle's controller becomes its defending player,
/// so the protector is not offered to block for it (CR 310.9d broken).
fn protector_cannot_block<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    use gx_state::event::designation;
    use gx_state::event::emit::{combat_role, protector_of};
    let bf = zone::battlefield(g.n());
    let targets: Vec<u32> = g
        .g
        .regions()
        .combatants
        .iter()
        .filter(|c| c.obj != 0 && c.flags & combat_role::MASK == combat_role::ATTACKER)
        .map(|c| c.target)
        .filter(|&t| t >= gx_core::exec::SEAT_LIMIT)
        .collect();
    for t in targets {
        let o = ObjRef::from_u32(t);
        let si = usize::from(o.slot);
        let Some(sl) = g.g.regions().slots.get(si) else {
            continue;
        };
        if sl.zone != bf || sl.incarnation != o.incarnation || protector_of(sl.cmdr).is_none() {
            continue;
        }
        let ev = Event::new(EventKind::Undesignate, 0)
            .with_a(t)
            .with_c(u32::from(designation::PROTECTOR));
        g.emit(ev)?;
    }
    Ok(())
}

/// For each slot that entered the battlefield from another zone and changed
/// face-down status during the move: strip printed loyalty/defense when it was
/// face down before, or add its front face's printed loyalty/defense when it
/// was face up before (CR 614.12 broken).
fn entry_reads_old_face<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let bf = zone::battlefield(g.n());
    let moved: Vec<(usize, bool)> = {
        let now = g.g.regions().slots;
        b.slots
            .iter()
            .zip(now.iter())
            .enumerate()
            .filter(|(_, (was, is))| was.zone != zone::NONE && was.zone != bf && is.zone == bf)
            .filter_map(|(si, (was, is))| {
                let was_down = was.status & status::FACE_DOWN != 0;
                let is_down = is.status & status::FACE_DOWN != 0;
                (was_down != is_down).then_some((si, was_down))
            })
            .collect()
    };
    for (si, was_down) in moved {
        if was_down {
            for id in [counter::LOYALTY, counter::DEFENSE] {
                let s = g.g.regions().slots[si];
                if gx_view::sba_cand::counters_in(g.g.facts().counter_spill, &s, id) > 0 {
                    let o = ObjRef {
                        slot: si as u16,
                        incarnation: s.incarnation,
                    };
                    let ev = Event::new(EventKind::RemoveCounters, 0)
                        .with_a(o.to_u32())
                        .with_c(u32::from(id) | 0xFFFF << 8);
                    g.emit(ev)?;
                }
            }
        } else {
            let s = g.g.regions().slots[si];
            let o = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            };
            let face = g.prog.face(s.card, 0);
            let entry = g.prog.entry(s.card, 0);
            for k in 0..2 {
                if let Some((id, n)) = entry.counter(k, 0)
                    && ((id == counter::LOYALTY && face.types & PLANESWALKER != 0)
                        || (id == counter::DEFENSE && face.types & BATTLE != 0))
                {
                    let ev = Event::new(EventKind::AddCounters, 0)
                        .with_a(o.to_u32())
                        .with_c(u32::from(id) | u32::from(n) << 8);
                    g.emit(ev)?;
                }
            }
        }
    }
    Ok(())
}
