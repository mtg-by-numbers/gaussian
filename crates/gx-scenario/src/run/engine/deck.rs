//! `gx-scenario::run::engine::deck`: the `deck SEAT VERDICT` expectation
//! (docs/hld/16-scenarios.md, "Deck checks"; CR 903.5a, 903.5b, 903.5c).
//! A seat's deck is its `commander` lines and every `card` line it owns;
//! `gx-prog::format::check` judges it against the scenario's format row
//! over facts built from the card table: the name, colour identity from
//! `colour`, and kinds from `legendary`, `creature` and `basic`. Tooling: it
//! runs once at setup, never inside the engine.
//!
//! A seat's sideboard (CR 100.4) is every setup fact a lane's `sideboard`
//! word makes ([`SIDEBOARD`]: `SEAT "Name" [N]`, cr2-seams2); the game
//! skips those lines, so only this check reads them.
//!
//! A card's own copy limit ([`COPY_LIMIT`], CR 100.2a, 113.6n) and a
//! commander's deck-construction ability ([`COMMANDER_COPY_LIMIT`], CR 903.5e)
//! are setup facts of the same lane, also read by this check alone.

use super::Mutation;
use crate::dsl::{Arg, ExtFact, Scenario, Setup};
use gx_prog::card::{CardId, CommanderBuild, CopyLimit, DeckFacts, Identity, Kinds, LandTypes};
use gx_prog::format::{Deck, DeckError, Entry, Legality, check};
use gx_prog::table::NameId;

/// The def's type and supertype bits the facts read (02-signature order).
const CREATURE: u16 = 1 << 3;
const PLANESWALKER: u16 = 1 << 11;
const BASIC: u8 = 1;
const LEGENDARY: u8 = 1 << 1;

/// The basic land types among a def's subtypes (CR 305.6, 903.5d).
fn land_types(subtypes: &[String]) -> LandTypes {
    let bits = subtypes.iter().fold(0u8, |b, s| {
        b | match s.as_str() {
            "Plains" => LandTypes::PLAINS.bits(),
            "Island" => LandTypes::ISLAND.bits(),
            "Swamp" => LandTypes::SWAMP.bits(),
            "Mountain" => LandTypes::MOUNTAIN.bits(),
            "Forest" => LandTypes::FOREST.bits(),
            _ => 0,
        }
    });
    LandTypes::from_bits(bits)
}

/// The word of a setup fact that puts cards in a seat's sideboard.
pub(super) const SIDEBOARD: &str = "sideboard";

/// The word of a setup fact that sets a card's own copy limit (113.6n).
pub(super) const COPY_LIMIT: &str = "copy-limit";

/// The word of a setup fact that gives a card a deck-construction ability as
/// a deck's commander (903.5e).
pub(super) const COMMANDER_COPY_LIMIT: &str = "commander-copy-limit";

/// Whether a setup fact's word is read by the deck check alone, so the game
/// skips it.
pub(super) fn deck_only(word: &str) -> bool {
    [SIDEBOARD, COPY_LIMIT, COMMANDER_COPY_LIMIT].contains(&word)
}

/// A copy limit argument: `any` or a count.
fn limit_of(a: &Arg) -> Option<CopyLimit> {
    match a {
        Arg::Word(w) if w == "any" => Some(CopyLimit::Any),
        Arg::Int(n) => u8::try_from(*n).ok().map(CopyLimit::UpTo),
        _ => None,
    }
}

/// The kind bits a `commander-copy-limit` kind word names.
fn kind_of(a: &Arg) -> Kinds {
    match a {
        Arg::Word(w) if w == "creature" => Kinds::CREATURE,
        Arg::Word(w) if w == "planeswalker" => Kinds::PLANESWALKER,
        Arg::Word(w) if w == "legendary" => Kinds::LEGENDARY,
        Arg::Word(w) if w == "basic" => Kinds::BASIC,
        _ => Kinds(0),
    }
}

/// Writes each `copy-limit` and `commander-copy-limit` fact into the facts of
/// the card it names (CR 113.6n, 903.5e), as the mutation reads them.
fn deck_rules(sc: &Scenario, mutation: Mutation, names: &[&str], pool: &mut [DeckFacts]) {
    // A real card's own facts, compiled from its text, meet the wrong engine too.
    for facts in pool.iter_mut() {
        super::mutant::cr_8_903::deck_rule(mutation, facts);
    }
    for st in &sc.setup {
        let Setup::Ext(f) = &st.item else { continue };
        let Some((Arg::Name(n), rest)) = f.args.split_first() else {
            continue;
        };
        let Some(facts) = names
            .iter()
            .position(|m| m == n)
            .and_then(|i| pool.get_mut(i))
        else {
            continue;
        };
        let Some(limit) = rest.last().and_then(limit_of) else {
            continue;
        };
        if f.word == COPY_LIMIT {
            facts.copy_limit = limit;
        } else if f.word == COMMANDER_COPY_LIMIT {
            let kinds = rest.iter().fold(Kinds(0), |k, a| k.or(kind_of(a)));
            facts.as_commander = CommanderBuild::Copies { kinds, limit };
        }
        super::mutant::cr_8_903::deck_rule(mutation, facts);
    }
}

/// A sideboard fact's owner, card name and copies (`SEAT "Name" [N]`).
pub(super) fn sideboard(f: &ExtFact) -> Option<(u8, &str, u32)> {
    if f.word != SIDEBOARD {
        return None;
    }
    match f.args.as_slice() {
        [Arg::Seat(s), Arg::Name(n)] => Some((s.0, n, 1)),
        [Arg::Seat(s), Arg::Name(n), Arg::Int(k)] => Some((s.0, n, u32::try_from(*k).ok()?)),
        _ => None,
    }
}

/// Adds `copies` of `card` to a pile.
fn add(pile: &mut Vec<Entry>, card: CardId, copies: u32) {
    let count = u16::try_from(copies).unwrap_or(u16::MAX);
    match pile.iter_mut().find(|e| e.card == card) {
        Some(e) => e.count = e.count.saturating_add(count),
        None => pile.push(Entry { card, count }),
    }
}

/// Which pile a setup line's card goes to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pile {
    Commander,
    Main,
    Side,
}

/// The card table's facts as the deck check reads them, one row per name in
/// `names`: identity from `colour`, kinds from the type words and
/// `chooses-colour` (CR 903.4b), land types from the basic land subtypes
/// (CR 305.6, 903.5d). A lane or the mutation may rewrite them.
fn pool(sc: &Scenario, mutation: Mutation, names: &[&str]) -> Vec<DeckFacts> {
    (0..names.len())
        .map(|i| {
            let mut f = DeckFacts::new(NameId(i as u32));
            f.legality = Legality::ALL_LEGAL;
            if let Some(d) = sc.defs.get(i).map(|d| &d.item) {
                if mutation != Mutation::DeckIdentityIgnored {
                    f.identity = Identity::from_bits(d.face.colours);
                }
                let mut k = 0;
                if d.supertypes & LEGENDARY != 0 {
                    k |= Kinds::LEGENDARY.0;
                }
                if d.types & CREATURE != 0 {
                    k |= Kinds::CREATURE.0;
                }
                if d.supertypes & BASIC != 0 {
                    k |= Kinds::BASIC.0;
                }
                if d.types & PLANESWALKER != 0 {
                    k |= Kinds::PLANESWALKER.0;
                }
                if d.chooses_colour {
                    k |= Kinds::CHOOSES_COLOUR.0;
                }
                f.kinds = Kinds(k);
                f.land_types = land_types(&d.statics.subtypes);
                super::mutant::cr_8_903::deck_facts(mutation, &mut f);
                mutation.ext_deck_facts(&mut f);
            }
            f
        })
        .collect()
}

/// Each seat's verdict: `legal`, or the check's first failure as a word
/// (`size`, `copies`, `identity`, `chosen`, `commander` or the error's name).
pub(super) fn verdicts(
    sc: &Scenario,
    row: u8,
    mutation: Mutation,
    real: Option<&[DeckFacts]>,
) -> Vec<String> {
    let Some(&format) = gx_prog::format::format(row) else {
        return Vec::new();
    };
    let mut format = format;
    match mutation {
        Mutation::DeckSizeIgnored => (format.deck_min, format.deck_max) = (0, None),
        Mutation::DeckCopiesIgnored => format.copies = u8::MAX,
        _ => {}
    }
    super::mutant::cr_8_903::deck_format(mutation, &mut format);
    mutation.ext_deck_format(&mut format);
    super::mutant::cr_1xx_a::deck_format(mutation, &mut format);
    let mut names: Vec<&str> = sc.defs.iter().map(|d| d.item.name.as_str()).collect();
    let mut decks = vec![(Vec::new(), Vec::<Entry>::new(), Vec::<Entry>::new()); sc.seats as usize];
    // CR 903.4b: the colours each seat's commanders chose before the game.
    let mut picked = vec![0u8; sc.seats as usize];
    for st in &sc.setup {
        let (owner, name, copies, pile) = match &st.item {
            Setup::Card {
                owner,
                name,
                copies,
                ..
            } => (owner.0, name.as_str(), *copies, Pile::Main),
            Setup::Commander {
                owner,
                name,
                chosen,
                ..
            } => {
                if let Some(b) = picked.get_mut(usize::from(owner.0)) {
                    *b |= chosen;
                }
                (owner.0, name.as_str(), 1, Pile::Commander)
            }
            Setup::Ext(f) => match sideboard(f) {
                Some((owner, name, copies)) => (owner, name, copies, Pile::Side),
                None => continue,
            },
            _ => continue,
        };
        let id = names.iter().position(|n| *n == name).unwrap_or_else(|| {
            names.push(name);
            names.len() - 1
        });
        let card = CardId(u16::try_from(id).unwrap_or(u16::MAX));
        let Some((cmdrs, main, side)) = decks.get_mut(usize::from(owner)) else {
            continue;
        };
        match pile {
            Pile::Commander => cmdrs.push(card),
            Pile::Main => add(main, card, copies),
            Pile::Side => add(side, card, copies),
        }
    }
    let mut pool = pool(sc, mutation, &names);
    // Real cards: the compiler's facts stand in for the def words'.
    for (slot, f) in pool.iter_mut().zip(real.unwrap_or_default()) {
        *slot = *f;
        // A rule-wide wrong engine of the deck check breaks a real card's facts
        // the way it breaks a def's.
        if mutation == Mutation::DeckIdentityIgnored {
            slot.identity = Identity::NONE;
        }
        super::mutant::cr_8_903::deck_facts(mutation, slot);
        mutation.ext_deck_facts(slot);
    }
    deck_rules(sc, mutation, &names, &mut pool);
    decks
        .iter()
        .enumerate()
        .map(|(seat, (cmdrs, main, side))| {
            let bits =
                super::mutant::cr_8_903::chosen(mutation, picked.get(seat).copied().unwrap_or(0));
            let deck = Deck {
                commanders: cmdrs,
                chosen: Identity::from_bits(bits),
                main,
                sideboard: side,
            };
            let own = super::mutant::cr_8_903::deck_pool(mutation, &pool, cmdrs, main);
            let mut format = format;
            super::mutant::cr_8_903::deck_size(mutation, cmdrs.len(), &mut format);
            match check(&format, own.as_deref().unwrap_or(&pool), &deck) {
                Ok(()) => "legal".to_string(),
                Err(DeckError::Size(_)) => "size".to_string(),
                Err(DeckError::Copies(_)) => "copies".to_string(),
                Err(DeckError::Identity(_)) => "identity".to_string(),
                Err(DeckError::LandIdentity(_)) => "land-identity".to_string(),
                Err(DeckError::Chosen(_)) => "chosen".to_string(),
                Err(DeckError::CommanderCount(_) | DeckError::NotCommander(_)) => {
                    "commander".to_string()
                }
                // CR 702.124f: two commanders whose partner abilities do not pair.
                Err(DeckError::Pairing(_)) => "pairing".to_string(),
                Err(e) => format!("{e:?}"),
            }
        })
        .collect()
}
