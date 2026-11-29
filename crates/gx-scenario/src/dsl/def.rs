//! `gx-scenario::dsl::def`: the scenario card table, `def` header lines
//! (docs/hld/16-scenarios.md, Data: "Card table").
//!
//! A `def` gives an invented card name its characteristics: card types
//! and supertypes in 02-signature bit order, power and toughness, a stub
//! ability by its stub name (gx-view `repl_index::stub`, `trig_index::stub`)
//! and, for an instant or sorcery, a spell: its mana cost, its targets and
//! its effect as `gx-prog::op` assembly. The engine serves the table as its
//! `Program`, so `chars`, filters and `cast` read real characteristics.

use super::words::{self, Aim, FilterWords, LegWord, Owner, SubStatic};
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
    /// Its activated abilities in printed order (CR 602.1).
    pub activated: Vec<Activated>,
    /// Printed keyword bits (02 "Keyword bits"): `keywords K...`.
    pub keywords: u64,
    /// `aura` or `equipment`: the face's attachment kind (gx-view
    /// `ce::part::attach`, CR 303.4, 301.5); 0 for none.
    pub attach: u8,
    /// `colour C...`: its colours, W U B R G bits (CR 105.1).
    pub colours: u8,
    /// `protection C...`: protection from those colours (CR 702.16a).
    pub protection: u8,
    /// `equip MANA`: an equip ability for that cost (CR 702.6a).
    pub equip: Option<String>,
    /// Its triggered abilities in printed order (CR 603.1).
    pub triggered: Vec<Triggered>,
    /// Its other faces, by the names of other defs, in face order from 1:
    /// `back "N"` (a double-faced card's back, an Adventurer's inset) or
    /// `half "N"` twice (a split card's halves; 11 "Choosing a face").
    pub faces: Vec<String>,
    /// Its layout word (`layout modal`): normal when absent.
    pub layout: Option<String>,
    /// `control-enchanted`: an Aura's static, "you control enchanted
    /// permanent" (layer 2, CR 613.1b, 303.4e).
    pub control: bool,
    /// `subtype NAME`: its subtypes, at most four (CR 205.3a).
    pub subtypes: Vec<String>,
    /// `static ...`: layer-4 subtype statics (CR 613.1d).
    pub statics: Vec<SubStatic>,
    /// `effect ...`: one continuous effect its spell makes (CR 611.2).
    pub effects: Vec<words::SubEffect>,
    /// `filter "WORDS"` before any ability word: the spell's pool.
    pub filters: Vec<FilterWords>,
    /// The routine the last ability word opened.
    pub last: Owner,
    /// `token N|x "NAME"`: the spell creates tokens of that def (CR 701.7a).
    pub token: Option<super::TokenWords>,
    /// `mana-choice C...`: `{T}`: add one mana of any one of those colours,
    /// one mana ability per colour in W U B R G order (CR 106.1, 605.1a).
    pub mana_choice: u8,
    /// `landwalk TYPE`: landwalk for that basic land type (CR 702.14a),
    /// Plains, Island, Swamp, Mountain, Forest at bits 0 to 4.
    pub landwalk: u8,
}

/// The colour bits of `W U B R G` words (02-signature order), at least one.
fn colour_words(c: &mut Cur<'_>, what: &str) -> Result<u8, Problem> {
    let mut bits = 0u8;
    while let Some(i) = c
        .peek_word()
        .and_then(|w| ["W", "U", "B", "R", "G"].iter().position(|k| *k == w))
    {
        c.i += 1;
        bits |= 1 << i;
    }
    if bits == 0 {
        return err(c.line, format!("{what}: at least one of W U B R G"));
    }
    Ok(bits)
}

/// One `triggered EVENT [this|another] "ASM"` ability (CR 603.1): a
/// program row as the compiler writes one (`gx_prog::spell::Trigger`).
/// EVENT is `enters`, `dies`, `upkeep`, `end`, `gain-life` or `draw`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Triggered {
    /// The event word.
    pub on: String,
    /// The object relation: 0 any, 1 `this`, 2 `another` (`spell::this`).
    pub this: u8,
    /// The effect, statements split by `;`.
    pub does: String,
    /// Its targets, `where` words and filters (CR 115.1d).
    pub aim: Aim,
}

/// The event words of `triggered`.
pub const TRIGGER_EVENTS: [&str; 7] = [
    "enters",
    "dies",
    "upkeep",
    "end",
    "gain-life",
    "draw",
    "cast",
];

/// The layout words of `layout W` (gx-view `ce::part::layout`).
pub const LAYOUTS: [(&str, u8); 4] = [
    ("split", 1),
    ("transforming", 3),
    ("modal", 4),
    ("adventure", 6),
];

/// A keyword's mask by its scenario word: 02-signature's `[[keyword]]`
/// name with `_` written `-` (`first-strike`).
pub fn keyword(w: &str) -> Option<u64> {
    use gx_view::chars::kw;
    let i = kw::NAMES.iter().position(|n| n.replace('_', "-") == w)?;
    1u64.checked_shl(u32::try_from(i).ok()?)
}

/// One `activated COST "ASM" [adds MANA]...` ability (CR 602.1): its mana
/// cost, `{T}` (CR 107.5), its effect in `gx-prog::op` assembly and the
/// mana words its `ADD_MANA` ops read as constants `k0`, `k1`, ... in order.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Activated {
    /// The mana part of the cost, `{T}` removed (`""` for none).
    pub cost: String,
    /// `{T}` is part of the cost.
    pub tap: bool,
    /// The effect, statements split by `;`.
    pub does: String,
    /// The constant pool: one mana word per `adds` (`{R}`, `{G}{G}`).
    pub adds: Vec<String>,
    /// Cost parts past mana and `{T}` (CR 602.2b): `cost ...` words.
    pub costs: Vec<LegWord>,
    /// `as-sorcery`: activate only as a sorcery (CR 602.5d).
    pub sorcery: bool,
    /// Its targets, `where` words and filters (CR 115.1c).
    pub aim: Aim,
}

/// An activation cost word: mana symbols and `{T}`, in any order.
fn activation_cost(line: u32, w: &str) -> Result<(String, bool), Problem> {
    let tap = w.contains("{T}");
    let rest = w.replace("{T}", "");
    if !rest.is_empty() && !is_mana(&rest) {
        return err(line, format!("bad activation cost {w:?}"));
    }
    Ok((rest, tap))
}

/// The rest of a `triggered EVENT [this|another] "ASM"` word.
fn triggered(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let on = c.word("a trigger event")?;
    if !TRIGGER_EVENTS.contains(&on) {
        return err(line, format!("triggered {on:?}: one of {TRIGGER_EVENTS:?}"));
    }
    let this = match c.peek_word() {
        Some("this") => 1,
        Some("another") => 2,
        _ => 0,
    };
    c.i += usize::from(this > 0);
    let does = c.string("op assembly")?;
    d.triggered.push(Triggered {
        on: on.to_string(),
        this,
        does,
        aim: Aim::default(),
    });
    d.last = Owner::Triggered(d.triggered.len() - 1);
    Ok(())
}

/// The `def` words after `activated`, `adds`, `x`, `modes` and `divide`.
fn ability_word(c: &mut Cur<'_>, d: &mut Def, w: &str) -> Result<bool, Problem> {
    let line = c.line;
    match w {
        "activated" => {
            let (cost, tap) = activation_cost(line, c.word("an activation cost")?)?;
            let does = c.string("op assembly")?;
            d.activated.push(Activated {
                cost,
                tap,
                does,
                ..Activated::default()
            });
            d.last = Owner::Activated(d.activated.len() - 1);
        }
        "adds" => {
            let m = c.word("a mana word")?;
            if !is_mana(m) {
                return err(line, format!("bad mana word {m:?}"));
            }
            let Some(a) = d.activated.last_mut() else {
                return err(line, "adds follows an activated ability");
            };
            a.adds.push(m.to_string());
        }
        "triggered" => triggered(c, d)?,
        "x" => d.x = true,
        "aura" => d.attach = 1,
        "control-enchanted" => d.control = true,
        "equipment" => d.attach = 2,
        "colour" => d.colours |= colour_words(c, "colour")?,
        "mana-choice" => d.mana_choice |= colour_words(c, "mana-choice")?,
        "protection" => {
            d.protection |= colour_words(c, "protection")?;
            d.keywords |= keyword("protection").unwrap_or(0);
        }
        "equip" => {
            let m = c.word("an equip cost")?;
            if !is_mana(m) {
                return err(line, format!("bad equip cost {m:?}"));
            }
            d.equip = Some(m.to_string());
        }
        "landwalk" => {
            const BASICS: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
            let t = c.word("a basic land type")?;
            let Some(i) = BASICS.iter().position(|b| *b == t) else {
                return err(line, format!("landwalk {t:?}: a basic land type"));
            };
            d.landwalk |= 1 << i;
            d.keywords |= keyword("landwalk").unwrap_or(0);
        }
        "back" | "half" => d.faces.push(c.string("a def name")?),
        "layout" => {
            let w = c.word("a layout word")?;
            if !LAYOUTS.iter().any(|(n, _)| *n == w) {
                return err(
                    line,
                    format!("layout {w:?}: split, transforming, modal or adventure"),
                );
            }
            d.layout = Some(w.to_string());
        }
        "keywords" => {
            let mut any = false;
            while let Some(m) = c.peek_word().and_then(keyword) {
                c.i += 1;
                d.keywords |= m;
                any = true;
            }
            if !any {
                return err(line, "keywords: at least one keyword name (first-strike)");
            }
        }
        "modes" => {
            d.modes = u8::try_from(c.uint("a mode count")?)
                .ok()
                .filter(|&m| m >= 2)
                .ok_or_else(|| Problem {
                    line,
                    msg: "modes: 2 to 255".into(),
                })?;
        }
        "divide" => {
            d.divide = u16::try_from(c.uint("an amount to divide")?)
                .ok()
                .filter(|&n| n >= 1)
                .ok_or_else(|| Problem {
                    line,
                    msg: "divide: 1 to 65535".into(),
                })?;
        }
        _ => return Ok(false),
    }
    Ok(true)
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
        } else if words::word(c, &mut d, w)? {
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
                    .push(words::target_kind(line, c.word("a target kind")?)?),
                "where" => {
                    let i = d.targets.len().checked_sub(1).ok_or_else(|| Problem {
                        line,
                        msg: "where follows a target".into(),
                    })?;
                    let x = words::where_word(c)?;
                    d.wheres.push((i as u8, x));
                }
                "does" => d.does = Some(c.string("op assembly")?),
                _ if ability_word(c, &mut d, w)? => {}
                _ => return err(line, format!("unknown def word {w:?}")),
            }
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
    let spell = d.types & (1 << 6 | 1 << 13) != 0 || d.attach == 1 || permanent;
    if d.attach == 1 && d.types & (1 << 5) == 0 {
        return err(line, "an aura is an enchantment");
    }
    if (d.attach == 2 || d.equip.is_some()) && d.types & 1 == 0 {
        return err(line, "equipment and equip belong to an artifact");
    }
    if d.equip.is_some() && d.attach != 2 {
        return err(line, "equip belongs to equipment");
    }
    if d.control && d.attach != 1 {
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
