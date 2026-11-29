//! `gx-scenario::dsl::words`: the card-table words for activated-ability
//! costs and timing, ability targets, filters, subtypes and layer-4 subtype
//! statics (docs/hld/16-scenarios.md, "Card table": "Costs, targets of
//! abilities, filters and subtypes").
//!
//! A `target` or `where` after an `activated` or `triggered` word belongs
//! to that ability; before any, to the spell. A `filter "WORDS"` goes to
//! the constant pool of the same routine. Parsing is tooling: it allocates.

use super::def::{Def, TYPES, TargetKind, Where};
use super::{Cur, Problem, err};

/// Which routine the last `activated` or `triggered` word opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Owner {
    /// The spell (no ability word yet).
    #[default]
    Spell,
    /// Activated ability `i`.
    Activated(usize),
    /// Triggered ability `i`.
    Triggered(usize),
}

/// The targets, `where` words and filters of one ability (CR 115.1c,
/// 115.1d).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Aim {
    pub targets: Vec<TargetKind>,
    /// `where` words, each for the target before it (index, word).
    pub wheres: Vec<(u8, Where)>,
    /// `filter "WORDS"`: filters for the routine's constant pool, in order.
    pub filters: Vec<FilterWords>,
}

/// One filter in words: card types (any listed type is required, all of
/// them) and `where` words (02 "Filter form").
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FilterWords {
    /// Card type bits (02-signature order), all required.
    pub types: u16,
    pub wheres: Vec<Where>,
}

/// One cost part past mana and `{T}` (CR 118.3, 602.2b): `gx_prog::spell::Leg`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegWord {
    /// `cost sacrifice this` (CR 701.21a).
    SacrificeThis,
    /// `cost sacrifice N "FILTER"`: N permanents its controller controls.
    Sacrifice(u16, FilterWords),
    /// `cost discard N ["FILTER"]` (CR 701.9a).
    Discard(u16, FilterWords),
    /// `cost pay life N` (CR 119.4).
    Life(u16),
}

/// What a `static` word changes: a layer-4 subtype (CR 613.1d, 205.3),
/// power and toughness in layer 7c (`pump`, CR 613.4c) or a keyword in
/// layer 6 (`grant`, CR 613.1f; its bit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubOp {
    Add,
    Remove,
    Set,
    Pump(i16, i16),
    Grant(u64),
}

/// Whom a `static` affects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// `self`: its source.
    This,
    /// `creatures`: every creature.
    Creatures,
    /// `your-creatures`: creatures its controller controls.
    YourCreatures,
    /// `other-creatures`: every creature but its source.
    OtherCreatures,
    /// `attached`: the object its source is attached to (CR 301.5c, 303.4e).
    Attached,
    /// `others-yours`: its controller's creatures but its source.
    OthersYours,
    /// `opponents`: creatures an opponent controls.
    Opponents,
}

/// `static add-subtype|remove-subtype|set-subtype NAME SCOPE`: a static
/// ability with one layer-4 part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubStatic {
    pub op: SubOp,
    pub name: String,
    pub scope: Scope,
}

/// Whom an `effect` affects (w7-effect; CR 611.2c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectScope {
    /// `target`: the spell's first target.
    Target,
    /// `each-yours`: the permanents of its filter its controller controls,
    /// fixed as it resolves.
    EachYours,
    /// `each`: every permanent of its filter, fixed as it resolves.
    Each,
}

/// One `effect` word: a change until end of turn (CR 611.2a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubEffect {
    /// `pump` or `grant` (as `static`'s).
    pub op: SubOp,
    /// `control`: its controller controls the object (CR 613.1b).
    pub control: bool,
    /// Whom.
    pub scope: EffectScope,
}

/// `effect pump +P/+T|grant KEYWORD|control SCOPE eot`.
fn sub_effect(c: &mut Cur<'_>) -> Result<SubEffect, Problem> {
    let line = c.line;
    let (op, control) = match c.word("pump, grant or control")? {
        "pump" => (pump(line, c.word("+P/+T")?)?, false),
        "grant" => {
            let k = c.word("a keyword name (first-strike)")?;
            let Some(bit) = super::def::keyword(k) else {
                return err(line, format!("effect grant {k:?}"));
            };
            (SubOp::Grant(bit), false)
        }
        "control" => (SubOp::Pump(0, 0), true),
        w => return err(line, format!("effect {w:?}")),
    };
    let scope = match c.word("an effect scope (target, each-yours, each)")? {
        "target" => EffectScope::Target,
        "each-yours" => EffectScope::EachYours,
        "each" => EffectScope::Each,
        w => return err(line, format!("effect scope {w:?}")),
    };
    if c.word("a duration (eot)")? != "eot" {
        return err(line, "an effect lasts until end of turn: eot");
    }
    Ok(SubEffect { op, control, scope })
}

/// A target word: `player`, `creature`, `permanent`, `any` (a player, or a
/// creature, planeswalker or battle, CR 115.4) or `player-or-planeswalker`.
pub(super) fn target_kind(line: u32, w: &str) -> Result<TargetKind, Problem> {
    Ok(match w {
        "player" => TargetKind::Player,
        "creature" => TargetKind::Creature,
        "permanent" => TargetKind::Permanent,
        "any" => TargetKind::Any,
        "player-or-planeswalker" => TargetKind::PlayerOrPlaneswalker,
        "spell" => TargetKind::Spell,
        t => {
            return err(
                line,
                format!(
                    "target {t:?}: player, creature, permanent, any, player-or-planeswalker or spell"
                ),
            );
        }
    })
}

/// One `where` word, from `c` (`subtype` takes the next word as its name).
pub(super) fn where_word(c: &mut Cur<'_>) -> Result<Where, Problem> {
    let line = c.line;
    let w = c.word("a where word")?;
    where_of(line, w, || c.word("a subtype name").map(str::to_string))
}

fn where_of(
    line: u32,
    w: &str,
    mut next: impl FnMut() -> Result<String, Problem>,
) -> Result<Where, Problem> {
    let at = w
        .strip_prefix("power<=")
        .and_then(|n| n.parse().ok())
        .map(Where::PowerAtMost);
    Ok(match (w, at) {
        ("you-control", _) => Where::YouControl,
        ("opponent-controls", _) => Where::OpponentControls,
        ("you-own", _) => Where::YouOwn,
        ("another", _) => Where::Another,
        ("subtype", _) => Where::Subtype(next()?),
        ("not-subtype", _) => Where::NotSubtype(next()?),
        (_, Some(x)) => x,
        _ => return err(line, format!("where {w:?}")),
    })
}

/// A quoted filter: card type words and `where` words, split on spaces.
pub(super) fn filter_words(line: u32, s: &str) -> Result<FilterWords, Problem> {
    let mut f = FilterWords::default();
    let mut it = s.split_whitespace();
    while let Some(w) = it.next() {
        if let Some(i) = TYPES.iter().position(|t| *t == w) {
            f.types |= 1 << i;
            continue;
        }
        let x = where_of(line, w, || {
            it.next().map(str::to_string).ok_or_else(|| Problem {
                line,
                msg: format!("filter {s:?}: {w} needs a name"),
            })
        })?;
        f.wheres.push(x);
    }
    Ok(f)
}

fn count(c: &mut Cur<'_>, what: &str) -> Result<u16, Problem> {
    let line = c.line;
    u16::try_from(c.uint(what)?)
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| Problem {
            line,
            msg: format!("{what}: 1 to 65535"),
        })
}

/// `cost sacrifice this | sacrifice N "F" | discard N ["F"] | pay life N`.
fn leg(c: &mut Cur<'_>) -> Result<LegWord, Problem> {
    let line = c.line;
    Ok(match c.word("sacrifice, discard or pay")? {
        "sacrifice" if c.peek_word() == Some("this") => {
            c.i += 1;
            LegWord::SacrificeThis
        }
        "sacrifice" => {
            let n = count(c, "a sacrifice count")?;
            LegWord::Sacrifice(n, filter_words(line, &c.string("a filter")?)?)
        }
        "discard" => {
            let n = count(c, "a discard count")?;
            let f = match c.toks.get(c.i) {
                Some(super::Tok::Str(_)) => filter_words(line, &c.string("a filter")?)?,
                _ => FilterWords::default(),
            };
            LegWord::Discard(n, f)
        }
        "pay" => {
            if c.word("life")? != "life" {
                return err(line, "cost pay life N");
            }
            let n = u16::try_from(c.uint("life to pay")?).map_err(|_| Problem {
                line,
                msg: "cost pay life: 0 to 65535".into(),
            })?;
            LegWord::Life(n)
        }
        w => return err(line, format!("cost {w:?}: sacrifice, discard or pay life")),
    })
}

/// `+P/+T` (either sign) as a power and toughness change.
fn pump(line: u32, w: &str) -> Result<SubOp, Problem> {
    let n = |x: &str| x.parse::<i16>().ok();
    match w.split_once('/').map(|(p, t)| (n(p), n(t))) {
        Some((Some(p), Some(t))) => Ok(SubOp::Pump(p, t)),
        _ => err(line, format!("static pump {w:?}: +P/+T")),
    }
}

fn sub_static(c: &mut Cur<'_>) -> Result<SubStatic, Problem> {
    let line = c.line;
    let (op, name) = match c.word("add-subtype, remove-subtype, set-subtype, pump or grant")? {
        "add-subtype" => (SubOp::Add, c.word("a subtype name")?.to_string()),
        "remove-subtype" => (SubOp::Remove, c.word("a subtype name")?.to_string()),
        "set-subtype" => (SubOp::Set, c.word("a subtype name")?.to_string()),
        "pump" => (pump(line, c.word("+P/+T")?)?, String::new()),
        "grant" => {
            let k = c.word("a keyword name (first-strike)")?;
            let Some(bit) = super::def::keyword(k) else {
                return err(line, format!("static grant {k:?}"));
            };
            (SubOp::Grant(bit), k.to_string())
        }
        w => return err(line, format!("static {w:?}")),
    };
    let scope =
        match c.word("a static scope (this, attached, yours, others-yours, opponents, all)")? {
            "self" | "this" => Scope::This,
            "creatures" | "all" => Scope::Creatures,
            "your-creatures" | "yours" => Scope::YourCreatures,
            "other-creatures" => Scope::OtherCreatures,
            "attached" => Scope::Attached,
            "others-yours" => Scope::OthersYours,
            "opponents" => Scope::Opponents,
            w => return err(line, format!("static scope {w:?}")),
        };
    Ok(SubStatic { op, name, scope })
}

/// The ability the last ability word opened, if any.
fn aim(d: &mut Def) -> Option<&mut Aim> {
    match d.last {
        Owner::Spell => None,
        Owner::Activated(i) => d.activated.get_mut(i).map(|a| &mut a.aim),
        Owner::Triggered(i) => d.triggered.get_mut(i).map(|t| &mut t.aim),
    }
}

/// The words of this module; `Ok(false)` for a word it does not own.
pub(super) fn word(c: &mut Cur<'_>, d: &mut Def, w: &str) -> Result<bool, Problem> {
    let line = c.line;
    match w {
        "subtype" => d.subtypes.push(c.word("a subtype name")?.to_string()),
        "static" => d.statics.push(sub_static(c)?),
        "token" => d.token = Some(super::tokens::word(c)?),
        "effect" => d.effects.push(sub_effect(c)?),
        "as-sorcery" => match d.last {
            Owner::Activated(i) => {
                if let Some(a) = d.activated.get_mut(i) {
                    a.sorcery = true;
                }
            }
            _ => return err(line, "as-sorcery follows an activated ability"),
        },
        "cost" if matches!(c.peek_word(), Some("sacrifice" | "discard" | "pay")) => {
            let l = leg(c)?;
            match d.last {
                Owner::Activated(i) => {
                    if let Some(a) = d.activated.get_mut(i) {
                        a.costs.push(l);
                    }
                }
                _ => return err(line, "a cost part follows an activated ability"),
            }
        }
        "filter" => {
            let f = filter_words(line, &c.string("filter words")?)?;
            match aim(d) {
                Some(a) => a.filters.push(f),
                None => d.filters.push(f),
            }
        }
        "target" if d.last != Owner::Spell => {
            let k = target_kind(line, c.word("a target kind")?)?;
            if let Some(a) = aim(d) {
                a.targets.push(k);
            }
        }
        "where" if d.last != Owner::Spell => {
            let x = where_word(c)?;
            let Some(a) = aim(d) else { return Ok(true) };
            let Some(i) = a.targets.len().checked_sub(1) else {
                return err(line, "where follows a target");
            };
            a.wheres.push((i as u8, x));
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// Checks after the whole line: at most four subtypes and four targets per
/// ability (02 "Subtypes in faces and filters").
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    if d.subtypes.len() > gx_prog::filter::SUBTYPE_CELLS {
        return err(line, "a def has at most 4 subtypes");
    }
    let many = d.activated.iter().any(|a| a.aim.targets.len() > 4)
        || d.triggered.iter().any(|t| t.aim.targets.len() > 4);
    if many {
        return err(line, "an ability has at most 4 targets");
    }
    if d.statics.len() + usize::from(d.control) > 8 {
        return err(
            line,
            "a def has at most 8 statics, control-enchanted included",
        );
    }
    Ok(())
}
