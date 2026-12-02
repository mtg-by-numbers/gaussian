//! `gx-prog::format`: format rows and deck checks (CR 903.5, 903.12).
//!
//! Design: [13-multiplayer.md](../../../docs/hld/13-multiplayer.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//! Format list: [D23](../../../docs/hld/00-decisions.md); legality word and the
//! order of work: [15](../../../docs/hld/15-everything-in.md).
//!
//! - [`FORMATS`]: one [`Format`] row per format, Commander first. A row is data:
//!   rules code reads its columns, never the format id (15, "No special case by
//!   format"). The store header's `format` byte is the row's index (13).
//! - [`Legality`]: the per-card legality word, two bits per format field.
//! - [`deck::check`]: the deck checks (CR 100.2a, 100.4a, 903.3 to 903.5f,
//!   903.12c to 903.12e, 702.124), over [`DeckFacts`](crate::card::DeckFacts).
//!
//! Nothing here allocates (`tests/format_deck.rs`).

pub mod deck;
pub mod legality;

pub use deck::{Deck, DeckError, Entry, check};
pub use legality::{FIELDS, Legality, LegalityField, Status};

/// A format row's index: the store header's `format` byte (13-seat-header).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FormatId {
    /// Commander (CR 903): the headline format, first.
    Commander = 0,
    /// The Brawl option of Commander (CR 903.12).
    Brawl = 1,
    /// Legacy (constructed).
    Legacy = 2,
    /// Vintage (constructed).
    Vintage = 3,
    /// Pauper (constructed).
    Pauper = 4,
    /// Modern (constructed).
    Modern = 5,
    /// Pioneer (constructed).
    Pioneer = 6,
    /// Standard (constructed).
    Standard = 7,
    /// Limited (CR 100.2b): decks built from a sealed pool or draft.
    Limited = 8,
}

/// When a seat's first mulligan is free (CR 103.5c, 800.6, 903.12g).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FreeMulligan {
    /// In a multiplayer game only (CR 800.6).
    Multiplayer,
    /// In every game (CR 903.12g).
    Always,
}

/// The multiplayer variant a row plays with more than two seats.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Multiplayer {
    /// Free-for-All (CR 806.1) with attack multiple players (806.2b), no range
    /// of influence (806.2a) and no deploy (806.2c). Team variants are deferred (D23).
    FreeForAll,
}

/// The commander columns of a row (CR 903.3, 903.10a, 903.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CommanderRule {
    /// Two commanders may be designated with a partner ability (CR 702.124a).
    /// A bool, not a count: no row can allow more than two (CR 702.124g).
    pub partners: bool,
    /// A planeswalker card may be the commander (CR 903.12c).
    pub planeswalker: bool,
    /// A colourless commander allows basic lands of one basic land type (CR 903.12e).
    pub colourless_basics: bool,
    /// Combat damage from one commander that makes a seat lose; `None` when the
    /// 704.6c check is off (CR 903.10a, 903.12h).
    pub damage_threshold: Option<u8>,
}

/// One format row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    /// The row's index.
    pub id: FormatId,
    /// The format's name.
    pub name: &'static str,
    /// Minimum deck size, commanders included (CR 100.2a, 100.5, 903.5a, 903.12d).
    pub deck_min: u16,
    /// Maximum deck size; `None` when there is none (CR 100.5).
    pub deck_max: Option<u16>,
    /// Most copies of one English name across deck and sideboard, basic lands
    /// excepted (CR 100.2a, 100.4a, 903.5b). A restricted card allows one.
    pub copies: u8,
    /// Most sideboard cards; 0 means no sideboard (CR 100.4a, 903.5f).
    pub sideboard: u8,
    /// Starting life in a two-player game (CR 119.1, 119.1c, 119.1d).
    pub life_two: u8,
    /// Starting life in a multiplayer game.
    pub life_multi: u8,
    /// Starting hand size (CR 103.5, 903.7).
    pub hand: u8,
    /// Commander columns, or `None` for a format without commanders.
    pub commander: Option<CommanderRule>,
    /// When the first mulligan is free.
    pub free_mulligan: FreeMulligan,
    /// The starting player skips their first draw in a two-player game (CR 103.8a, 800.7).
    pub two_player_skips_first_draw: bool,
    /// Fewest seats (CR 903.2; 13's const `N`).
    pub seats_min: u8,
    /// Most seats (13's const `N`, at most 8).
    pub seats_max: u8,
    /// The variant above two seats (CR 806.2, 903.2).
    pub multiplayer: Multiplayer,
    /// Cards from outside the game may be brought in by effects other than
    /// named rules (false for Commander, CR 903.11).
    pub outside_game: bool,
    /// The legality-word field the card check reads.
    pub legality: LegalityField,
    /// The CR ids the row's numbers come from.
    pub cites: &'static [&'static str],
}

const COMMANDER_CITES: &[&str] = &[
    "903.1", "903.2", "903.3", "903.5a", "903.5b", "903.5f", "903.7", "119.1c", "903.10a",
    "903.11", "800.6", "800.7", "103.8a", "702.124g", "806.2",
];
const BRAWL_CITES: &[&str] = &[
    "903.12a", "903.12c", "903.12d", "903.12e", "903.12f", "119.1d", "903.12g", "903.12h",
];
const CONSTRUCTED_CITES: &[&str] = &[
    "100.2a", "100.4a", "100.5", "119.1", "103.5", "800.6", "103.8a", "806.2",
];

const LIMITED_CITES: &[&str] = &["100.2b", "100.4a", "100.5", "119.1", "103.5", "800.6"];

const fn constructed(id: FormatId, name: &'static str, legality: LegalityField) -> Format {
    Format {
        id,
        name,
        deck_min: 60,
        deck_max: None,
        copies: 4,
        sideboard: 15,
        life_two: 20,
        life_multi: 20,
        hand: 7,
        commander: None,
        free_mulligan: FreeMulligan::Multiplayer,
        two_player_skips_first_draw: true,
        seats_min: 2,
        seats_max: 8,
        multiplayer: Multiplayer::FreeForAll,
        outside_game: true,
        legality,
        cites: CONSTRUCTED_CITES,
    }
}

/// Every format row, in [`FormatId`] order, Commander first.
pub const FORMATS: [Format; 9] = [
    Format {
        id: FormatId::Commander,
        name: "Commander",
        deck_min: 100,
        deck_max: Some(100),
        copies: 1,
        sideboard: 0,
        life_two: 40,
        life_multi: 40,
        hand: 7,
        commander: Some(CommanderRule {
            partners: true,
            planeswalker: false,
            colourless_basics: false,
            damage_threshold: Some(21),
        }),
        free_mulligan: FreeMulligan::Multiplayer,
        two_player_skips_first_draw: true,
        seats_min: 2,
        seats_max: 8,
        multiplayer: Multiplayer::FreeForAll,
        outside_game: false,
        legality: LegalityField::Commander,
        cites: COMMANDER_CITES,
    },
    Format {
        id: FormatId::Brawl,
        name: "Brawl",
        deck_min: 60,
        deck_max: Some(60),
        copies: 1,
        sideboard: 0,
        life_two: 25,
        life_multi: 30,
        hand: 7,
        commander: Some(CommanderRule {
            partners: true,
            planeswalker: true,
            colourless_basics: true,
            damage_threshold: None,
        }),
        free_mulligan: FreeMulligan::Always,
        two_player_skips_first_draw: true,
        seats_min: 2,
        seats_max: 8,
        multiplayer: Multiplayer::FreeForAll,
        outside_game: false,
        // 15: the Commander field also feeds Brawl's card check; a Brawl
        // legal-set table (903.12b) is deferred.
        legality: LegalityField::Commander,
        cites: BRAWL_CITES,
    },
    constructed(FormatId::Legacy, "Legacy", LegalityField::Legacy),
    constructed(FormatId::Vintage, "Vintage", LegalityField::Vintage),
    constructed(FormatId::Pauper, "Pauper", LegalityField::Pauper),
    constructed(FormatId::Modern, "Modern", LegalityField::Modern),
    constructed(FormatId::Pioneer, "Pioneer", LegalityField::Pioneer),
    constructed(FormatId::Standard, "Standard", LegalityField::Standard),
    Format {
        // CR 100.2b: at least 40 cards, and as many copies of a card as the
        // product held. The row's copy limit is the column's largest value:
        // the pool, not the format, bounds the copies. Cards come from the
        // product, so the spare legality field is read by no card check.
        deck_min: 40,
        copies: u8::MAX,
        sideboard: u8::MAX,
        cites: LIMITED_CITES,
        ..constructed(FormatId::Limited, "Limited", LegalityField::Spare)
    },
];

/// The row for a store header's `format` byte.
pub const fn format(index: u8) -> Option<&'static Format> {
    match FORMATS.split_at_checked(index as usize) {
        Some((_, [row, ..])) => Some(row),
        _ => None,
    }
}

impl CommanderRule {
    /// Most commanders a deck may have: 1, or 2 with [`partners`](CommanderRule::partners).
    pub const fn max(&self) -> usize {
        if self.partners { 2 } else { 1 }
    }
}

impl Format {
    /// Whether a game of `seats` seats may use this row (a refusal, not a stall).
    pub const fn seats_ok(&self, seats: u8) -> bool {
        seats >= self.seats_min && seats <= self.seats_max
    }

    /// Starting life at `seats` seats.
    pub const fn life(&self, seats: u8) -> u8 {
        if seats > 2 {
            self.life_multi
        } else {
            self.life_two
        }
    }

    /// Whether a seat's first mulligan is free at `seats` seats.
    pub const fn first_mulligan_free(&self, seats: u8) -> bool {
        match self.free_mulligan {
            FreeMulligan::Always => true,
            FreeMulligan::Multiplayer => seats > 2,
        }
    }

    /// Whether the starting player draws on their first turn at `seats` seats.
    pub const fn starting_player_draws(&self, seats: u8) -> bool {
        !(self.two_player_skips_first_draw && seats <= 2)
    }

    /// The commander damage threshold, if the 704.6c check is on.
    pub const fn damage_threshold(&self) -> Option<u8> {
        match self.commander {
            Some(c) => c.damage_threshold,
            None => None,
        }
    }
}

/// The rule-map cells (`docs/rules/*.md`) homed in `gx-prog::format` or the
/// format table that this module builds: a row column or a deck check.
/// `tests/format_rules.rs` holds this list equal to the docs, both ways.
pub const BUILT: &[&str] = &[
    "119.1c",
    "119.1d",
    "702.124a",
    "702.124b",
    "702.124f-702.124g",
    "702.124h-702.124j",
    "702.124k",
    "702.124m",
    "800.2",
    "800.6",
    "800.7",
    "806.1",
    "806.2",
    "806.2a",
    "806.2b",
    "806.2c",
    "903.1",
    "903.2",
    "903.3",
    "903.4b",
    "903.5",
    "903.5a",
    "903.5b",
    "903.5c",
    "903.5d",
    "903.5f",
    "903.7",
    "903.11",
    "903.12a",
    "903.12c",
    "903.12d",
    "903.12e",
    "903.12f",
    "903.12g",
    "903.12h",
];

/// Cells homed here and not built yet: companion needs the outside-the-game
/// zone and a companion condition filter (702-b); a commander's own
/// deck-construction abilities (903.5e) need the deck check to read them.
pub const NOT_BUILT: &[&str] = &["702.139a", "702.139b", "903.5e"];
