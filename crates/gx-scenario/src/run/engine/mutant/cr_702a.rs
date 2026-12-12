//! `gx-scenario::run::engine::mutant::cr_702a`: wrong engines for the
//! keyword abilities that are static, with redundant instances (CR 702.2 to
//! 702.20). Each reads the card table wrongly like the keyword group: the
//! def's keyword bit is dropped from its layer-0 face, so a creature that
//! prints the keyword twice behaves as one without it. A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_view::ce::part::Program;
use gx_view::chars::kw;

group! {
    Cr702a;
    /// The card table drops lifelink (CR 702.15a, 702.15f).
    LifelinkInstancesDropped,
    /// The card table drops double strike (CR 702.4a, 702.4e).
    DoubleStrikeInstancesDropped,
    /// The card table drops first strike (CR 702.7a, 702.7d).
    FirstStrikeInstancesDropped,
    /// The card table drops defender (CR 702.3a, 702.3c).
    DefenderInstancesDropped,
    /// The card table drops flying (CR 702.9a, 702.9c).
    FlyingInstancesDropped,
    /// The card table drops reach (CR 702.17a, 702.17c).
    ReachInstancesDropped,
    /// The card table drops haste (CR 702.10a, 702.10d).
    HasteInstancesDropped,
    /// The card table drops vigilance (CR 702.20a, 702.20c).
    VigilanceInstancesDropped,
    /// The card table drops indestructible (CR 702.12c).
    IndestructibleInstancesDropped,
    /// The card table drops deathtouch (CR 702.2a, 702.2f).
    DeathtouchInstancesDropped,
    /// The card table drops trample (CR 702.19a, 702.19g).
    TrampleInstancesDropped,
    /// The card table drops flash (CR 702.8b).
    FlashInstancesDropped,
    /// The card table drops hexproof (CR 702.11a, 702.11h).
    HexproofInstancesDropped,
    /// The card table drops shroud (CR 702.18b).
    ShroudInstancesDropped,
    /// The card table drops intimidate (CR 702.13a, 702.13c).
    IntimidateInstancesDropped,
    /// The card table drops landwalk (CR 702.14a, 702.14b, 702.14d, 702.14e).
    LandwalkInstancesDropped,
    /// The card table drops protection (CR 702.16a, 702.16d, 702.16g, 702.16m).
    ProtectionInstancesDropped,
    /// The card table drops shadow (CR 702.28a, 702.28c).
    ShadowInstancesDropped,
    /// The card table drops horsemanship (CR 702.31a, 702.31c).
    HorsemanshipInstancesDropped,
    /// The card table drops fear (CR 702.36a, 702.36c).
    FearInstancesDropped,
    /// The card table drops skulk (CR 702.118a, 702.118c).
    SkulkInstancesDropped,
    /// The card table drops menace (CR 702.111a, 702.111c).
    MenaceInstancesDropped,
    /// The card table drops wither (CR 702.80a, 702.80d).
    WitherInstancesDropped,
    /// The card table drops infect (CR 702.90a, 702.90f).
    InfectInstancesDropped,
    /// The card table drops trample: a blocked creature whose blockers are
    /// gone deals nothing (CR 702.19d).
    TrampleLostWithNoBlocker,
    /// The card table drops toxic (CR 702.164, 702.164a, 702.164b, 702.164c, 120.3g).
    ToxicInstancesDropped,
    /// Noncombat damage from a toxic source also gives poison equal to its
    /// total toxic value (CR 702.164c, 120.3g).
    ToxicIgnoresCombatFlag,
    /// A granted toxic's value byte is dropped from the layer-6 part, so the
    /// grant adds nothing (CR 702.164a, 702.164b, 613.1f).
    GrantedToxicIgnored,
    /// The layer-6 `RemoveAll` is dropped, so an older toxic grant is never
    /// cleared from the replay's running total (CR 613.6).
    ToxicRemoveAllIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::DoubleStrikeInstancesDropped, &["702.4"]),
    (M::HexproofInstancesDropped, &["702.11"]),
    (M::LandwalkInstancesDropped, &["702.14"]),
    (M::LandwalkInstancesDropped, &["702.14d"]),
    (M::ShadowInstancesDropped, &["702.28a"]),
    (M::VigilanceInstancesDropped, &["702.20"]),
    (M::FlashInstancesDropped, &["702.8"]),
    (M::HasteInstancesDropped, &["702.10"]),
    (M::ReachInstancesDropped, &["702.17"]),
    (M::FirstStrikeInstancesDropped, &["702.7"]),
    (M::LifelinkInstancesDropped, &["702.15"]),
    (M::DefenderInstancesDropped, &["702.3"]),
    (M::DeathtouchInstancesDropped, &["702.2"]),
    (M::ProtectionInstancesDropped, &["702.16"]),
    (M::FlyingInstancesDropped, &["702.9"]),
    (M::LifelinkInstancesDropped, &["702.15a", "702.15f", "702.15"]),
    (M::DoubleStrikeInstancesDropped, &["702.4a", "702.4e", "702.4"]),
    (M::FirstStrikeInstancesDropped, &["702.7a", "702.7d", "702.7"]),
    (M::DefenderInstancesDropped, &["702.3a", "702.3c", "702.3"]),
    (M::FlyingInstancesDropped, &["702.9a", "702.9c", "702.17a", "702.17c", "702.9", "702.17"]),
    (M::ReachInstancesDropped, &["702.17a", "702.17c", "702.17"]),
    (M::HasteInstancesDropped, &["702.10a", "702.10d", "702.10"]),
    (M::VigilanceInstancesDropped, &["702.20a", "702.20c", "702.20"]),
    (M::IndestructibleInstancesDropped, &["702.12c", "702.12"]),
    (M::DeathtouchInstancesDropped, &["702.2a", "702.2f", "702.2"]),
    (M::TrampleInstancesDropped, &["702.19a", "702.19g", "702.19"]),
    (M::FlashInstancesDropped, &["702.8b", "702.8"]),
    (M::HexproofInstancesDropped, &["702.11a", "702.11h", "702.11"]),
    (M::ShroudInstancesDropped, &["702.18b", "702.18"]),
    (M::IntimidateInstancesDropped, &["702.13a", "702.13c", "702.13"]),
    (
        M::LandwalkInstancesDropped,
        &["702.14", "702.14a", "702.14b", "702.14d", "702.14e"],
    ),
    (
        M::ProtectionInstancesDropped,
        &["702.16", "702.16a", "702.16d", "702.16g", "702.16m"],
    ),
    (M::ShadowInstancesDropped, &["702.28", "702.28a", "702.28c"]),
    (
        M::HorsemanshipInstancesDropped,
        &["702.31", "702.31a", "702.31c"],
    ),
    (M::FearInstancesDropped, &["702.36", "702.36a", "702.36c"]),
    (
        M::SkulkInstancesDropped,
        &["702.118", "702.118a", "702.118c"],
    ),
    (
        M::MenaceInstancesDropped,
        &["702.111", "702.111a", "702.111c"],
    ),
    (M::WitherInstancesDropped, &["702.80", "702.80a", "702.80d"]),
    (M::WitherInstancesDropped, &["702.80b", "702.80c"]),
    (M::InfectInstancesDropped, &["702.90", "702.90a", "702.90f"]),
    (M::InfectInstancesDropped, &["702.90d", "702.90e"]),
    (M::TrampleLostWithNoBlocker, &["702.19d", "702.19"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ToxicInstancesDropped,
        &["702.164", "702.164a", "702.164b", "702.164c", "120.3g"],
        &[
            "toxic-gives-poison-with-combat-damage-to-a-player",
            "two-toxic-instances-add-for-combat-damage",
        ],
    ),
    (
        M::ToxicIgnoresCombatFlag,
        &["702.164", "702.164c", "120.3g"],
        &["toxic-gives-no-poison-with-noncombat-damage"],
    ),
    (
        M::GrantedToxicIgnored,
        &["702.164a", "702.164b", "613.1f"],
        &[
            "a-granted-toxic-gives-poison-with-combat-damage",
            "toxic-instances-add-printed-and-granted",
            "losing-all-abilities-drops-printed-toxic",
        ],
    ),
    (
        M::ToxicRemoveAllIgnored,
        &["702.164b"],
        &["losing-all-abilities-drops-printed-toxic"],
    ),
];

impl Mutation {
    /// The keyword bits the card table drops under a 702a mutation.
    pub(in crate::run::engine) fn cr_702a_keywords(self) -> u64 {
        match self {
            Mutation::LifelinkInstancesDropped => kw::LIFELINK,
            Mutation::DoubleStrikeInstancesDropped => kw::DOUBLE_STRIKE,
            Mutation::FirstStrikeInstancesDropped => kw::FIRST_STRIKE,
            Mutation::DefenderInstancesDropped => kw::DEFENDER,
            Mutation::FlyingInstancesDropped => kw::FLYING,
            Mutation::ReachInstancesDropped => kw::REACH,
            Mutation::HasteInstancesDropped => kw::HASTE,
            Mutation::VigilanceInstancesDropped => kw::VIGILANCE,
            Mutation::IndestructibleInstancesDropped => kw::INDESTRUCTIBLE,
            Mutation::DeathtouchInstancesDropped => kw::DEATHTOUCH,
            Mutation::TrampleInstancesDropped => kw::TRAMPLE,
            Mutation::FlashInstancesDropped => kw::FLASH,
            Mutation::HexproofInstancesDropped => kw::HEXPROOF,
            Mutation::ShroudInstancesDropped => kw::SHROUD,
            Mutation::IntimidateInstancesDropped => kw::INTIMIDATE,
            Mutation::LandwalkInstancesDropped => kw::LANDWALK,
            Mutation::ProtectionInstancesDropped => kw::PROTECTION,
            Mutation::ShadowInstancesDropped => kw::SHADOW,
            Mutation::HorsemanshipInstancesDropped => kw::HORSEMANSHIP,
            Mutation::FearInstancesDropped => kw::FEAR,
            Mutation::SkulkInstancesDropped => kw::SKULK,
            Mutation::MenaceInstancesDropped => kw::MENACE,
            Mutation::WitherInstancesDropped => kw::WITHER,
            Mutation::InfectInstancesDropped => kw::INFECT,
            Mutation::TrampleLostWithNoBlocker => kw::TRAMPLE,
            Mutation::ToxicInstancesDropped => kw::TOXIC,
            _ => 0,
        }
    }
}

impl<G: Layout> Game<G> {
    /// Under `ToxicIgnoresCombatFlag`, noncombat `DEAL_DAMAGE` to a seat from a
    /// source with toxic also gives poison counters equal to its printed total
    /// toxic value (CR 702.164c, 120.3g broken).
    pub(in crate::run::engine) fn cr_702a_after(&mut self, b: &Before) -> Result<(), Refusal> {
        let Some((src, to, n)) = b.toxic_dmg else {
            return Ok(());
        };
        if n == 0 || to >= gx_core::exec::SEAT_LIMIT || to as u8 >= self.seats {
            return Ok(());
        }
        let toxic = {
            let r = self.g.regions();
            gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(src))
                .and_then(|si| r.slots.get(usize::from(si)))
                .map_or(0, |s| {
                    let f = self.prog.face(s.card, s.face);
                    if f.keywords & kw::TOXIC != 0 {
                        f.toxic
                    } else {
                        0
                    }
                })
        };
        if toxic > 0 {
            let ev = gx_state::event::Event::new(gx_state::event::EventKind::AddCounters, 0)
                .with_seat(to as u8)
                .with_c(u32::from(gx_state::event::counter::POISON) | u32::from(toxic) << 8);
            self.emit(ev)?;
        }
        Ok(())
    }
}
