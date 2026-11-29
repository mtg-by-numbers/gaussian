//! `gx-scenario::dsl::def`: the scenario card table, `def` header lines
//! (docs/hld/16-scenarios.md, Data: "Card table").
//!
//! A `def` gives an invented card name its characteristics: card types
//! and supertypes in 02-signature bit order, power and toughness, a stub
//! ability by its stub name (gx-view `repl_index::stub`, `trig_index::stub`)
//! and, for an instant or sorcery, a spell: its mana cost, its targets and
//! its effect as `gx-prog::op` assembly. The engine serves the table as its
//! `Program`, so `chars`, filters and `cast` read real characteristics.

pub use super::words::ability::{Activated, Owner, Triggered};
pub use super::words::faces::LAYOUTS;
use super::words::{self, ability::FilterWords};
use super::words::{attach::AttachWords, effects::EffectWords, face::FaceWords};
use super::words::{faces::FaceNames, mana::ManaWords, statics::StaticWords};
use super::{Cur, Problem, err};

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

/// What a target may be (CR 115.1): `player`, `creature` (a creature
/// permanent), `permanent`, `any` (CR 115.4) or `player-or-planeswalker`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Player,
    Creature,
    Permanent,
    /// A spell or ability on the stack (CR 115.1a).
    Spell,
    /// A player, or a creature, planeswalker or battle permanent (CR 115.4).
    Any,
    /// A player or a planeswalker permanent.
    PlayerOrPlaneswalker,
}

/// One word of a target's `where` filter (02 "Filter form"): a context
/// patch or a residual atom of the target's compiled filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    /// "You control" (CR 109.5): the clause's `CTRL_EQ` patch.
    YouControl,
    /// "An opponent controls": the `CTRL_NE` patch.
    OpponentControls,
    /// "With power N or less": a residual atom (`power<=N`).
    PowerAtMost(i16),
    /// "You own" (CR 108.3): the `OWNER_EQ` patch.
    YouOwn,
    /// "Another": not the ability's source (the `SOURCE` atom, `NE`).
    Another,
    /// Has that subtype (CR 205.3): the `SUBTYPE` atom, `EQ`.
    Subtype(String),
    /// Lacks that subtype: the `SUBTYPE` atom, `NE`.
    NotSubtype(String),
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
    // The spell's words (`words::spell`).
    /// A stub ability by its stub name: the card takes that stub's id.
    pub ability: Option<String>,
    /// The spell's mana cost, `{1}{R}`.
    pub cost: Option<String>,
    /// The spell's targets, in order.
    pub targets: Vec<TargetKind>,
    /// `where` words, each for the target before it (index, word).
    pub wheres: Vec<(u8, Where)>,
    /// The spell's effect: `gx-prog::op` assembly, statements split by `;`.
    pub does: Option<String>,
    /// The spell's cost has `{X}`, announced at 601.2b (CR 107.3).
    pub x: bool,
    /// The spell's mode count, one chosen at 601.2b (CR 700.2); 0: not modal.
    pub modes: u8,
    /// The amount the spell divides among its targets at 601.2d; 0: none.
    pub divide: u16,
    // Abilities (`words::ability`).
    /// Its activated abilities in printed order (CR 602.1).
    pub activated: Vec<Activated>,
    /// Its triggered abilities in printed order (CR 603.1).
    pub triggered: Vec<Triggered>,
    /// `filter "WORDS"` before any ability word: the spell's pool.
    pub filters: Vec<FilterWords>,
    /// The routine the last ability word opened.
    pub last: Owner,
    // One struct per family of words (`words::<family>`).
    /// `keywords`, `colour`, `protection`, `landwalk`.
    pub face: FaceWords,
    /// `aura`, `equipment`, `equip`, `control-enchanted`.
    pub attach: AttachWords,
    /// `back`, `half`, `layout`.
    pub faces: FaceNames,
    /// `subtype`, `static`.
    pub statics: StaticWords,
    /// `effect`.
    pub effects: EffectWords,
    /// `token N|x "NAME"`: the spell creates tokens of that def (CR 701.7a).
    pub token: Option<super::TokenWords>,
    /// `mana-choice`.
    pub mana: ManaWords,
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
        } else if let Some(word) = words::find(w) {
            (word.parse)(c, &mut d)?;
        } else {
            return err(line, format!("unknown def word {w:?}"));
        }
    }
    if d.types == 0 {
        return err(line, format!("def {:?} has no card type", d.name));
    }
    // An Aura spell has a cost and its enchant target (CR 303.4a).
    // A permanent card with a `cost` and nothing else spell-like is a
    // permanent spell (CR 608.3).
    let permanent = d.cost.is_some()
        && d.does.is_none()
        && d.targets.is_empty()
        && !d.x
        && d.modes == 0
        && d.divide == 0;
    let spell = d.types & (1 << 6 | 1 << 13) != 0 || d.attach.kind == 1 || permanent;
    if d.attach.kind == 1 && d.types & (1 << 5) == 0 {
        return err(line, "an aura is an enchantment");
    }
    if (d.attach.kind == 2 || d.attach.equip.is_some()) && d.types & 1 == 0 {
        return err(line, "equipment and equip belong to an artifact");
    }
    if d.attach.equip.is_some() && d.attach.kind != 2 {
        return err(line, "equip belongs to equipment");
    }
    if d.attach.control && d.attach.kind != 1 {
        return err(line, "control-enchanted belongs to an aura");
    }
    // A cost alone makes any card a spell: a permanent spell (CR 110.4)
    // resolves onto the battlefield with no effect of its own.
    let spellish = d.does.is_some() || !d.targets.is_empty();
    if (spellish || d.x || d.modes > 0 || d.divide > 0) && !spell {
        return err(
            line,
            "target, does, x, modes and divide belong to an instant, sorcery or aura",
        );
    }
    if d.divide > 0 && (d.targets.is_empty() || usize::from(d.divide) < d.targets.len()) {
        return err(line, "divide needs a target and at least one per target");
    }
    if d.targets.len() > 4 {
        return err(line, "a def has at most 4 targets");
    }
    words::check(line, &d)?;
    Ok(d)
}
