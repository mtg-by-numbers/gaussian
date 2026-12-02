//! `gx-scenario::run::engine::mutant::cr2_pwbattle`: the wrong engines of the
//! wave-2 `pwbattle` lane (planeswalkers and battles). Only this group's
//! hooks run while one of its mutations is active.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::spell::Timing;
use gx_state::event::{Event, EventKind};
use gx_view::ce::part::{Face, attach};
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
    /// Every battle's protector is forced to its controller (CR 310.9d, 310.12a).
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
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (
        M::NoBattleType,
        &["310.5", "310.6", "310.8", "120.3h", "704.5w"],
    ),
    (M::ProtectorMoved, &["310.9b", "310.9c"]),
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
    (M::ProtectorIsController, &["310.9d", "310.12a"]),
    (
        M::SiegeNotSiege,
        &["310.7", "310.12", "310.12a", "310.12b", "704.5v"],
    ),
    (M::SiegeBackFaceUncastable, &["310.12b"]),
    (M::EnterCountersIgnored, &["614.1c", "122.6"]),
    (M::EnterXIgnored, &["107.3m"]),
    (M::EnterTappedIgnored, &["614.1d"]),
];

impl Hooks for M {
    fn row(self, _d: &crate::dsl::Def, face: &mut Face, timing: &mut Timing) {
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
        _b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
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
        let bf = gx_state::zone::battlefield(n);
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
                let o = gx_state::store::ObjRef {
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
