//! `gx-scenario::run::engine::mutant::cr_613`: mutations for CR 613 to 616
//! (layers, replacement and prevention effects). Each reads the card table
//! wrongly: a static of the layer walk with the wrong ordering or part
//! (`program::statics`), or a replacement stub that is no source
//! ([`Game::cr613_hides`], read by `stub_id`). A fixture, never a game.

use super::super::{Game, Layout};

group! {
    Cr613;
    /// A set-subtype static counts as a characteristic-defining one, so it
    /// applies before every timestamped effect of its layer (CR 613.3, 613.7, 613.7d).
    SetStaticFirst,
    /// A static's power and toughness change drops its toughness half (CR 613.1g).
    PumpToughnessDropped,
    /// A prevention restricted to opponents' sources is no source (CR 615.2, 614.2).
    OpponentPreventionIgnored,
    /// A "skip" effect is no replacement effect at all (CR 614.1b).
    SkipIsNoReplacement,
    /// A "can't" effect that is not a replacement is dropped (CR 614.17).
    CantEffectDropped,
    /// A "prevent" effect is no prevention effect (CR 615.1a).
    PreventIsNoPrevention,
    /// "Twice that many counters" never applies to a counter effect (CR 614.16).
    CounterReplacementDropped,
    /// Every subtype's kind reads as unknown, so a grant never checks it against
    /// the object's types (CR 205.3d).
    SubtypeKindsUnread,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::SetStaticFirst, &["613.7", "613.7d"]),
    (M::PumpToughnessDropped, &["613.1g"]),
    (M::OpponentPreventionIgnored, &["615.2", "614.2"]),
    (M::SkipIsNoReplacement, &["614.1b"]),
    (M::CantEffectDropped, &["614.17"]),
    (M::PreventIsNoPrevention, &["615.1a"]),
    (M::CounterReplacementDropped, &["614.16"]),
    (M::SubtypeKindsUnread, &["205.3d", "205.3c"]),
];

impl<G: Layout> Game<G> {
    /// Whether the mutation makes the replacement stub `name` no source.
    pub(in crate::run::engine) fn cr613_hides(&self, name: &str) -> bool {
        let names: &[&str] = match self.mutation {
            super::Mutation::OpponentPreventionIgnored => &["Stub Prevent From Opponents"],
            super::Mutation::SkipIsNoReplacement => &["Stub Skip Step", "Stub Skip Step Gain"],
            super::Mutation::CantEffectDropped => &["Stub Opponents Cant Gain"],
            super::Mutation::PreventIsNoPrevention => {
                &["Stub Prevent Self", "Stub Prevent From Opponents"]
            }
            super::Mutation::CounterReplacementDropped => &["Stub Double Counters"],
            _ => &[],
        };
        names.contains(&name)
    }
}
