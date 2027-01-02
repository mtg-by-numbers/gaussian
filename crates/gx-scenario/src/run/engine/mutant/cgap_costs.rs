//! `gx-scenario::run::engine::mutant::cgap_costs`: the wrong engines of the
//! compile-gap costs lane: activated costs the compiler newly carries
//! (hybrid and Phyrexian symbols, CR 107.4e, 107.4f; `{X}`, CR 107.3k; a
//! random discard, CR 701.9b; `{Q}`, CR 107.6; cards exiled from a
//! graveyard, CR 406.2; CR 602.2b).

use super::hooks::Hooks;

group! {
    CgapCosts;
    /// An activated cost's hybrid and Phyrexian symbols are dropped: nothing
    /// is announced and nothing is paid for them (CR 107.4e, 107.4f, 602.2b
    /// broken).
    FlexSymbolDropped,
    /// A hybrid symbol's first option is compiled as its second colour, so an
    /// option the pool cannot pay reads as payable and is offered (CR 107.4e,
    /// 602.2b broken).
    HybridSymbolOneColour,
    /// A cost's discard at random is a discard the activator chooses (CR
    /// 701.9b broken).
    RandomDiscardChosen,
    /// A chosen discard leg is not counted with a random one against the hand:
    /// each leg is tested alone (CR 601.2h, 118.3, 602.2b broken).
    DiscardLegsSeparate,
    /// A counted sacrifice by one named player reads its count as one: the
    /// chosen player sacrifices one permanent, not `n` (CR 701.21a broken).
    SingleSeatCountOne,
    /// A cost that exiles cards from your graveyard takes them from the
    /// battlefield instead (CR 406.2, 602.2b broken).
    YardExileFromBattlefield,
    /// A cost that pays half your life rounded up rounds down instead (CR
    /// 119.4 broken). Engine point `half-life-rounds-down`.
    HalfLifeRoundsDown,
    /// A cost leg that tests the object the source is attached to reads no
    /// host, so nothing passes it (CR 701.21a, 303.4 broken). Engine point
    /// `cost-attached-unread`.
    CostAttachedUnread,
    /// A cost that returns cards from your graveyard to hand exiles them
    /// instead (CR 400.3, 602.2b broken). Engine point `yard-return-to-exile`.
    YardReturnToExile,
    /// A cost leg's filter reads no source, so "another" lets the source pay
    /// its own cost (CR 109.2, 602.2b broken). Engine point
    /// `cost-source-unread`.
    CostSourceUnread,
    /// A cost leg's filter reads no announced X, so a compare with X reads 0
    /// and no object pays (CR 107.3a, 602.2b broken). Engine point
    /// `cost-x-unread`.
    CostXUnread,
    /// The announcement offers an X no object can pay a cost leg with
    /// (CR 601.2b, 601.2c, 602.2b broken). Engine point `cost-x-offers-unpayable`.
    CostXOffersUnpayable,
    /// A cast's cost leg reads no announced X, so a compare with X reads 0 and
    /// no object pays (CR 107.3a, 601.2h broken). Engine point `cast-cost-x-unread`.
    CastCostXUnread,
    /// The announcement of a cast offers an X no object can pay its additional
    /// cost's leg with (CR 601.2b, 601.2h broken). Engine point `cost-x-leg-ignored`.
    CostXLegIgnored,
    /// A cost's discard at random of a filtered kind picks any card in hand
    /// (CR 701.9b, 602.2b broken). Engine point
    /// `random-discard-filter-ignored`.
    RandomDiscardFilterIgnored,
    /// A `{Q}` untap cost emits `Untap` directly instead of staging
    /// `stun::untap_or_unstun`, so a stun counter does not replace the untap
    /// (CR 122.1d, 107.6, 118.11 broken). Engine point `untap-cost-skips-stun`.
    UntapCostSkipsStun,
    /// A resolving payment of "pay life equal to ..." pays one life whatever
    /// the amount it read (CR 118.12, 608.2c, 119.4 broken). Engine point
    /// `life-value-pays-one`.
    LifeValuePaysOne,
    /// A resolving payment of life equal to a value by another player is asked
    /// of the ability's controller (CR 118.12 broken). Engine point
    /// `scaled-payer-is-controller`.
    ScaledPayerIsController,
    /// A cost that puts a card from hand on top of the library puts it on the
    /// bottom instead (CR 400.3, 602.2b broken). Engine point
    /// `put-from-hand-top-to-bottom`.
    PutFromHandTopToBottom,
    /// A cost that puts its source on the bottom of its owner's library puts it
    /// on top (CR 602.2b, 401.7 broken). Engine point `move-self-bottom-to-top`.
    MoveSelfBottomToTop,
    /// A cost of counters that the payer gets puts one on them, whatever the number (CR 118.3, 122.6 broken). Engine
    /// point `counters-cost-gets-one`.
    CountersCostGetsOne,
    /// The X of a blight is as large as the mana lets it be, whatever the toughness of the caster's creatures (CR
    /// 601.2b broken). Engine point `x-blight-unbounded`.
    XBlightUnbounded,
    /// "Your opponents can't activate abilities of creatures" leaves them those that make mana (CR 602.5, 605.1a
    /// broken).
    WholeBanSparesMana,
    /// A cost that puts a card from hand on top of the library discards it to
    /// the graveyard instead (CR 400.3, 602.2b broken). Engine point
    /// `put-from-hand-top-discards`.
    PutFromHandTopDiscards,
    /// A cost that puts a card from hand on top of the library is offered even
    /// when the activator's hand is empty (CR 118.3, 602.2b broken). Engine
    /// point `put-from-hand-top-unpayable-offered`.
    PutFromHandTopUnpayableOffered,
    /// An alternative cost whose leg reads X still charges `{X}` from the
    /// printed mana cost (CR 107.3a, 118.9, 601.2b, 601.2h broken). Engine
    /// point `alt-x-charges-mana`.
    AltXChargesMana,
    /// A cost that untaps a permanent takes one that is untapped (wrong, CR 701.26b).
    UntapCostTakesAnUntappedOne,
    /// The source that `{Q}` untaps is untapped for another part of the cost too (wrong, CR 107.6).
    UntapTakesTheSourceTwice,
    /// "Its mana cost" of a permanent that is a copy is that of its own card (wrong, CR 707.2).
    SourceCostOfACopyIsPrinted,
    /// A permanent's mana cost is read from the face whose abilities it has (wrong, CR 719.3b, 707.9b).
    SourceCostOfTheAbilityFace,
    /// A bestowed permanent's mana cost is its bestow cost (wrong, CR 702.103b).
    BestowedCostIsItsBestow,
    /// A copy whose exception takes its mana cost has the one it copied (wrong, CR 707.9b).
    CopyKeepsTheCostItLost,
    /// "A card from a graveyard" is one of the payer's own (wrong, CR 406.2).
    AnyGraveyardIsYours,
    /// A payment of every card of a graveyard takes one (wrong, CR 118.12).
    WholeGraveyardIsOneCard,
    /// A payment of a counter that must be made may be declined (wrong, CR 118.12).
    CounterPaymentMayBeDeclined,
    /// A cost to behold several objects is paid with one (wrong compile, CR 701.4a).
    BeholdSeveralIsOne,
}

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::UntapTakesTheSourceTwice => Some("untap-takes-the-source-twice"),
        M::AnyGraveyardIsYours => Some("any-graveyard-is-yours"),
        M::WholeGraveyardIsOneCard => Some("whole-graveyard-is-one-card"),
        M::CounterPaymentMayBeDeclined => Some("counter-payment-may-be-declined"),
        M::BeholdSeveralIsOne => Some("behold-several-is-one"),
        M::WholeBanSparesMana => Some("whole-ban-spares-mana-abilities"),
        _ => None,
    }
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::HalfLifeRoundsDown, "half-life-rounds-down"),
    (M::CostAttachedUnread, "cost-attached-unread"),
    (M::YardReturnToExile, "yard-return-to-exile"),
    (M::CostSourceUnread, "cost-source-unread"),
    (M::CostXUnread, "cost-x-unread"),
    (M::CostXOffersUnpayable, "cost-x-offers-unpayable"),
    (M::CastCostXUnread, "cast-cost-x-unread"),
    (M::CostXLegIgnored, "cost-x-leg-ignored"),
    (M::RandomDiscardFilterIgnored, "random-discard-filter-ignored"),
    (M::UntapCostSkipsStun, "untap-cost-skips-stun"),
    (M::LifeValuePaysOne, "life-value-pays-one"),
    (M::ScaledPayerIsController, "scaled-payer-is-controller"),
    (M::MoveSelfBottomToTop, "move-self-bottom-to-top"),
    (M::CountersCostGetsOne, "counters-cost-gets-one"),
    (M::XBlightUnbounded, "x-blight-unbounded"),
    (M::PutFromHandTopToBottom, "put-from-hand-top-to-bottom"),
    (M::PutFromHandTopDiscards, "put-from-hand-top-discards"),
    (
        M::PutFromHandTopUnpayableOffered,
        "put-from-hand-top-unpayable-offered",
    ),
    (M::AltXChargesMana, "alt-x-charges-mana"),
    (
        M::UntapCostTakesAnUntappedOne,
        "untap-cost-takes-an-untapped-one",
    ),
    (
        M::SourceCostOfACopyIsPrinted,
        "source-cost-of-a-copy-is-printed",
    ),
    (
        M::SourceCostOfTheAbilityFace,
        "source-cost-of-the-ability-face",
    ),
    (
        M::BestowedCostIsItsBestow,
        "bestowed-cost-is-its-bestow",
    ),
    (
        M::CopyKeepsTheCostItLost,
        "copy-keeps-the-cost-it-lost",
    ),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
        M::WholeBanSparesMana,
        &["101.2"],
        &[
            "a-real-ban-in-your-turn-stops-the-mana-of-a-creature",
            "a-real-ban-in-your-turn-stops-no-ability-of-a-card-in-hand",
        ],
    ),
    (
    M::XBlightUnbounded,
    &["601.2b"],
    &["a-real-blight-of-x-is-at-most-the-greatest-toughness"],
), (
    M::CountersCostGetsOne,
    &["702.21a"],
    &["a-real-ward-is-paid-with-five-poison-counters"],
), (
    M::BeholdSeveralIsOne,
    &["702.34a"],
    &["a-real-spell-is-flashed-back-for-three-beheld"],
), (
    M::MoveSelfBottomToTop,
    &["602.2b"],
    &["a-real-card-goes-from-the-graveyard-under-its-library-as-a-cost"],
), (
    M::UntapCostTakesAnUntappedOne,
    &["602.2b", "701.26b"],
    &[
        "a-real-cost-untaps-tapped-creatures-of-its-player",
        "a-real-cost-untaps-no-creature-that-nothing-taps",
    ],
), (
    M::UntapTakesTheSourceTwice,
    &["602.2b", "107.6"],
    &["a-real-source-that-untaps-for-the-symbol-is-not-one-of-the-two"],
), (
    M::SourceCostOfACopyIsPrinted,
    &["118.12a", "707.2"],
    &["a-real-copy-stays-for-the-mana-cost-it-copied"],
), (
    M::SourceCostOfTheAbilityFace,
    &["118.12a"],
    &[
        "a-real-prototype-stays-for-the-prototypes-mana-cost",
        "a-real-token-copy-of-a-prototype-stays-for-its-mana-cost",
        "a-real-embalmed-token-with-no-mana-cost-goes",
    ],
), (
    M::BestowedCostIsItsBestow,
    &["118.12a", "700.5"],
    &[
        "a-real-bestowed-aura-stays-for-its-own-mana-cost",
        "a-real-bestowed-permanent-counts-for-devotion-with-its-own-mana-cost",
    ],
), (
    M::CopyKeepsTheCostItLost,
    &["118.12a", "700.5"],
    &[
        "a-real-embalmed-token-with-no-mana-cost-goes",
        "a-real-copy-with-no-mana-cost-adds-nothing-to-devotion",
    ],
), (
    M::AnyGraveyardIsYours,
    &["118.12", "602.2b", "406.2"],
    &[
        "a-real-card-of-another-players-graveyard-is-exiled-as-a-payment",
        "a-real-cost-exiles-a-card-of-another-players-graveyard",
    ],
), (
    M::WholeGraveyardIsOneCard,
    &["118.12a", "406.2"],
    &[
        "a-real-spell-stays-for-every-card-of-its-players-graveyard",
        "a-real-spell-stays-for-an-empty-graveyard",
    ],
), (
    M::CounterPaymentMayBeDeclined,
    &["118.12"],
    &["a-real-payment-takes-one-counter-of-a-chosen-kind-off-a-chosen-creature"],
), (
    M::FlexSymbolDropped,
    &["107.4e", "107.4f"],
    &["a-hybrid-or-phyrexian-symbol-in-an-activated-cost-is-announced"],
), (
    M::HybridSymbolOneColour,
    &["107.4e"],
    &["a-hybrid-option-the-rest-cannot-pay-is-not-offered"],
), (
    M::RandomDiscardChosen,
    &["701.9b"],
    &["a-discard-at-random-cost-poses-no-choice"],
), (
    M::DiscardLegsSeparate,
    &["602.2b"],
    &["a-chosen-and-random-discard-legs-need-the-sum-in-hand"],
), (
    M::SingleSeatCountOne,
    &["701.21a"],
    &["a-target-player-sacrifices-two-creatures"],
), (
    M::YardExileFromBattlefield,
    &["406.2"],
    &["an-exile-from-graveyard-cost-takes-cards-from-your-graveyard"],
), (
    M::HalfLifeRoundsDown,
    &["119.4"],
    &["paying-half-your-life-rounds-up"],
), (
    M::CostAttachedUnread,
    &["701.21a"],
    &["a-sacrifice-cost-takes-the-object-the-source-is-attached-to"],
), (
    M::YardReturnToExile,
    &["602.2b"],
    &["a-return-from-graveyard-cost-takes-cards-from-your-graveyard"],
), (
    M::CostSourceUnread,
    &["602.2b"],
    &["a-move-cost-leg-never-takes-its-own-source"],
), (
    M::CostXUnread,
    &["602.2b"],
    &["a-real-ability-sacrifices-an-artifact-with-mana-value-x"],
), (
    M::CastCostXUnread,
    &["601.2b"],
    &["an-additional-sacrifice-with-mana-value-x-pays-the-announced-x"],
), (
    M::CostXLegIgnored,
    &["118.3", "107.3", "608.2h"],
    &[
        "an-additional-sacrifice-with-mana-value-x-announces-only-an-x-it-can-pay",
        "a-real-alternative-cost-exiles-a-card-with-mana-value-x",
    ],
), (
    M::CostXOffersUnpayable,
    &["602.2b"],
    &["a-real-ability-sacrifices-an-artifact-with-mana-value-x"],
), (
    M::RandomDiscardFilterIgnored,
    &["602.2b"],
    &["a-filtered-discard-at-random-needs-a-passing-card"],
), (
    M::UntapCostSkipsStun,
    &["122.1d", "107.6", "118.11"],
    &["a-stun-counter-replaces-an-untap-cost"],
), (
    M::LifeValuePaysOne,
    &["118.12"],
    &["a-real-creature-enters-and-its-power-in-life-is-paid-for-counters"],
), (
    M::ScaledPayerIsController,
    &["118.12"],
    &["a-real-unless-its-controller-pays-life-equal-to-its-toughness-yes-keeps-the-creature"],
), (
    M::PutFromHandTopToBottom,
    &["602.2b"],
    &[
        "a-real-hand-to-library-top-cost-puts-the-card-on-top-and-returns-the-creature",
        "a-real-hand-to-library-top-cost-of-another-seat-prevents-red-damage",
    ],
), (
    M::PutFromHandTopDiscards,
    &["602.2b"],
    &[
        "a-real-hand-to-library-top-cost-puts-the-card-on-top-and-returns-the-creature",
        "a-real-hand-to-library-top-cost-of-another-seat-prevents-red-damage",
    ],
), (
    M::PutFromHandTopUnpayableOffered,
    &["118.3", "602.2b"],
    &["a-real-hand-to-library-top-cost-is-unpayable-with-an-empty-hand"],
), (
    M::AltXChargesMana,
    &["608.2h", "107.3"],
    &[
        "a-real-alternative-cost-exiles-a-card-with-mana-value-x",
        "a-real-counterspell-alternative-cost-exiles-a-card-with-mana-value-x",
    ],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::UntapCostTakesAnUntappedOne, "gx-core::control::activate::costs::pick"),
    (M::UntapTakesTheSourceTwice, "gx-compile::layout::parts::legs"),
    (M::SourceCostOfACopyIsPrinted, "gx-core::control::activate::source_cost"),
    (M::SourceCostOfTheAbilityFace, "gx-core::control::activate::source_cost"),
    (M::BestowedCostIsItsBestow, "gx-view::chars::devotion"),
    (M::CopyKeepsTheCostItLost, "gx-view::chars::devotion"),
    (M::AnyGraveyardIsYours, "gx-compile::layout::parts::legs"),
    (M::WholeGraveyardIsOneCard, "gx-compile::layout::parts::legs"),
    (M::CounterPaymentMayBeDeclined, "gx-compile::routine::pay_chosen"),
    (M::BeholdSeveralIsOne, "gx-compile::layout::parts::legs"),
    (
        M::HalfLifeRoundsDown,
        "gx-core::control::activate::costs::identity_life",
    ),
    (M::CostAttachedUnread, "gx-core::control::activate::costs"),
    (M::YardReturnToExile, "gx-core::control::activate::costs"),
    (M::CostSourceUnread, "gx-core::control::activate::costs"),
    (M::CostXUnread, "gx-core::control::activate::costs"),
    (M::CostXOffersUnpayable, "gx-core::control::activate::xcost"),
    (M::CastCostXUnread, "gx-core::control::cast::cost_x"),
    (
        M::CostXLegIgnored,
        "gx-core::control::cast::candidates::feasible::x",
    ),
    (
        M::RandomDiscardFilterIgnored,
        "gx-core::control::activate::costs::random",
    ),
    (
        M::UntapCostSkipsStun,
        "gx-core::control::activate::costs::untap",
    ),
    (M::LifeValuePaysOne, "gx-core::control::activate::costs::life"),
    (M::ScaledPayerIsController, "gx-core::exec::pay"),
    (M::WholeBanSparesMana, "gx-compile::player_rule"),
    (M::XBlightUnbounded, "gx-core::control::cast::x_leg"),
    (M::CountersCostGetsOne, "gx-core::control::activate::costs::energy"),
    (
        M::MoveSelfBottomToTop,
        "gx-core::control::activate::costs",
    ),
    (M::PutFromHandTopToBottom, "gx-core::control::activate::costs"),
    (M::PutFromHandTopDiscards, "gx-core::control::activate::costs"),
    (
        M::PutFromHandTopUnpayableOffered,
        "gx-core::control::activate::costs",
    ),
    (M::AltXChargesMana, "gx-core::control::cast::total"),
];

/// The snapshot and hook plan of this group's wrong engines: each changes a
/// compiled ability row, so no engine snapshot is read.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {
    /// Under [`M::SingleSeatCountOne`] the packed seat operand `ADD rK, seat,
    /// #512` loses its count byte, so the chosen player picks one.
    fn text(self, t: &str) -> Option<String> {
        (self == M::SingleSeatCountOne).then(|| t.replace("#512", "#0"))
    }
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// CR 107.4e: a hybrid symbol whose first option is compiled as its
    /// second colour offers an option the pool cannot pay, so the announce
    /// list is wrong at its first `[expect]`.
    #[test]
    fn a_hybrid_symbol_of_one_colour_fails_the_announce_list() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios/107/a-hybrid-option-the-rest-cannot-pay-is-not-offered.scn");
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{good:?}");
        let (bad, why) = run::run_file_traced(
            &root,
            &path,
            &pin,
            &mut run::CoreEngine::mutant(Mutation::HybridSymbolOneColour),
        );
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("expected Fail, got {:?}", bad.outcome);
        };
        assert_eq!(ps[0].line, 43, "{ps:?}");
        assert_eq!(
            ps[0].msg,
            "expected Offered(false, Choose, [Int(0)]), engine has offered true"
        );
    }

    /// CR 601.2h: a chosen discard leg not counted with the random one
    /// offers an ability the hand is one card short of paying.
    #[test]
    fn separate_discard_legs_offer_a_cost_the_hand_cannot_pay() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root
            .join("scenarios/602/a-chosen-and-random-discard-legs-need-the-sum-in-hand.scn");
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{good:?}");
        let (bad, why) = run::run_file_traced(
            &root,
            &path,
            &pin,
            &mut run::CoreEngine::mutant(Mutation::DiscardLegsSeparate),
        );
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("expected Fail, got {:?}", bad.outcome);
        };
        assert_eq!(ps[0].line, 34, "{ps:?}");
    }

    /// CR 701.21a: a counted sacrifice that reads its count as one leaves the
    /// second creature on the battlefield, so the second `choose` is refused.
    #[test]
    fn a_single_seat_count_of_one_fails_the_second_pick() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios/701/a-target-player-sacrifices-two-creatures.scn");
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{good:?}");
        let bad = run::run_file(
            &root,
            &path,
            &pin,
            &mut run::CoreEngine::mutant(Mutation::SingleSeatCountOne),
        );
        assert_ne!(bad.outcome, run::Outcome::Pass, "{bad:?}");
    }

    /// CR 400.3, 602.2b: a return-from-graveyard cost passes on the real engine
    /// and fails expectation under `YardReturnToExile` (which exiles instead).
    #[test]
    fn yard_return_to_exile_fails_the_hand_expectation() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root
            .join("scenarios/602/a-return-from-graveyard-cost-takes-cards-from-your-graveyard.scn");
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{good:?}");
        let (bad, why) = run::run_file_traced(
            &root,
            &path,
            &pin,
            &mut run::CoreEngine::mutant(Mutation::YardReturnToExile),
        );
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
    }

    /// CR 122.1d, 107.6, 118.11: a `{Q}` untap cost removes a stun counter
    /// instead of untapping on the real engine and fails expectation under
    /// `UntapCostSkipsStun` (which untaps directly).
    #[test]
    fn untap_cost_skips_stun_fails_the_stun_expectation() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios/122/a-stun-counter-replaces-an-untap-cost.scn");
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{good:?}");
        let (bad, why) = run::run_file_traced(
            &root,
            &path,
            &pin,
            &mut run::CoreEngine::mutant(Mutation::UntapCostSkipsStun),
        );
        assert_eq!(why, Some(run::Failure::Expectation), "{bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("expected Fail, got {:?}", bad.outcome);
        };
        assert_eq!(ps[0].line, 33, "{ps:?}");
        assert_eq!(
            ps[0].msg,
            "expected Tapped(\"hound\"), engine has tapped false"
        );
    }

    /// CR 118.3, 400.3, 602.2b, 608.2c: putting a card from hand on top of the
    /// library as an ability cost passes on the real engine and fails under
    /// each of its three wrong engines (bottom, discard, unpayable offered).
    #[test]
    fn hand_to_library_top_cost_mutants_kill_their_scenarios() {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let cases = [
            (
                "scenarios/602/a-real-hand-to-library-top-cost-puts-the-card-on-top-and-returns-the-creature.scn",
                &[Mutation::PutFromHandTopToBottom, Mutation::PutFromHandTopDiscards][..],
            ),
            (
                "scenarios/602/a-real-hand-to-library-top-cost-is-unpayable-with-an-empty-hand.scn",
                &[Mutation::PutFromHandTopUnpayableOffered][..],
            ),
            (
                "scenarios/602/a-real-hand-to-library-top-cost-of-another-seat-prevents-red-damage.scn",
                &[Mutation::PutFromHandTopToBottom, Mutation::PutFromHandTopDiscards][..],
            ),
        ];
        for (rel, mutants) in cases {
            let path = root.join(rel);
            let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
            assert_eq!(good.outcome, run::Outcome::Pass, "{rel}: {good:?}");
            for &m in mutants {
                let (bad, why) =
                    run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
                assert_eq!(why, Some(run::Failure::Expectation), "{rel} {m:?}: {bad:?}");
            }
        }
    }
}
