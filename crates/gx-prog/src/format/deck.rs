//! Deck checks: one pass over a deck list against a [`Format`] row.
//!
//! Design: [13](../../../../docs/hld/13-multiplayer.md) ("Deck checks"),
//! [903](../../../../docs/rules/903-commander.md), [702-b](../../../../docs/rules/702-b-multiplayer.md).
//!
//! Read-set: the program's [`DeckFacts`] table and the row; nothing in the
//! store. Cost: one facts load per entry, plus a pairwise name merge over the
//! entries (O(e^2) compares, e about 100), so duplicate entries of one name are
//! counted together. No allocation.

use crate::card::{CardId, DeckFacts, Identity, Kinds, LandTypes, Pairing};
use crate::format::{CommanderRule, Format, Status};

/// One deck-list line: a card and how many copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The card definition.
    pub card: CardId,
    /// Copies.
    pub count: u16,
}

/// A deck list as the host submits it.
#[derive(Clone, Copy, Debug)]
pub struct Deck<'a> {
    /// The commanders, none for a format without them; they count toward the
    /// deck size (CR 903.5a, 702.124b).
    pub commanders: &'a [CardId],
    /// Colours chosen before the game by a commander's ability, added to the
    /// commander's identity (CR 903.4b).
    pub chosen: Identity,
    /// The deck, commanders not repeated.
    pub main: &'a [Entry],
    /// The sideboard.
    pub sideboard: &'a [Entry],
}

/// Why a deck was rejected; card-specific errors name the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeckError {
    /// A card id outside the program's facts table.
    UnknownCard(CardId),
    /// Too many or too few commanders for the row (CR 903.3, 702.124g).
    CommanderCount(u8),
    /// The card cannot be a commander (CR 903.3, 903.12c, 702.124k).
    NotCommander(CardId),
    /// Two commanders whose partner abilities do not pair (CR 702.124f to 702.124m).
    Pairing(CardId),
    /// The deck has this many cards, outside the row's size (CR 100.2a, 903.5a, 903.12d).
    Size(u32),
    /// The sideboard has this many cards, over the row's limit (CR 100.4a, 903.5e).
    Sideboard(u32),
    /// More copies of this card's name than the row or its restriction allow
    /// (CR 100.2a, 100.4a, 903.5b).
    Copies(CardId),
    /// The card is not legal in the row's legality field.
    NotLegal(CardId),
    /// The card is banned.
    Banned(CardId),
    /// The card's identity is outside the commanders' (CR 903.5c).
    Identity(CardId),
    /// The card has a basic land type and could produce a colour outside the
    /// commanders' identity (CR 903.5d, 903.12e).
    LandIdentity(CardId),
}

fn facts(pool: &[DeckFacts], card: CardId) -> Result<&DeckFacts, DeckError> {
    pool.get(card.0 as usize)
        .ok_or(DeckError::UnknownCard(card))
}

/// Every line of the deck, commanders first (one copy each), then the deck,
/// then the sideboard.
fn lines<'a>(deck: &'a Deck<'a>) -> impl Iterator<Item = Entry> + 'a {
    deck.commanders
        .iter()
        .map(|&card| Entry { card, count: 1 })
        .chain(deck.main.iter().copied())
        .chain(deck.sideboard.iter().copied())
}

fn total(entries: &[Entry]) -> u32 {
    entries.iter().map(|e| u32::from(e.count)).sum()
}

/// Checks `deck` against `format` over the program's facts table `pool`.
/// Returns the first failure, in the order: cards known, commanders, size,
/// sideboard, legality, copies, identity.
pub fn check(format: &Format, pool: &[DeckFacts], deck: &Deck<'_>) -> Result<(), DeckError> {
    for e in lines(deck) {
        facts(pool, e.card)?;
    }
    let identity = match format.commander {
        Some(rule) => Some(commanders(&rule, pool, deck)?),
        None if deck.commanders.is_empty() => None,
        None => return Err(DeckError::CommanderCount(deck.commanders.len() as u8)),
    };

    let size = deck.commanders.len() as u32 + total(deck.main);
    let under = size < u32::from(format.deck_min);
    let over = format.deck_max.is_some_and(|m| size > u32::from(m));
    if under || over {
        return Err(DeckError::Size(size));
    }
    let side = total(deck.sideboard);
    if side > u32::from(format.sideboard) {
        return Err(DeckError::Sideboard(side));
    }

    // Legality, then copies per name across every line (CR 100.4a).
    for (i, e) in lines(deck).enumerate() {
        let f = facts(pool, e.card)?;
        let limit = match f.legality.get(format.legality) {
            Status::NotLegal => return Err(DeckError::NotLegal(e.card)),
            Status::Banned => return Err(DeckError::Banned(e.card)),
            Status::Restricted => 1,
            Status::Legal => u32::from(format.copies),
        };
        if f.kinds.has(Kinds::BASIC) {
            continue;
        }
        // Count each name once, at its first line.
        let mut seen = false;
        let mut copies = 0u32;
        for (j, o) in lines(deck).enumerate() {
            if facts(pool, o.card)?.name != f.name {
                continue;
            }
            if j < i {
                seen = true;
                break;
            }
            copies += u32::from(o.count);
        }
        if !seen && copies > limit {
            return Err(DeckError::Copies(e.card));
        }
    }

    if let (Some(identity), Some(rule)) = (identity, format.commander) {
        colours(&rule, pool, deck, identity)?;
    }
    Ok(())
}

/// The commanders' checks; returns their combined identity (CR 702.124c, 903.4b).
fn commanders(
    rule: &CommanderRule,
    pool: &[DeckFacts],
    deck: &Deck<'_>,
) -> Result<Identity, DeckError> {
    let n = deck.commanders.len();
    if n == 0 || n > usize::from(rule.max) {
        return Err(DeckError::CommanderCount(n as u8));
    }
    let eligible = |f: &DeckFacts| {
        let k = f.kinds;
        k.has(Kinds::CAN_BE_COMMANDER)
            || (k.has(Kinds::LEGENDARY)
                && (k.has(Kinds::CREATURE)
                    || k.has(Kinds::VEHICLE)
                    || k.has(Kinds::SPACECRAFT_PT)
                    || (rule.planeswalker && k.has(Kinds::PLANESWALKER))))
    };
    let mut identity = deck.chosen;
    if n == 1 {
        let c = deck.commanders[0];
        let f = facts(pool, c)?;
        if !eligible(f) {
            return Err(DeckError::NotCommander(c));
        }
        return Ok(identity.or(f.identity));
    }
    let (a, b) = (deck.commanders[0], deck.commanders[1]);
    let (fa, fb) = (facts(pool, a)?, facts(pool, b)?);
    // A Background may only be the second half of a choose-a-Background pair
    // (CR 702.124k).
    for (c, f, other) in [(a, fa, fb), (b, fb, fa)] {
        let background =
            f.kinds.has(Kinds::BACKGROUND) && other.pairing == Pairing::ChooseBackground;
        if !eligible(f) && !background {
            return Err(DeckError::NotCommander(c));
        }
    }
    if !pairs(fa, fb) {
        return Err(DeckError::Pairing(b));
    }
    identity = identity.or(fa.identity).or(fb.identity);
    Ok(identity)
}

/// Whether two commanders' partner abilities let them pair (CR 702.124f to 702.124m).
fn pairs(a: &DeckFacts, b: &DeckFacts) -> bool {
    let one_way = |x: &DeckFacts, y: &DeckFacts| match x.pairing {
        Pairing::ChooseBackground => y.kinds.has(Kinds::BACKGROUND) && y.pairing == Pairing::None,
        Pairing::DoctorsCompanion => {
            y.kinds.has(Kinds::TIME_LORD_DOCTOR)
                && y.kinds.has(Kinds::LEGENDARY.or(Kinds::CREATURE))
        }
        _ => false,
    };
    match (a.pairing, b.pairing) {
        (Pairing::Partner, Pairing::Partner) => true,
        (Pairing::PartnerText(x), Pairing::PartnerText(y)) => x == y,
        (Pairing::PartnerWith(x), Pairing::PartnerWith(y)) => x == b.name && y == a.name,
        _ => one_way(a, b) || one_way(b, a),
    }
}

/// Colour identity checks over every non-commander line (CR 903.5c, 903.5d, 903.12e).
fn colours(
    rule: &CommanderRule,
    pool: &[DeckFacts],
    deck: &Deck<'_>,
    identity: Identity,
) -> Result<(), DeckError> {
    let exempt_basics = rule.colourless_basics && identity.is_empty();
    let mut basic_types = LandTypes::NONE;
    for e in deck.main.iter().chain(deck.sideboard) {
        let f = facts(pool, e.card)?;
        if !f.identity.within(identity) {
            return Err(DeckError::Identity(e.card));
        }
        if f.land_types.0 != 0 && !f.produces.within(identity) {
            if exempt_basics && f.kinds.has(Kinds::BASIC) && f.land_types.0.count_ones() == 1 {
                basic_types = LandTypes(basic_types.0 | f.land_types.0);
                if basic_types.0.count_ones() == 1 {
                    continue;
                }
            }
            return Err(DeckError::LandIdentity(e.card));
        }
    }
    Ok(())
}
