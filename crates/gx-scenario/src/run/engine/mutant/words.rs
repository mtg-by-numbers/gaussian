//! `gx-scenario::run::engine::mutant::words`: mutations for the card-table
//! words of scen-words (gx-5ce1): activated-ability cost parts and timing,
//! targets of activated and triggered abilities, subtypes and layer-4
//! subtype statics, "player or planeswalker", what a target word means
//! and "each opponent". Most are the card table read wrongly
//! (`program::words`, `program::statics`); `PaidToExile` breaks the store after an
//! action and `CostChoiceIgnored` misreads a cost choice. A
//! fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::zone;

group! {
    Words;
    /// The card table drops every cost part past mana and `{T}` (CR 602.2b).
    CostLegsDropped,
    /// The card table drops life payments, an activated ability's leg or a
    /// ward's life cost (CR 119.4).
    LifeFree,
    /// A life payment of 0 is refused like a payment exceeding the life total (CR 119.4b).
    ZeroLifePaymentRefused,
    /// A permanent sacrificed or a card discarded goes to exile, not its
    /// owner's graveyard (CR 701.21, 701.21a, 701.9, 701.9a).
    PaidToExile,
    /// A cost choice takes another candidate than the one chosen (CR 701.9b).
    CostChoiceIgnored,
    /// The card table's "only as a sorcery" abilities have instant timing (CR 602.5d).
    ActivateAnyTime,
    /// The card table drops activated abilities' targets (CR 115.1c).
    AbilityTargetsDropped,
    /// The card table drops triggered abilities' targets: a trigger with
    /// no legal target is put on the stack anyway (CR 115.1d, 603.3d).
    TriggerTargetsDropped,
    /// The card table's faces have no subtypes (CR 205.3a).
    FaceSubtypesDropped,
    /// The card table's layer-4 subtype statics apply nothing (CR 613.1d).
    SubtypeEffectsDropped,
    /// An ability never targets its own source, as if it were the ability
    /// itself (CR 115.5).
    SourceNeverTarget,
    /// "Any target" and "player or planeswalker" read as a player only (CR 115.4).
    AnyTargetPlayersOnly,
    /// A card-type target word also finds cards outside the battlefield (CR 115.2, 109.2).
    TargetZonesWidened,
    /// "Each opponent" reads as each player (CR 102.2).
    OpponentsAreEveryone,
    /// A target filter's context patch is dropped: "you control" holds for
    /// any controller (CR 109.5).
    FilterPatchIgnored,
    /// A target filter's residual atoms are dropped: "with power 2 or less"
    /// holds for any power (CR 115.1).
    FilterResidualIgnored,
    /// A filter's keyword test is dropped: every creature matches (CR 702.1d).
    FilterKeywordIgnored,
    /// A filter's "X" reads 0, not the announced X (CR 107.3a).
    XReadAsZero,
    /// A filter's computed operand is not stored: its atom reads the
    /// announced X, which is 0 (CR 107.1a, 608.2b).
    ReadOperandAsZero,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::FilterPatchIgnored, &["109.5"]),
    (M::FilterResidualIgnored, &["115.1"]),
    (M::CostLegsDropped, &["602.2b"]),
    (M::LifeFree, &["119.4"]),
    (M::ZeroLifePaymentRefused, &["119.4b"]),
    (M::PaidToExile, &["701.21", "701.21a", "701.9", "701.9a"]),
    (M::CostChoiceIgnored, &["701.9b"]),
    (M::ActivateAnyTime, &["602.5d"]),
    (M::AbilityTargetsDropped, &["115.1c"]),
    (M::TriggerTargetsDropped, &["115.1d", "603.3d"]),
    (M::FaceSubtypesDropped, &["205.3a"]),
    (M::SubtypeEffectsDropped, &["613.1d"]),
    (M::SourceNeverTarget, &["115.5"]),
    (M::AnyTargetPlayersOnly, &["115.4"]),
    (M::TargetZonesWidened, &["115.2", "109.2"]),
    (M::OpponentsAreEveryone, &["102.2"]),
    (M::FilterPatchIgnored, &["108.3", "110.2"]),
];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must
/// kill. `XReadAsZero` breaks one where word, which only its scenario uses.
/// `FilterKeywordIgnored` breaks the scenario DSL's `with` word, so it kills
/// the DSL scenario of CR 702.1d only (the real-Oracle one is killed by an
/// engine point of its own, `cr_702_keyword_points`).
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FilterKeywordIgnored,
        &["702.1d"],
        &["a-with-keyword-filter-matches-printed-and-granted"],
    ),
    (
        M::XReadAsZero,
        &["107.3a"],
        &["a-target-filter-reads-the-announced-x"],
    ),
    (
        M::ReadOperandAsZero,
        &["608.2b", "509.1b", "608.2h"],
        &[
            "a-search-reads-a-count-once",
            "a-target-filter-reads-a-count-now",
            "a-target-filter-reads-the-departed-source",
            "a-block-restriction-reads-the-attackers-power",
        ],
    ),
];


impl<G: Layout> Game<G> {
    /// After a decision verb, under `PaidToExile`, every object that
    /// left the battlefield or a hand for a graveyard goes on to exile.
    pub(super) fn words_after(&mut self, b: &Before) -> Result<(), Refusal> {
        if self.mutation != Mutation::PaidToExile || !b.decided {
            return Ok(());
        }
        let n = self.n();
        let seats = self.seats as usize;
        for (i, old) in b.slots.iter().enumerate() {
            let Some(z) = self.g.regions().slots.get(i).map(|s| s.zone) else {
                continue;
            };
            let from =
                old.zone == zone::battlefield(n) || (0..seats).any(|s| old.zone == zone::hand(s));
            let to_gy = (0..seats).any(|s| z == zone::graveyard(s));
            if from && to_gy {
                self.move_slot_dirty(i, z, zone::exile(n), zone::Pos::Top)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Mutation;
    use crate::{ledger, run};

    #[test]
    fn zero_life_payment_refused_fails_at_offered_activate() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios/119/paying-zero-life-is-always-possible.scn");
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass);
        let m = Mutation::by_name("ZeroLifePaymentRefused").expect("mutant registered");
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("expected Fail, got {:?}", bad.outcome);
        };
        assert_eq!(ps[0].line, 21, "unexpected failure: {ps:?}");
        assert_eq!(
            ps[0].msg,
            "expected Offered(true, Activate, [Handle(\"lantern\"), Int(0)]), engine has offered false",
            "unexpected failure: {ps:?}"
        );
    }
}
