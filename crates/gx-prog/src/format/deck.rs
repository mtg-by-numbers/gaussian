//! Deck checks: one pass over a deck list against a [`Format`] row.
//!
//! Design: [13](../../../../docs/hld/13-multiplayer.md) ("Deck checks"),
//! [903](../../../../docs/rules/903-commander.md), [702-b](../../../../docs/rules/702-b-multiplayer.md).
//!
//! Read-set: the program's [`DeckFacts`] table and the row; nothing in the
//! store. Cost: one facts load per entry, plus a pairwise name merge over the
//! entries (O(e^2) compares, e about 100), so duplicate entries of one name are
//! counted together. No allocation. Every count and length saturates at
//! `u32::MAX`, so no deck list can wrap a total below a limit.
//!
//! A line with a count of 0 puts no card in the deck: only the known-card
//! check reads it.

use crate::card::{
    CardId, CommanderBuild, CopyLimit, DeckFacts, Identity, Kinds, LandTypes, Pairing,
};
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
    /// Too many or too few commanders for the row (CR 903.3, 702.124g); the
    /// count saturates at `u32::MAX`.
    CommanderCount(u32),
    /// The card cannot be a commander (CR 903.3, 903.12c, 702.124k).
    NotCommander(CardId),
    /// Two commanders whose partner abilities do not pair (CR 702.124f to 702.124m).
    Pairing(CardId),
    /// The colours chosen before the game are more than the commanders with a
    /// colour choice may choose, one each (CR 903.4b).
    Chosen(Identity),
    /// The deck has this many cards, outside the row's size (CR 100.2a, 903.5a, 903.12d).
    Size(u32),
    /// The sideboard has this many cards, over the row's limit (CR 100.4a, 903.5f).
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
    /// The Attraction deck has this many cards, fewer than the ten of a constructed or the three of a limited deck
    /// (CR 718.2a, 718.2b).
    Attractions(u32),
    /// The deck comes with this many sticker sheets, fewer than the ten of a constructed deck (CR 123.2a).
    StickerSheets(u32),
}

fn facts(pool: &[DeckFacts], card: CardId) -> Result<&DeckFacts, DeckError> {
    pool.get(usize::from(card.0))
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

/// A length as a u32, saturating.
fn len32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn total(entries: &[Entry]) -> u32 {
    entries
        .iter()
        .fold(0u32, |t, e| t.saturating_add(u32::from(e.count)))
}

/// Checks `deck` against `format` over the program's facts table `pool`.
/// Returns the first failure, in the order: cards known, commanders (with the
/// chosen colours), size, sideboard, legality, copies, identity. Each stage
/// covers every line before the next starts.
pub fn check(format: &Format, pool: &[DeckFacts], deck: &Deck<'_>) -> Result<(), DeckError> {
    for e in lines(deck) {
        facts(pool, e.card)?;
    }
    let identity = match format.commander {
        Some(rule) => Some(commanders(&rule, pool, deck)?),
        None if !deck.commanders.is_empty() => {
            return Err(DeckError::CommanderCount(len32(deck.commanders.len())));
        }
        None if !deck.chosen.is_empty() => return Err(DeckError::Chosen(deck.chosen)),
        None => None,
    };
    sizes(format, pool, deck)?;
    legality(format, pool, deck)?;
    copies(format, pool, deck)?;
    if let (Some(identity), Some(rule)) = (identity, format.commander) {
        colours(&rule, pool, deck, identity)?;
    }
    Ok(())
}

/// Whether `format` is a limited one, whose legality field is no list (CR 100.2b).
fn limited(format: &Format) -> bool {
    format.legality == crate::format::LegalityField::Spare
}

/// The most Attractions and sticker sheets of one seat that a store has room for: there are fewer Attraction cards
/// and 48 sheets, and a constructed deck has each once (CR 718.2a, 123.2a).
pub const ATTRACTIONS_MAX: u32 = 40;

/// What the lines of a deck list come to ([`count`]). Each number saturates at `u32::MAX`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    /// The cards that count toward the deck's size: the commanders too (CR 903.5a), no Attraction (CR 718.2)
    /// and no sticker sheet, which is no card (CR 123.2).
    pub size: u32,
    /// The Attractions, a deck of their own (CR 718.2).
    pub attractions: u32,
    /// The sticker sheets (CR 123.2).
    pub sheets: u32,
}

impl Count {
    /// Whether a seat can hold it: at most `most` cards that count toward the size, and [`ATTRACTIONS_MAX`]
    /// others.
    pub const fn fits(self, most: u32) -> bool {
        self.size <= most && self.attractions.saturating_add(self.sheets) <= ATTRACTIONS_MAX
    }
}

/// Counts `commanders` cards and the deck's `main` lines: the one place that says which cards count toward a deck's
/// size. A card outside `pool` is refused.
pub fn count(
    pool: &[DeckFacts],
    commanders: usize,
    main: impl IntoIterator<Item = (CardId, u32)>,
) -> Result<Count, DeckError> {
    let mut n = Count {
        size: len32(commanders),
        ..Count::default()
    };
    for (card, copies) in main {
        let kinds = facts(pool, card)?.kinds;
        let to = if kinds.has(Kinds::ATTRACTION) {
            &mut n.attractions
        } else if kinds.has(Kinds::STICKER_SHEET) {
            &mut n.sheets
        } else {
            &mut n.size
        };
        *to = to.saturating_add(copies);
    }
    Ok(n)
}

/// Deck size with commanders and without Attractions and sticker sheets, how many of those there are, then
/// sideboard size.
fn sizes(format: &Format, pool: &[DeckFacts], deck: &Deck<'_>) -> Result<(), DeckError> {
    let main = deck.main.iter().map(|e| (e.card, u32::from(e.count)));
    let n = count(pool, deck.commanders.len(), main)?;
    let (size, own) = (n.size, n.attractions);
    if own != 0 && own < if limited(format) { 3 } else { 10 } {
        return Err(DeckError::Attractions(own));
    }
    // CR 123.2b: a limited deck has up to three; the engine takes three of any number at random.
    if n.sheets != 0 && n.sheets < 10 && !limited(format) {
        return Err(DeckError::StickerSheets(n.sheets));
    }
    let under = size < u32::from(format.deck_min);
    let over = format.deck_max.is_some_and(|m| size > u32::from(m));
    if under || over {
        return Err(DeckError::Size(size));
    }
    let side = total(deck.sideboard);
    if side > u32::from(format.sideboard) {
        return Err(DeckError::Sideboard(side));
    }
    Ok(())
}

/// Every line's status in the row's legality field: none may be not legal or banned.
fn legality(format: &Format, pool: &[DeckFacts], deck: &Deck<'_>) -> Result<(), DeckError> {
    // The spare field is no list: a limited deck takes the product's cards (CR 100.2b).
    if limited(format) {
        return Ok(());
    }
    for e in lines(deck).filter(|e| e.count > 0) {
        match facts(pool, e.card)?.legality.get(format.legality) {
            Status::NotLegal => return Err(DeckError::NotLegal(e.card)),
            Status::Banned => return Err(DeckError::Banned(e.card)),
            Status::Legal | Status::Restricted => {}
        }
    }
    Ok(())
}

/// Copies per name across every line (CR 100.2a, 100.4a, 903.5b). A restricted
/// card allows one; otherwise a card's own [`CopyLimit`] replaces the row's,
/// and a basic land is exempt.
fn copies(format: &Format, pool: &[DeckFacts], deck: &Deck<'_>) -> Result<(), DeckError> {
    for (i, e) in lines(deck).enumerate() {
        if e.count == 0 {
            continue;
        }
        let f = facts(pool, e.card)?;
        let own = match commander_limit(pool, deck, f)? {
            Some(l) => l,
            None => f.copy_limit,
        };
        let limit = match (f.legality.get(format.legality), own) {
            (Status::Restricted, _) => 1,
            // CR 718.2a, 123.2a: each Attraction and each sticker sheet of a constructed deck is unique.
            _ if apart(f) && !limited(format) => 1,
            (_, CopyLimit::Any) => continue,
            (_, CopyLimit::UpTo(n)) => u32::from(n),
            (_, CopyLimit::Row) if f.kinds.has(Kinds::BASIC) => continue,
            (_, CopyLimit::Row) => u32::from(format.copies),
        };
        if named_copies(pool, deck, i, f)?.is_some_and(|n| n > limit) {
            return Err(DeckError::Copies(e.card));
        }
    }
    Ok(())
}

/// Whether the card is an Attraction or a sticker sheet, each of which a constructed deck has once.
fn apart(f: &DeckFacts) -> bool {
    f.kinds.has(Kinds::ATTRACTION) || f.kinds.has(Kinds::STICKER_SHEET)
}

/// The copy limit a commander's own deck-construction ability gives card
/// `f` (CR 903.5e): read from the commanders only, never from a card in the
/// deck. With two commanders the first that names `f`'s kinds applies.
fn commander_limit(
    pool: &[DeckFacts],
    deck: &Deck<'_>,
    f: &DeckFacts,
) -> Result<Option<CopyLimit>, DeckError> {
    for &c in deck.commanders {
        if let CommanderBuild::Copies { kinds, limit } = facts(pool, c)?.as_commander
            && f.kinds.has(kinds)
        {
            return Ok(Some(limit));
        }
    }
    Ok(None)
}

/// The copies of `f`'s name over every line, or `None` when a line before
/// line `at` already has the name (each name is counted once, at its first line).
fn named_copies(
    pool: &[DeckFacts],
    deck: &Deck<'_>,
    at: usize,
    f: &DeckFacts,
) -> Result<Option<u32>, DeckError> {
    let mut copies = 0u32;
    for (j, o) in lines(deck).enumerate() {
        if o.count == 0 || facts(pool, o.card)?.name != f.name {
            continue;
        }
        if j < at {
            return Ok(None);
        }
        copies = copies.saturating_add(u32::from(o.count));
    }
    Ok(Some(copies))
}

/// Whether `f` can be a commander on its own (CR 903.3, 903.3a, 903.12c).
fn eligible(rule: &CommanderRule, f: &DeckFacts) -> bool {
    let k = f.kinds;
    k.has(Kinds::CAN_BE_COMMANDER)
        || (k.has(Kinds::LEGENDARY)
            && (k.has(Kinds::CREATURE)
                || k.has(Kinds::VEHICLE)
                || k.has(Kinds::SPACECRAFT_PT)
                || (rule.planeswalker && k.has(Kinds::PLANESWALKER))))
}

/// A legendary Background enchantment card (CR 702.124k).
fn background(f: &DeckFacts) -> bool {
    f.kinds.has(Kinds::LEGENDARY.or(Kinds::BACKGROUND))
}

fn has_pairing(f: &DeckFacts, p: Pairing) -> bool {
    f.pairings.contains(&p)
}

/// The commanders' checks; returns their combined identity (CR 702.124c,
/// 903.4b). The colours chosen before the game are checked here: one per
/// commander with a colour choice.
fn commanders(
    rule: &CommanderRule,
    pool: &[DeckFacts],
    deck: &Deck<'_>,
) -> Result<Identity, DeckError> {
    let n = deck.commanders.len();
    if n > rule.max() {
        return Err(DeckError::CommanderCount(len32(n)));
    }
    let (identity, choosers) = match *deck.commanders {
        [c] => {
            let f = facts(pool, c)?;
            if !eligible(rule, f) {
                return Err(DeckError::NotCommander(c));
            }
            (f.identity, u32::from(f.kinds.has(Kinds::CHOOSES_COLOUR)))
        }
        [a, b] => {
            let (fa, fb) = (facts(pool, a)?, facts(pool, b)?);
            pair(rule, (a, fa), (b, fb))?;
            let choosers = u32::from(fa.kinds.has(Kinds::CHOOSES_COLOUR))
                + u32::from(fb.kinds.has(Kinds::CHOOSES_COLOUR));
            (fa.identity.or(fb.identity), choosers)
        }
        _ => return Err(DeckError::CommanderCount(len32(n))),
    };
    if deck.chosen.count() > choosers {
        return Err(DeckError::Chosen(deck.chosen));
    }
    Ok(identity.or(deck.chosen))
}

/// Two commanders: each eligible, or a legendary Background beside a "choose a
/// Background" commander (CR 702.124k); and their partner abilities pair.
fn pair(
    rule: &CommanderRule,
    (a, fa): (CardId, &DeckFacts),
    (b, fb): (CardId, &DeckFacts),
) -> Result<(), DeckError> {
    for (c, f, other) in [(a, fa, fb), (b, fb, fa)] {
        let paired_background = background(f) && has_pairing(other, Pairing::ChooseBackground);
        if !eligible(rule, f) && !paired_background {
            return Err(DeckError::NotCommander(c));
        }
    }
    let any = fa
        .pairings
        .iter()
        .any(|&x| fb.pairings.iter().any(|&y| pairs((x, fa), (y, fb))));
    if any {
        Ok(())
    } else {
        Err(DeckError::Pairing(b))
    }
}

/// Whether ability `x` of card `a` pairs with ability `y` of card `b`. One
/// ability per card is used (CR 702.124g), and different abilities never
/// combine (CR 702.124f to 702.124m).
fn pairs((x, a): (Pairing, &DeckFacts), (y, b): (Pairing, &DeckFacts)) -> bool {
    let legend = Kinds::LEGENDARY.or(Kinds::CREATURE);
    // The other card of a choose-a-Background or Doctor's companion pair uses
    // no partner ability of its own.
    let one_way = |x: Pairing, me: &DeckFacts, other: &DeckFacts| match x {
        Pairing::ChooseBackground => background(other),
        Pairing::DoctorsCompanion => {
            me.kinds.has(legend)
                && other.kinds.has(legend)
                && other.kinds.has(Kinds::TIME_LORD_DOCTOR)
        }
        _ => false,
    };
    match (x, y) {
        (Pairing::Partner, Pairing::Partner) => true,
        (Pairing::PartnerText(p), Pairing::PartnerText(q)) => p == q,
        (Pairing::PartnerWith(p), Pairing::PartnerWith(q)) => p == b.name && q == a.name,
        _ => one_way(x, a, b) || one_way(y, b, a),
    }
}

/// Colour identity checks over every non-commander line (CR 903.5c, 903.5d,
/// 903.12e). A land's basic land types add their intrinsic mana (CR 305.6).
fn colours(
    rule: &CommanderRule,
    pool: &[DeckFacts],
    deck: &Deck<'_>,
    identity: Identity,
) -> Result<(), DeckError> {
    let exempt_basics = rule.colourless_basics && identity.is_empty();
    let mut basic_types = LandTypes::NONE;
    for e in deck
        .main
        .iter()
        .chain(deck.sideboard)
        .filter(|e| e.count > 0)
    {
        let f = facts(pool, e.card)?;
        if !f.identity.within(identity) {
            return Err(DeckError::Identity(e.card));
        }
        let produces = f.produces.or(f.land_types.mana());
        if f.land_types.is_empty() || produces.within(identity) {
            continue;
        }
        if exempt_basics && f.kinds.has(Kinds::BASIC) && f.land_types.count() == 1 {
            basic_types = basic_types.or(f.land_types);
            if basic_types.count() == 1 {
                continue;
            }
        }
        return Err(DeckError::LandIdentity(e.card));
    }
    Ok(())
}
