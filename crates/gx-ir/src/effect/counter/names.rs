//! `gx-ir::effect::counter::names`: the append-only name lists behind
//! [`super::Counter::Plain`] and [`super::Counter::Keyword`] (CR 122.1,
//! 122.1b). Moved out of [`super`] unchanged (the file-length cap);
//! `gx_ir::effect` re-exports every item.

/// The counter names, without the `Counter` suffix the parser writes, that
/// have no rules meaning of their own (CR 122.1): a kind with a rule of its
/// own, a keyword counter (CR 122.1b) or a player's counter is never here. Append only: a
/// [`super::Counter::Plain`] is an index into this list, and its counter-pool id is
/// [`plain_counter_id`].
pub const PLAIN_COUNTERS: &[&str] = &[
    "Oil",
    "Quest",
    "Spore",
    "Verse",
    "Storage",
    "Depletion",
    "Ki",
    "Bounty",
    "Brick",
    "Fuse",
    "Pressure",
    "Coin",
    "Doom",
    "Feather",
    "Growth",
    "Hit",
    "Slime",
    "Acorn",
    "Aegis",
    "Arrowhead",
    "Blessing",
    "Bloodstain",
    "Bribery",
    "Collection",
    "Corruption",
    "Death",
    "Descent",
    "Devotion",
    "Enlightened",
    "Fate",
    "Feeding",
    "Fire",
    "Foreshadow",
    "Gem",
    "Harmony",
    "Hatchling",
    "Hoofprint",
    "Hope",
    "Impostor",
    "Infection",
    "Ingenuity",
    "Invasion",
    "Invitation",
    "Javelin",
    "Knowledge",
    "Mining",
    "Muster",
    "Necrodermis",
    "Nest",
    "Omen",
    "Petal",
    "Phyresis",
    "Plague",
    "Polyp",
    "Pupa",
    "Rally",
    "Reprieve",
    "Rev",
    "Samurai",
    "Scream",
    "Shred",
    "Skewer",
    "Study",
    "Supply",
    "Theft",
    "Trap",
    "Unity",
    "Vitality",
    "Void",
    "Winch",
    "Age",
    "Fade",
];

/// The first counter-pool id of a [`super::Counter::Plain`]: the named kinds below
/// it are numbered one by one, and the keyword counters start at `0x80`.
pub const PLAIN_COUNTER_BASE: u8 = 32;

/// The counter-pool id of [`super::Counter::Plain`]`(i)`, `None` past the room
/// below the keyword counters (CR 122.1).
pub const fn plain_counter_id(i: u8) -> Option<u8> {
    if (i as usize) < PLAIN_COUNTERS.len() && i < 0x80 - PLAIN_COUNTER_BASE {
        Some(PLAIN_COUNTER_BASE + i)
    } else {
        None
    }
}

/// The keyword counters (CR 122.1b), named as the parser writes them without
/// the `Counter` suffix. Append only: a [`super::Counter::Keyword`] is an index into
/// this list.
pub const KEYWORD_COUNTERS: &[&str] = &[
    "Flying",
    "FirstStrike",
    "DoubleStrike",
    "Deathtouch",
    "Decayed",
    "Exalted",
    "Haste",
    "Hexproof",
    "Indestructible",
    "Lifelink",
    "Menace",
    "Reach",
    "Shadow",
    "Trample",
    "Vigilance",
];
