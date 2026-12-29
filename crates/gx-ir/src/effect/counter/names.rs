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
    // #7309
    "Ice",
    "Corpse",
    "Tide",
    "Blaze",
    "Fungus",
    "Healing",
    "Memory",
    "Flood",
    "Blood",
    "Delay",
    "Egg",
    "Point",
    "Velocity",
    "Awakening",
    "Bloodline",
    "Book",
    "Carrion",
    "Cell",
    "Conqueror",
    "Credit",
    "Croak",
    "Crystal",
    "Dread",
    "Ember",
    "Filibuster",
    "Fury",
    "Hatching",
    "Hourglass",
    "Isolation",
    "Landmark",
    "Loot",
    "Matrix",
    "Mine",
    "Night",
    "Palliation",
    "Petrification",
    "Phylactery",
    "Plot",
    "Possession",
    "Prey",
    "Promotion",
    "Rejection",
    "Ribbon",
    "Ritual",
    "Rope",
    "Rust",
    "Saurian",
    "Shell",
    "Sleep",
    "Slumber",
    "Soot",
    "Spite",
    "Story",
    "Strife",
    "Takeover",
    "Tower",
    "Training",
    "Treasure",
    "Valor",
    // fam-counters
    "Plan",
    "Hour",
    "Silver",
    "Film",
    "Chorus",
    "Component",
    "Eon",
    "Currency",
    "Mannequin",
    "Luck",
];

/// The first counter-pool id of a [`super::Counter::Plain`]: the named kinds below
/// it are numbered one by one, and the power/toughness counters start at `0x70`.
pub const PLAIN_COUNTER_BASE: u8 = 32;
/// The first [`super::Counter::Plain`] whose id lies above the keyword counters.
const PLAIN_ABOVE: u8 = 0x70 - PLAIN_COUNTER_BASE;
/// The first counter-pool id above the keyword counters
/// (`gx-state::event::counter::KEYWORD_TO`).
pub const PLAIN_COUNTER_HIGH: u8 = 0xB0;

/// The counter-pool id of [`super::Counter::Plain`]`(i)` (CR 122.1): from
/// [`PLAIN_COUNTER_BASE`] up to the power/toughness counters, then from
/// [`PLAIN_COUNTER_HIGH`] up; `None` past the list, and never 0xFF, "any kind".
pub const fn plain_counter_id(i: u8) -> Option<u8> {
    if (i as usize) >= PLAIN_COUNTERS.len() {
        None
    } else if i < PLAIN_ABOVE {
        Some(PLAIN_COUNTER_BASE + i)
    } else {
        Some(PLAIN_COUNTER_HIGH + (i - PLAIN_ABOVE))
    }
}

/// The end of the ids above [`PLAIN_COUNTER_HIGH`]: from here an operand names a register and no
/// kind (`gx_prog::op::COUNTER_IN`).
pub const PLAIN_COUNTER_END: u8 = 0xF0;

// A longer list has to step over the registers (and 0xFF, "any kind").
const _: () = assert!(
    PLAIN_COUNTERS.len()
        <= PLAIN_ABOVE as usize + (PLAIN_COUNTER_END - PLAIN_COUNTER_HIGH) as usize
);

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
