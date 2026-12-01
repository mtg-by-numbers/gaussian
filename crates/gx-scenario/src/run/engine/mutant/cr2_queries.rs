//! `gx-scenario::run::engine::mutant::cr2_queries`: the wrong engines of the
//! wave-2 `queries` lane. Seams stub: no variants yet; the lane adds its
//! variants to `group!`, rows to `ALL` and overrides of the
//! [`Hooks`](super::hooks::Hooks) it needs. Only this group's hooks run
//! while one of its mutations is active.

use super::super::{Game, Layout};
use crate::dsl::{Action, Arg, Verb};

group! {
    Cr2Queries;
    /// `NAME_SHARES` answers as `NAME_DIFFERS` (CR 201.2a).
    NameSharesAsDiffers,
    /// `NAME_DIFFERS` answers as `NAME_SHARES` (CR 201.2c).
    NameDiffersAsShares,
    /// `NAMES_DISTINCT` is always true (CR 201.2b).
    NamesAlwaysDistinct,
    /// `TARGET_COUNT` counts only the targets still legal (CR 115.9a).
    TargetCountLegalOnly,
    /// `TARGETS_ANY` answers as `TARGETS_ONLY` (CR 115.9b).
    TargetsAnyAsOnly,
    /// `TARGETS_ONLY` answers as `TARGETS_ANY` (CR 115.9c).
    TargetsOnlyAsAny,
    /// A spell that never says "target" needs a creature target anyway, so a
    /// shroud creature protects the board from it (CR 115.10).
    UntargetedNeedsTarget,
    /// A sweeper destroys its objects one at a time, not together (CR 608.2f).
    OneAtATime,
    /// A spell that left the stack stops resolving (CR 608.2m).
    StopsWhenGone,
    /// A cast naming one object for two instances of "target" is not made
    /// (CR 115.3).
    SameTargetRefused,
    /// Equip names no target, so it is offered whatever its host choices
    /// (CR 115.1e).
    EquipUntargeted,
    /// `BASE_PT` reads the power after every modifying effect and counter
    /// (CR 208.4b).
    BasePtCurrent,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::NameSharesAsDiffers, &["201.2", "201.2a"]),
    (M::NameDiffersAsShares, &["201.2c"]),
    (M::NamesAlwaysDistinct, &["201.2b"]),
    (M::BasePtCurrent, &["208.4b"]),
    (M::TargetCountLegalOnly, &["115.9a"]),
    (M::TargetsAnyAsOnly, &["115.9", "115.9b"]),
    (M::TargetsOnlyAsAny, &["115.9", "115.9c"]),
    (M::OneAtATime, &["608.2f"]),
    (M::EquipUntargeted, &["115.1e"]),
    (M::SameTargetRefused, &["115.3"]),
    (M::StopsWhenGone, &["608.2m"]),
    (M::UntargetedNeedsTarget, &["115.10", "115.10a", "115.10b"]),
];

impl super::hooks::Hooks for M {
    fn decide<G: Layout>(self, _g: &mut Game<G>, a: &Action) -> Option<u32> {
        let handles: Vec<&str> = a
            .args
            .iter()
            .filter_map(|x| match x {
                Arg::Handle(h) => Some(h.as_str()),
                _ => None,
            })
            .collect();
        let twice = handles
            .iter()
            .enumerate()
            .any(|(i, h)| handles[..i].contains(h));
        (self == M::SameTargetRefused && a.verb == Verb::Cast && twice).then_some(0)
    }
}
