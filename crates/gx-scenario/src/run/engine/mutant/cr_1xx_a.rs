// group: Cr1xxA + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_1xx_a`: wrong engines of their own for
//! ids of CR 100 to 113 that a neighbour's kill used to carry. Each breaks
//! one rule and nothing else its scenario cites. A variant is a start-of-game
//! hook (`deal`, `deck_format`), a row hook (`face`, `token_kind`), a
//! compile toggle (`toggle`, read by `cr_compile`'s `compile_toggle`), or a
//! one-line engine point in `gx-core`, `gx-state` or `gx-view` behind
//! `gx_state::mutant::on("name")` (`POINTS`; compiled out of a release
//! build). A fixture, never a game.

use super::super::{Game, Layout, deck};
use super::Mutation;
use crate::dsl::{Scenario, Setup};
use crate::run::Refusal;
use gx_state::zone;

group! {
    Cr1xxA;
    /// A two-player game deals each hand one card short (wrong, CR 100.1a).
    TwoSeatDealShort,
    /// A multiplayer game leaves its third and later seats undealt (wrong,
    /// CR 100.1b).
    LaterSeatsUndealt,
    /// A constructed deck needs only 59 cards (wrong, CR 100.2a).
    DeckMinFiftyNine,
    /// A sideboard card is put into exile at the start (wrong, CR 100.4).
    SideboardInExile,
    /// A sideboard card is shuffled into its owner's library at the start
    /// (wrong, CR 103.2a).
    SideboardInLibrary,
    /// Each commander is put into exile, not the command zone, at the start
    /// (wrong, CR 103.2c).
    CommanderStartsInExile,
    /// A player is dealt 22 combat damage by one commander before losing
    /// (wrong, CR 104.3j).
    CommanderDamageNeeds22,
    /// A loop whose choice is taken is still a draw (wrong, CR 104.4b).
    LoopChoiceKeepsTheRing,
    /// An effect that says the game is a draw makes the first seat the winner
    /// (wrong, CR 104.4c).
    DrawEffectSeatOneWins,
    /// A one-colour object is also the next colour (wrong, CR 105.2a).
    MonocolourReadsTwoColours,
    /// A Phyrexian symbol paid with life pays 1 life (wrong, CR 107.4f).
    PhyrexianLifeCostsOne,
    /// "Not a token", the release's reading of "card", takes a token (wrong,
    /// CR 108.2b).
    TokenIsACard,
    /// A permanent that leaves the battlefield keeps its controller (wrong,
    /// CR 108.4a).
    ControllerKeptOffBattlefield,
    /// The transform ability of an Incubator token costs {3}, not {2} (wrong,
    /// CR 111.10i).
    IncubatorTransformCostsThree,
    /// A permanent spell carries only its control effects to the permanent
    /// (wrong, CR 112.4).
    CarryControlOnly,
    /// A creature with printed and granted flanking has one instance short
    /// (wrong, CR 113.2c).
    FlankingExtraInstanceDropped,
    /// The once-a-turn loyalty limit holds only for abilities that cost no
    /// loyalty (wrong, CR 113.5).
    LoyaltyLimitPlusOnly,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CommanderDamageNeeds22, "commander-damage-needs-22"),
    (M::LoopChoiceKeepsTheRing, "loop-choice-keeps-the-ring"),
    (M::DrawEffectSeatOneWins, "draw-effect-seat-one-wins"),
    (M::PhyrexianLifeCostsOne, "phyrexian-life-costs-one"),
    (M::ControllerKeptOffBattlefield, "controller-kept-off-battlefield"),
    (M::CarryControlOnly, "ce-carry-control-only"),
    (M::FlankingExtraInstanceDropped, "flanking-extra-instance-dropped"),
    (M::LoyaltyLimitPlusOnly, "loyalty-limit-plus-only"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// One CR id and the scenario stems each wrong engine must fail on an
/// `[expect]` fact: one id per kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TwoSeatDealShort,
        &["100.1a"],
        &["a-two-seat-game-deals-only-its-two-decks"],
    ),
    (
        M::LaterSeatsUndealt,
        &["100.1b"],
        &["a-sideboard-card-is-not-in-the-library-at-the-deal"],
    ),
    (
        M::DeckMinFiftyNine,
        &["100.2a"],
        &["a-constructed-deck-needs-sixty-cards-and-four-copies"],
    ),
    (
        M::SideboardInExile,
        &["100.4"],
        &["a-sideboard-card-is-not-in-the-library-at-the-deal"],
    ),
    (
        M::SideboardInLibrary,
        &["103.2a"],
        &[
            "a-sideboard-card-is-not-in-the-library-at-the-deal",
            "a-two-seat-game-deals-only-its-two-decks",
        ],
    ),
    (
        M::CommanderStartsInExile,
        &["103.2c"],
        &["each-commander-goes-to-the-command-zone-at-the-deal"],
    ),
    (
        M::CommanderDamageNeeds22,
        &["104.3j"],
        &["commander-damage-21-from-one-loses"],
    ),
    (
        M::LoopChoiceKeepsTheRing,
        &["104.4b"],
        &["a-loop-with-a-may-never-draws-while-the-choices-are-taken"],
    ),
    (
        M::DrawEffectSeatOneWins,
        &["104.4c"],
        &["an-effect-makes-the-game-a-draw"],
    ),
    (
        M::MonocolourReadsTwoColours,
        &["105.2a"],
        &["the-five-colours"],
    ),
    (
        M::PhyrexianLifeCostsOne,
        &["107.4f"],
        &[
            "a-hybrid-option-the-rest-cannot-pay-is-not-offered",
            "a-real-granted-encore-pays-the-cards-phyrexian-symbol-with-life",
        ],
    ),
    (
        M::TokenIsACard,
        &["108.2b"],
        &["a-token-is-not-a-card-for-card-text"],
    ),
    (
        M::ControllerKeptOffBattlefield,
        &["108.4a"],
        &["a-card-off-the-battlefield-uses-its-owner-as-controller"],
    ),
    (
        M::IncubatorTransformCostsThree,
        &["111.10i"],
        &["incubate-creates-an-incubator-with-counters"],
    ),
    (
        M::CarryControlOnly,
        &["112.4"],
        &["an-effect-on-a-creature-spell-carries-to-the-permanent"],
    ),
    (
        M::FlankingExtraInstanceDropped,
        &["113.2c"],
        &["printed-and-granted-flanking-each-trigger"],
    ),
    (
        M::LoyaltyLimitPlusOnly,
        &["113.5"],
        &["a-planeswalker-activates-only-one-loyalty-ability-per-turn"],
    ),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::TokenIsACard => Some("token-filter-matches-none"),
        _ => None,
    }
}

/// The format row as the deck check reads it under a wrong engine
/// (CR 100.2a).
pub(in crate::run::engine) fn deck_format(
    mutation: Mutation,
    format: &mut gx_prog::format::Format,
) {
    if mutation == Mutation::DeckMinFiftyNine {
        format.deck_min = format.deck_min.saturating_sub(1);
    }
}

/// A one-colour face as `MonocolourReadsTwoColours` reads it (CR 105.2a).
pub(in crate::run::engine) fn face(face: &mut gx_view::ce::part::Face, m: Mutation) {
    if m == Mutation::MonocolourReadsTwoColours && face.colours.count_ones() == 1 {
        let c = face.colours;
        face.colours |= (c << 1 | c >> 4) & 0b1_1111;
    }
}

/// A predefined token kind's first ability cost under a wrong engine
/// (CR 111.10i): one more generic mana.
pub(in crate::run::engine) fn token_kind_cost(
    kind: &str,
    m: Mutation,
    cost: Option<&mut gx_prog::spell::Pips>,
) {
    if let Some(c) = cost
        && m == Mutation::IncubatorTransformCostsThree
        && kind == "Incubator"
    {
        c[7] += 1;
    }
}

impl<G: Layout> Game<G> {
    /// Breaks the deal after `control::game` dealt (CR 100.1, 100.4, 103.2).
    pub(in crate::run::engine) fn mutate_deal_1xx(
        &mut self,
        sc: &Scenario,
    ) -> Result<(), Refusal> {
        let n = self.n();
        match self.mutation {
            Mutation::TwoSeatDealShort if self.seats == 2 => {
                for s in 0..n {
                    self.hand_back(s, 1)?;
                }
            }
            Mutation::LaterSeatsUndealt if self.seats > 2 => {
                for s in 2..n {
                    self.hand_back(s, usize::MAX)?;
                }
            }
            Mutation::SideboardInExile | Mutation::SideboardInLibrary => {
                let exile = self.mutation == Mutation::SideboardInExile;
                let to = |owner: u8| {
                    if exile {
                        zone::exile(n)
                    } else {
                        zone::library(usize::from(owner))
                    }
                };
                for st in &sc.setup {
                    if let Setup::Ext(f) = &st.item
                        && let Some((owner, name, copies)) = deck::sideboard(f)
                    {
                        let to = to(owner);
                        for _ in 0..copies {
                            self.create(owner, to, name)?;
                        }
                    }
                }
            }
            Mutation::CommanderStartsInExile => {
                let moves: Vec<u16> = {
                    let r = self.g.regions();
                    zone::segment(r.order, r.zones, r.index, zone::command(n)).to_vec()
                };
                for slot in moves {
                    self.move_slot_dirty(
                        slot as usize,
                        zone::command(n),
                        zone::exile(n),
                        zone::Pos::Top,
                    )?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Puts up to `k` cards of seat `s`'s hand back on top of its library.
    fn hand_back(&mut self, s: usize, k: usize) -> Result<(), Refusal> {
        let slots: Vec<u16> = {
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::hand(s))
                .iter()
                .take(k)
                .copied()
                .collect()
        };
        for slot in slots {
            self.move_slot_dirty(slot as usize, zone::hand(s), zone::library(s), zone::Pos::Top)?;
        }
        Ok(())
    }
}
