//! `gx-web::board::text`: the reference protocol's words: step and phase
//! names, a type line and a mana cost.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

/// The reference protocol's step names, in gaussian's step id order (the
/// same base turn order, CR 500.1).
pub const STEPS: [&str; 12] = [
    "untap",
    "upkeep",
    "draw",
    "main1",
    "begin-combat",
    "declare-attackers",
    "declare-blockers",
    "combat-damage",
    "end-combat",
    "main2",
    "end",
    "cleanup",
];

/// The step's name and its phase's name.
pub fn step_phase(step: i64) -> (&'static str, &'static str) {
    let name = usize::try_from(step)
        .ok()
        .and_then(|s| STEPS.get(s))
        .copied()
        .unwrap_or("");
    let phase = match step {
        0..=2 => "beginning",
        3 => "main1",
        4..=8 => "combat",
        9 => "main2",
        10 | 11 => "ending",
        _ => "",
    };
    (name, phase)
}

/// The creature type bit (02-signature order).
pub const CREATURE: i64 = 1 << 3;

/// A type line from type bits (02-signature order).
pub fn type_line(t: i64) -> String {
    const NAMES: [(i64, &str); 8] = [
        (1 << 8, "Land"),
        (1 << 3, "Creature"),
        (1, "Artifact"),
        (1 << 5, "Enchantment"),
        (1 << 11, "Planeswalker"),
        (1 << 6, "Instant"),
        (1 << 13, "Sorcery"),
        (1 << 1, "Battle"),
    ];
    let words: Vec<&str> = NAMES
        .iter()
        .filter(|(b, _)| t & b != 0)
        .map(|(_, n)| *n)
        .collect();
    words.join(" ")
}

/// A cost in the reference protocol's text form (`{2}{G}{G}`).
pub fn cost_text(cost: &[i64]) -> String {
    const SYM: [&str; 7] = ["W", "U", "B", "R", "G", "C", "S"];
    let mut s = String::new();
    let generic = cost.get(7).copied().unwrap_or(0);
    if generic > 0 || cost.iter().take(7).all(|&n| n == 0) && !cost.is_empty() {
        s.push_str(&format!("{{{generic}}}"));
    }
    for (n, sym) in cost.iter().zip(SYM) {
        for _ in 0..*n {
            s.push_str(&format!("{{{sym}}}"));
        }
    }
    s
}
