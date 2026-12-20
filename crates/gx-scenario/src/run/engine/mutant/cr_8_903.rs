//! `gx-scenario::run::engine::mutant::cr_8_903`: mutations for CR 800 to 811
//! and 903 (multiplayer, Commander and Brawl deck and start rules). Each
//! reads a rule wrongly where the scenario meets it: the deck check's facts
//! or format row, the starting life, or a concession at one decision kind.
//! A fixture, never a game.

use super::super::{Game, Layout};
use super::Mutation;
use gx_prog::card::{CardId, CommanderBuild, CopyLimit, DeckFacts, Identity, Kinds, LandTypes};
use gx_prog::format::{Entry, Format};

group! {
    Cr8903;
    /// Any card may be a commander: every card reads as a legendary creature
    /// (CR 903.1, 903.3).
    CommanderKindIgnored,
    /// A card's basic land types add no mana to its identity check (CR 903.5d).
    LandIdentityIgnored,
    /// A planeswalker may not be a Brawl commander (CR 903.12c).
    BrawlNoPlaneswalker,
    /// Brawl has no commanders at all (CR 903.12a).
    BrawlNoCommanderRule,
    /// A Brawl deck is the Commander size, 100 cards (CR 903.12d).
    BrawlSizeAsCommander,
    /// A colourless Brawl commander's basic lands are checked as any other
    /// card's (CR 903.12e).
    BrawlBasicsNotExempt,
    /// A Brawl game starts at the Commander life total (CR 903.12f).
    BrawlLifeAsCommander,
    /// A seat that concedes while it orders triggers keeps them: they are
    /// still put on the stack (CR 800.4d).
    OrderConcedeDeferred,
    /// A colour chosen before the game is dropped: neither the deck check nor
    /// the identity sees it (CR 903.4b).
    ChosenColourIgnored,
    /// A Commander deck is ninety-nine cards, one short of the hundred
    /// (CR 903.5a).
    CommanderDeckNinetyNine,
    /// A Commander deck may hold two copies of a card that is not a basic
    /// land (CR 903.5b).
    CommanderTwoCopies,
    /// A creature that is not legendary has no colour identity in a Commander deck (CR 903.5c).
    PlainCreaturesHaveNoDeckIdentity,
    /// A creature that is not legendary may be a commander (CR 903.3).
    CommanderNeedsNoLegendary,
    /// Two partner commanders' deck takes the first commander's colour
    /// identity alone, not the union of both (CR 702.124c).
    PartnerIdentityFirstOnly,
    /// A partner deck's size leaves the second commander out of the count, so
    /// the hundred-card deck is one short (CR 702.124b).
    PartnerSecondNotCounted,
    /// A card's own text that changes how many copies of it a deck may hold
    /// is not read before the game: the format row's limit applies (CR 113.6n).
    OwnCopyLimitIgnored,
    /// A commander's own deck-construction ability never applies, even while
    /// it is the deck's commander (CR 903.5e).
    CommanderLimitIgnored,
    /// A commander's deck-construction ability applies from any card in the
    /// deck, not only from the deck's commander (CR 903.5e: "apply only if
    /// that card is designated as a deck's commander").
    CommanderLimitFromTheDeck,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::CommanderKindIgnored, &["903.1", "903.3"]),
    (M::LandIdentityIgnored, &["903.5d"]),
    (M::BrawlNoPlaneswalker, &["903.12c"]),
    (M::BrawlNoCommanderRule, &["903.12a"]),
    (M::BrawlSizeAsCommander, &["903.12d"]),
    (M::BrawlBasicsNotExempt, &["903.12e"]),
    (M::BrawlLifeAsCommander, &["903.12f"]),
    (M::ChosenColourIgnored, &["903.4b"]),
    (M::OwnCopyLimitIgnored, &["113.6n"]),
    (M::CommanderLimitIgnored, &["903.5e"]),
    (M::CommanderLimitFromTheDeck, &["903.5e"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CommanderDeckNinetyNine,
        &["903.5a"],
        &["a-real-commander-deck-is-held-to-its-size-copies-and-identity"],
    ),
    (
        M::CommanderTwoCopies,
        &["903.5b"],
        &["a-real-commander-deck-is-held-to-its-size-copies-and-identity"],
    ),
    (
        M::PlainCreaturesHaveNoDeckIdentity,
        &["903.5c"],
        &["a-real-commander-deck-is-held-to-its-size-copies-and-identity"],
    ),
    (
        M::CommanderNeedsNoLegendary,
        &["903.1"],
        &["a-real-creature-that-is-not-legendary-cannot-lead-a-commander-deck"],
    ),
    (
        M::OrderConcedeDeferred,
        &["800.4d"],
        &["a-departed-seats-triggers-are-dropped"],
    ),
    (
        M::PartnerIdentityFirstOnly,
        &["702.124c"],
        &["two-real-partner-commanders-make-a-legal-hundred-card-deck"],
    ),
    (
        M::PartnerSecondNotCounted,
        &["702.124b"],
        &["two-real-partner-commanders-make-a-legal-hundred-card-deck"],
    ),
];

/// The colours a seat's commander chose before the game (CR 903.4b), WUBRG
/// bits: 0 when the mutation drops the choice.
pub(in crate::run::engine) fn chosen(m: Mutation, c: u8) -> u8 {
    if m == Mutation::ChosenColourIgnored {
        0
    } else {
        c
    }
}

/// The facts one deck is checked over, when the mutation reads them
/// differently for that deck: with two commanders, the second adds no colour
/// to the deck's identity (CR 702.124c broken); or a deck-construction ability
/// of a card in the deck's `main` lines is read as its commanders' (CR 903.5e
/// broken). `None`: the shared facts.
pub(in crate::run::engine) fn deck_pool(
    m: Mutation,
    pool: &[DeckFacts],
    commanders: &[CardId],
    main: &[Entry],
) -> Option<Vec<DeckFacts>> {
    match (m, commanders) {
        (Mutation::PartnerIdentityFirstOnly, [_, second]) => {
            let mut own = pool.to_vec();
            if let Some(f) = own.get_mut(usize::from(second.0)) {
                f.identity = Identity::NONE;
            }
            Some(own)
        }
        (Mutation::CommanderLimitFromTheDeck, [first, ..]) => {
            let build = main
                .iter()
                .filter_map(|e| pool.get(usize::from(e.card.0)))
                .map(|f| f.as_commander)
                .find(|b| *b != CommanderBuild::None)?;
            let mut own = pool.to_vec();
            if let Some(f) = own.get_mut(usize::from(first.0)) {
                f.as_commander = build;
            }
            Some(own)
        }
        _ => None,
    }
}

/// A card's deck-construction facts as the deck check reads them, after the
/// scenario's `copy-limit` or `commander-copy-limit` fact set them.
pub(in crate::run::engine) fn deck_rule(m: Mutation, f: &mut DeckFacts) {
    match m {
        Mutation::OwnCopyLimitIgnored => f.copy_limit = CopyLimit::Row,
        Mutation::CommanderLimitIgnored => f.as_commander = CommanderBuild::None,
        _ => {}
    }
}

/// The Commander row of `gx_prog::format::FORMATS`.
const COMMANDER_ROW: u8 = 0;

/// The format row as the deck check reads it for a deck with `commanders`
/// commanders: with two, the second is left out of the count (CR 702.124b
/// broken), so one more card is wanted.
pub(in crate::run::engine) fn deck_size(m: Mutation, commanders: usize, f: &mut Format) {
    if m == Mutation::PartnerSecondNotCounted && commanders == 2 {
        f.deck_min += 1;
        f.deck_max = f.deck_max.map(|n| n + 1);
    }
}

/// The format row as the deck check reads it.
pub(in crate::run::engine) fn deck_format(m: Mutation, f: &mut Format) {
    match m {
        Mutation::BrawlSizeAsCommander => (f.deck_min, f.deck_max) = (100, Some(100)),
        Mutation::BrawlNoCommanderRule => f.commander = None,
        Mutation::CommanderDeckNinetyNine if f.commander.is_some() => {
            f.deck_min = f.deck_min.saturating_sub(1);
            f.deck_max = f.deck_max.map(|n| n.saturating_sub(1));
        }
        Mutation::CommanderTwoCopies if f.commander.is_some() => f.copies = 2,
        Mutation::BrawlNoPlaneswalker => {
            if let Some(c) = f.commander.as_mut() {
                c.planeswalker = false;
            }
        }
        Mutation::BrawlBasicsNotExempt => {
            if let Some(c) = f.commander.as_mut() {
                c.colourless_basics = false;
            }
        }
        _ => {}
    }
}

/// A card's facts as the deck check reads them.
pub(in crate::run::engine) fn deck_facts(m: Mutation, f: &mut DeckFacts) {
    match m {
        Mutation::CommanderKindIgnored => {
            f.kinds = f.kinds.or(Kinds::LEGENDARY).or(Kinds::CREATURE);
        }
        Mutation::LandIdentityIgnored => f.land_types = LandTypes::NONE,
        Mutation::PlainCreaturesHaveNoDeckIdentity if f.kinds.has(Kinds::CREATURE) && !f.kinds.has(Kinds::LEGENDARY) => {
            f.identity = Identity::NONE;
        }
        Mutation::CommanderNeedsNoLegendary if f.kinds.has(Kinds::CREATURE) => {
            f.kinds = f.kinds.or(Kinds::LEGENDARY);
        }
        _ => {}
    }
}

/// The starting life the mutation gives format row `row` at `seats`.
pub(in crate::run::engine) fn start_life(m: Mutation, row: u8, seats: u8) -> Option<i32> {
    if m != Mutation::BrawlLifeAsCommander {
        return None;
    }
    let _ = row;
    gx_prog::format::format(COMMANDER_ROW).map(|f| i32::from(f.life(seats)))
}

impl<G: Layout> Game<G> {
    /// A concession the mutation leaves unanswered: the seats of `mask`
    /// concede while one of them holds a decision of the kind it breaks.
    pub(in crate::run::engine) fn cr_8_903_defers(
        &mut self,
        mask: u8,
    ) -> Result<bool, crate::run::Refusal> {
        use gx_core::control::DecisionKind;
        let kind = match self.mutation {
            Mutation::OrderConcedeDeferred => DecisionKind::TriggerOrder,
            _ => return Ok(false),
        };
        let held = self
            .pending()?
            .is_some_and(|d| d.kind == kind && mask & (1 << d.answerer) != 0);
        Ok(held)
    }
}
