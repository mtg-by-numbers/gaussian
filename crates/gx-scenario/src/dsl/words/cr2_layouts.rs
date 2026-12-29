//! `gx-scenario::dsl::words::cr2_layouts`: the `layouts` lane's card-table words
//! (CR 717.1, 717.2a).
//!
//! - `level N`: Class level (`1..=4`) for every ability word that follows on the
//!   line (default 1).
//! - `level-up {COST}`: sorcery-speed Class level bar raising the permanent from
//!   `N - 1` to `N` (`N >= 2`, one per level).
//!
//! - `morph {COST}`: the turn-up cost; the card may be cast face down for {3}
//!   (CR 708.4, 702.37b).
//!
//! `Def::cr2_layouts` ([`Cr2LayoutsWords`]) holds what they fill; the engine
//! reads it in `run::engine::program::cr2_layouts`.

use super::{Def, Problem, Word};
use crate::dsl::{Cur, err, is_mana};

/// One `level N` mark on a `def` line: every ability word parsed at or after
/// these counts belongs to level `level` (CR 717.2a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LevelMark {
    pub level: u8,
    pub statics: usize,
    pub activated: usize,
    pub triggered: usize,
    pub replacements: usize,
}

/// One `level-up {COST}` bar on a Class def (CR 717.2a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LevelBar {
    pub level: u8,
    pub cost: String,
}

/// What the `layouts` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2LayoutsWords {
    /// Current level while parsing the `def` line (0 before any `level` word; default 1).
    pub cur_level: u8,
    /// `level N` marks in order of appearance on the `def` line.
    pub marks: Vec<LevelMark>,
    /// `level-up {COST}` bars in order of appearance (one per level, `level >= 2`).
    pub bars: Vec<LevelBar>,
    /// `morph {COST}`, `megamorph {COST}` or `disguise {COST}`: the turn-up cost,
    /// which also gives the card a face-down cast.
    pub morph: Option<String>,
    /// Whether `morph` was written as `megamorph` (CR 702.37b).
    pub megamorph: bool,
    /// Whether `morph` was written as `disguise` (CR 702.168a, 702.168b).
    pub disguise: bool,
    /// `choose-name`: the spell asks its controller to choose a card name and
    /// gains life equal to the chosen name id (CR 201.4, 709.4a).
    pub choose_name: bool,
}

impl Cr2LayoutsWords {
    /// Minimum Class level of `d.statics.list[idx]` (default 1).
    pub fn static_level(&self, idx: usize) -> u8 {
        self.marks
            .iter()
            .rev()
            .find(|m| idx >= m.statics)
            .map_or(1, |m| m.level)
    }

    /// Minimum Class level of `d.activated[idx]` (default 1).
    pub fn activated_level(&self, idx: usize) -> u8 {
        self.marks
            .iter()
            .rev()
            .find(|m| idx >= m.activated)
            .map_or(1, |m| m.level)
    }

    /// Minimum Class level of `d.triggered[idx]` (default 1).
    pub fn triggered_level(&self, idx: usize) -> u8 {
        self.marks
            .iter()
            .rev()
            .find(|m| idx >= m.triggered)
            .map_or(1, |m| m.level)
    }

    /// Minimum Class level of `d.repl.defs[idx]` (default 1).
    pub fn replacement_level(&self, idx: usize) -> u8 {
        self.marks
            .iter()
            .rev()
            .find(|m| idx >= m.replacements)
            .map_or(1, |m| m.level)
    }
}

fn level(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = c.uint("a class level")?;
    let lvl = u8::try_from(n)
        .ok()
        .filter(|&v| (1..=4).contains(&v))
        .ok_or_else(|| Problem {
            line,
            msg: format!("level {n}: 1 to 4"),
        })?;
    d.cr2_layouts.cur_level = lvl;
    d.cr2_layouts.marks.push(LevelMark {
        level: lvl,
        statics: d.statics.list.len(),
        activated: d.activated.len(),
        triggered: d.triggered.len(),
        replacements: d.repl.defs.len(),
    });
    Ok(())
}

fn level_up(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let cost = c.word("a level-up mana cost")?;
    if !is_mana(cost) {
        return err(line, format!("bad level-up cost {cost:?}"));
    }
    let lvl = d.cr2_layouts.cur_level;
    if lvl < 2 {
        return err(line, "level-up requires level 2 or higher");
    }
    if d.cr2_layouts.bars.iter().any(|b| b.level == lvl) {
        return err(line, format!("duplicate level-up for level {lvl}"));
    }
    d.cr2_layouts.bars.push(LevelBar {
        level: lvl,
        cost: cost.to_string(),
    });
    Ok(())
}

fn morph(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let cost = c.word("a morph cost")?;
    if !is_mana(cost) {
        return err(line, format!("bad morph cost {cost:?}"));
    }
    if d.cr2_layouts.morph.replace(cost.to_string()).is_some() {
        return err(line, "a second morph");
    }
    Ok(())
}

fn megamorph(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    morph(c, d)?;
    d.cr2_layouts.megamorph = true;
    Ok(())
}

fn disguise(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    morph(c, d)?;
    d.cr2_layouts.disguise = true;
    Ok(())
}

fn choose_name(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    if d.cr2_layouts.choose_name {
        return err(c.line, "a second choose-name");
    }
    d.cr2_layouts.choose_name = true;
    Ok(())
}

/// The `layouts` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "level",
        parse: level,
        help: "level N: Class level (1 to 4) for abilities that follow on the line (CR 717.2a)",
    },
    Word {
        name: "level-up",
        parse: level_up,
        help: "level-up COST: sorcery-speed Class level bar raising the permanent to the current level (CR 717.2a)",
    },
    Word {
        name: "morph",
        parse: morph,
        help: "morph COST: the turn-up cost; the card may be cast face down for {3} (CR 708.4)",
    },
    Word {
        name: "megamorph",
        parse: megamorph,
        help: "megamorph COST: morph plus a +1/+1 counter as it turns face up (CR 702.37b)",
    },
    Word {
        name: "disguise",
        parse: disguise,
        help: "disguise COST: cast face down as a 2/2 with ward {2}, turn up for COST (CR 702.168a, 702.168b)",
    },
    Word {
        name: "choose-name",
        parse: choose_name,
        help: "choose-name: the spell asks its controller to choose a card name and gains life equal to the chosen name id (CR 201.4, 709.4a)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `layouts` lane adds; the
/// engine maps each in `run::engine::program::cr2_layouts::TRIGGERS`.
pub const TRIGGERS: &[&str] = &["transforms", "unlocks", "fully-unlocks"];

/// The `layouts` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    let has_class = !d.cr2_layouts.marks.is_empty() || !d.cr2_layouts.bars.is_empty();
    if has_class && d.faces.layout.as_deref() != Some("class") {
        return err(line, "level and level-up require layout class");
    }
    if d.cr2_layouts.choose_name && d.does.is_some() {
        return err(line, "choose-name cannot be combined with does");
    }
    Ok(())
}
