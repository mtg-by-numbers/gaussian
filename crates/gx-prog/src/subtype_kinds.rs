//! `gx-prog::subtype_kinds`: which card types each subtype name belongs
//! to (CR 205.3g to 205.3q).
//!
//! `subtypes.txt` lists the names of each rule, one line per kind; a test
//! parses the rules text and fails when the list drifts. A name on two
//! lists has both kinds. A layer-4 effect that sets card types (CR 205.1b)
//! or creature types (CR 205.3m) keeps the subtypes the object's types
//! still allow, by these bits.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

const LISTS: &str = include_str!("subtypes.txt");

/// How many creature types there are (CR 205.3m, 702.73a): the names of the `creature` line, the types
/// of cards that the rules text does not list yet with them.
pub const CREATURE_TYPES: u32 = listed(LISTS.as_bytes(), b"creature: ");

/// How many names the line of `lists` that starts with `kind` has, 0 without one.
const fn listed(mut lists: &[u8], mut kind: &[u8]) -> u32 {
    let whole = kind;
    // Whether the line at hand is the one of `kind`, so far.
    let mut on = true;
    let mut n = 0;
    while let [b, rest @ ..] = lists {
        lists = rest;
        if *b == b'\n' {
            if n != 0 {
                return n;
            }
            (kind, on) = (whole, true);
        } else if let [k, more @ ..] = kind {
            on = on && *k == *b;
            kind = more;
            if on && kind.is_empty() {
                n = 1;
            }
        } else if n != 0 && *b == b',' {
            n += 1;
        }
    }
    n
}

/// The 02-signature type bits the lists use, in `CardType` order
/// (a `gx-compile` test pins them to the IR's).
pub mod ty {
    /// Artifact.
    pub const ARTIFACT: u16 = 1 << 0;
    /// Battle.
    pub const BATTLE: u16 = 1 << 1;
    /// Creature.
    pub const CREATURE: u16 = 1 << 3;
    /// Dungeon.
    pub const DUNGEON: u16 = 1 << 4;
    /// Enchantment.
    pub const ENCHANTMENT: u16 = 1 << 5;
    /// Instant.
    pub const INSTANT: u16 = 1 << 6;
    /// Kindred.
    pub const KINDRED: u16 = 1 << 7;
    /// Land.
    pub const LAND: u16 = 1 << 8;
    /// Plane.
    pub const PLANE: u16 = 1 << 10;
    /// Planeswalker.
    pub const PLANESWALKER: u16 = 1 << 11;
    /// Sorcery.
    pub const SORCERY: u16 = 1 << 13;
}

fn bits(kind: &str) -> u16 {
    use ty::*;
    match kind {
        "artifact" => ARTIFACT,
        "enchantment" => ENCHANTMENT,
        "land" => LAND,
        "planeswalker" => PLANESWALKER,
        "spell" => INSTANT | SORCERY,
        "creature" => CREATURE | KINDRED,
        "plane" => PLANE,
        "dungeon" => DUNGEON,
        "battle" => BATTLE,
        _ => 0,
    }
}

/// The card types subtype `name` belongs to, as type bits (CR 205.3g to
/// 205.3q; 0 for a name no list has). A name on two lists has both kinds.
pub fn kind_of(name: &str) -> u16 {
    let mut m = 0;
    for line in LISTS.lines() {
        if let Some((kind, names)) = line.split_once(": ")
            && names.split(", ").any(|n| n == name)
        {
            m |= bits(kind);
        }
    }
    m
}

/// The names listed under `kind`.
pub fn names(kind: &str) -> impl Iterator<Item = &'static str> + '_ {
    LISTS
        .lines()
        .filter_map(|l| l.split_once(": "))
        .filter(move |(k, _)| *k == kind)
        .flat_map(|(_, v)| v.split(", "))
}

#[cfg(test)]
mod count_tests {
    use super::{CREATURE_TYPES, LISTS, listed, names};

    /// CR 205.3m: the number is the list's, name by name; each name is there once.
    #[test]
    fn the_number_of_creature_types_is_the_list_s() {
        assert_eq!(CREATURE_TYPES as usize, names("creature").count());
        for (i, a) in names("creature").enumerate() {
            assert!(names("creature").skip(i + 1).all(|b| a != b), "{a} twice");
        }
        for kind in ["artifact", "land", "plane", "battle"] {
            let mut head = [0; 16];
            head[..kind.len()].copy_from_slice(kind.as_bytes());
            head[kind.len()..kind.len() + 2].copy_from_slice(b": ");
            let n = listed(LISTS.as_bytes(), &head[..kind.len() + 2]);
            assert_eq!(n as usize, names(kind).count(), "{kind}");
        }
        assert_eq!(listed(LISTS.as_bytes(), b"none: "), 0);
    }
}
