//! `gx-scenario::run::engine::deck`: the `deck SEAT VERDICT` expectation
//! (docs/hld/16-scenarios.md, "Deck checks"; CR 903.5a, 903.5b, 903.5c).
//! A seat's deck is its `commander` lines and every `card` line it owns;
//! `gx-prog::format::check` judges it against the scenario's format row
//! over facts built from the card table: the name, colour identity from
//! `colour`, and kinds from `legendary`, `creature` and `basic`. Tooling: it
//! runs once at setup, never inside the engine.

use super::Mutation;
use crate::dsl::{Scenario, Setup};
use gx_prog::card::{CardId, DeckFacts, Identity, Kinds, LandTypes};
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

/// Each seat's verdict: `legal`, or the check's first failure as a word
/// (`size`, `copies`, `identity`, `commander` or the error's name).
pub(super) fn verdicts(sc: &Scenario, row: u8, mutation: Mutation) -> Vec<String> {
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
    let mut names: Vec<&str> = sc.defs.iter().map(|d| d.item.name.as_str()).collect();
    let mut decks = vec![(Vec::new(), Vec::<Entry>::new()); sc.seats as usize];
    for st in &sc.setup {
        let (owner, name, copies, cmdr) = match &st.item {
            Setup::Card {
                owner,
                name,
                copies,
                ..
            } => (owner.0, name, *copies, false),
            Setup::Commander { owner, name, .. } => (owner.0, name, 1, true),
            _ => continue,
        };
        let id = names.iter().position(|n| n == name).unwrap_or_else(|| {
            names.push(name);
            names.len() - 1
        });
        let card = CardId(u16::try_from(id).unwrap_or(u16::MAX));
        let Some((cmdrs, main)) = decks.get_mut(usize::from(owner)) else {
            continue;
        };
        if cmdr {
            cmdrs.push(card);
        } else if let Some(e) = main.iter_mut().find(|e: &&mut Entry| e.card == card) {
            e.count = e
                .count
                .saturating_add(u16::try_from(copies).unwrap_or(u16::MAX));
        } else {
            main.push(Entry {
                card,
                count: u16::try_from(copies).unwrap_or(u16::MAX),
            });
        }
    }
    let pool: Vec<DeckFacts> = (0..names.len())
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
                f.kinds = Kinds(k);
                f.land_types = land_types(&d.statics.subtypes);
                super::mutant::cr_8_903::deck_facts(mutation, &mut f);
                mutation.ext_deck_facts(&mut f);
            }
            f
        })
        .collect();
    decks
        .iter()
        .map(|(cmdrs, main)| {
            let deck = Deck {
                commanders: cmdrs,
                chosen: Identity::NONE,
                main,
                sideboard: &[],
            };
            match check(&format, &pool, &deck) {
                Ok(()) => "legal".to_string(),
                Err(DeckError::Size(_)) => "size".to_string(),
                Err(DeckError::Copies(_)) => "copies".to_string(),
                Err(DeckError::Identity(_)) => "identity".to_string(),
                Err(DeckError::LandIdentity(_)) => "land-identity".to_string(),
                Err(DeckError::CommanderCount(_) | DeckError::NotCommander(_)) => {
                    "commander".to_string()
                }
                Err(e) => format!("{e:?}"),
            }
        })
        .collect()
}
