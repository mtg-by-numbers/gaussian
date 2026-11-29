//! `gx-scenario::dsl::def`: the scenario card table, `def` header lines
//! (docs/hld/16-scenarios.md, Data: "Card table").
//!
//! A `def` gives an invented card name its characteristics: card types
//! and supertypes in 02-signature bit order, power and toughness, a stub
//! ability by its stub name (gx-view `repl_index::stub`, `trig_index::stub`)
//! and, for an instant or sorcery, a spell: its mana cost, its targets and
//! its effect as `gx-prog::op` assembly. The engine serves the table as its
//! `Program`, so `chars`, filters and `cast` read real characteristics.

use super::{Cur, Problem, err, is_mana};

/// Card types, in 02-signature bit order (docs/hld/layouts/02-signature.toml).
pub const TYPES: [&str; 15] = [
    "artifact",
    "battle",
    "conspiracy",
    "creature",
    "dungeon",
    "enchantment",
    "instant",
    "kindred",
    "land",
    "phenomenon",
    "plane",
    "planeswalker",
    "scheme",
    "sorcery",
    "vanguard",
];

/// Supertypes, in 02-signature bit order.
pub const SUPERTYPES: [&str; 5] = ["basic", "legendary", "ongoing", "snow", "world"];

/// What a spell's target may be (CR 115.1): `player`, `creature` (a
/// creature permanent) or `permanent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Player,
    Creature,
    Permanent,
}

/// One `def` line: an invented card's characteristics and abilities.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Def {
    pub name: String,
    /// Card type bits (02-signature order).
    pub types: u16,
    /// Supertype bits (02-signature order).
    pub supertypes: u8,
    /// Printed power and toughness, `P/T`.
    pub pt: Option<(i16, i16)>,
    /// A stub ability by its stub name: the card takes that stub's id.
    pub ability: Option<String>,
    /// The spell's mana cost, `{1}{R}`.
    pub cost: Option<String>,
    /// The spell's targets, in order.
    pub targets: Vec<TargetKind>,
    /// The spell's effect: `gx-prog::op` assembly, statements split by `;`.
    pub does: Option<String>,
}

fn pt(w: &str) -> Option<(i16, i16)> {
    let (p, t) = w.split_once('/')?;
    Some((p.parse().ok()?, t.parse().ok()?))
}

/// The rest of a `def` line after the keyword.
pub(super) fn def(c: &mut Cur<'_>) -> Result<Def, Problem> {
    let line = c.line;
    let mut d = Def {
        name: c.string("a card name")?,
        ..Def::default()
    };
    while !c.done() {
        let w = c.word("a def word")?;
        if let Some(i) = TYPES.iter().position(|t| *t == w) {
            d.types |= 1 << i;
        } else if let Some(i) = SUPERTYPES.iter().position(|t| *t == w) {
            d.supertypes |= 1 << i;
        } else if let Some(v) = pt(w) {
            d.pt = Some(v);
        } else {
            match w {
                "ability" => d.ability = Some(c.string("a stub ability name")?),
                "cost" => {
                    let m = c.word("a mana cost")?;
                    if !is_mana(m) {
                        return err(line, format!("bad mana cost {m:?}"));
                    }
                    d.cost = Some(m.to_string());
                }
                "target" => d
                    .targets
                    .push(match c.word("player, creature or permanent")? {
                        "player" => TargetKind::Player,
                        "creature" => TargetKind::Creature,
                        "permanent" => TargetKind::Permanent,
                        t => {
                            return err(
                                line,
                                format!("target {t:?}: player, creature or permanent"),
                            );
                        }
                    }),
                "does" => d.does = Some(c.string("op assembly")?),
                _ => return err(line, format!("unknown def word {w:?}")),
            }
        }
    }
    if d.types == 0 {
        return err(line, format!("def {:?} has no card type", d.name));
    }
    let spell = d.types & (1 << 6 | 1 << 13) != 0;
    if (d.does.is_some() || !d.targets.is_empty() || d.cost.is_some()) && !spell {
        return err(
            line,
            "cost, target and does belong to an instant or sorcery",
        );
    }
    if d.targets.len() > 4 {
        return err(line, "a def has at most 4 targets");
    }
    Ok(d)
}
