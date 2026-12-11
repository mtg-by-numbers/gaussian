//! `gx-scenario::dsl::words::cr2_layers`: the `layers` lane's card-table words:
//! one layer part each (CR 613.1d to 613.4d), as a static of the card or, with
//! `eot`, as an effect its spell makes until end of turn (CR 611.2).
//!
//! `set-pt P/T SCOPE`, `switch-pt SCOPE`, `colour-set C... SCOPE`,
//! `colour-add C... SCOPE`, `add-type TYPE SCOPE`, `add-supertype SUPERTYPE SCOPE`, `set-type TYPE SCOPE`, `lose-abilities SCOPE`,
//! each optionally ending `eot`; `copy-of INDEX [eot]` (the def's first target
//! becomes a copy of target INDEX, CR 707.2, 613.1a); `cda-set-pt P/T`,
//! `cda-colour C...` and
//! `cda-pt-count WHAT [yours|opponents] [in-graveyards|plus-graveyards]`: a
//! characteristic-defining ability of the card itself (CR 604.3, 613.3,
//! 613.4a, 107.1a).
//! A static's SCOPE is a `static` scope (`self`, `creatures`, `your-creatures`,
//! `attached`...); an effect's is `target`, `each-yours` or `each`.

use super::effects::EffectScope;
use super::statics::{Scope, pump};
use super::{Def, Problem, Word, face::colour_words};
use crate::dsl::{Cur, err};

/// What a layer word changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerOp {
    /// `set-pt`, `cda-set-pt`: power and toughness become these (CR 613.4b, 613.4a).
    SetPt(i16, i16),
    /// `cda-pt-count`: power and toughness become a dynamic count (CR 604.3, 613.4a).
    SetPtCount(u64),
    /// `switch-pt` (CR 613.4d).
    Switch,
    /// `colour-set`, `cda-colour`: the colours become these bits (CR 105.3, 613.1e).
    SetColours(u8),
    /// `colour-add`: add these colours (CR 105.3).
    AddColours(u8),
    /// `add-type`: add these card type bits (CR 205.1b, 613.1d).
    AddTypes(u16),
    /// `set-type`: the card types become these (CR 205.1a).
    SetTypes(u16),
    /// `add-supertype`: add these supertype bits (CR 205.4, 613.1d).
    AddSupertypes(u8),
    /// `lose-abilities` (CR 113.10, 613.1f).
    LoseAll,
    /// `copy-of`: the affected object becomes a copy of its target `index`,
    /// until end of turn when `eot` (CR 707.2, 613.1a).
    CopyOf { index: u8, eot: bool },
}

/// Whom a layer word affects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerScope {
    /// A static's scope.
    Static(Scope),
    /// `your-permanents`: every permanent its controller controls.
    YourPermanents,
    /// `lands`, `artifacts`, `enchantments`...: every battlefield permanent
    /// with one of these card-type bits (02-signature order).
    OfType(u16),
    /// A spell effect's scope, until end of turn.
    Effect(EffectScope),
}

/// One layer word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerPart {
    pub op: LayerOp,
    pub scope: LayerScope,
    /// A characteristic-defining ability (CR 604.3).
    pub cda: bool,
}

/// What the `layers` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2LayersWords {
    /// Its layer words, in order.
    pub list: Vec<LayerPart>,
}

fn pt(c: &mut Cur<'_>) -> Result<(i16, i16), Problem> {
    let w = c.word("P/T")?;
    match pump(c.line, w)? {
        super::statics::SubOp::Pump(p, t) => Ok((p, t)),
        _ => err(c.line, "P/T"),
    }
}

fn scope(c: &mut Cur<'_>) -> Result<LayerScope, Problem> {
    let line = c.line;
    let w = c.word("a scope (self, creatures, your-creatures, attached, target, each...)")?;
    if c.peek_word() == Some("eot") {
        c.i += 1;
        return Ok(LayerScope::Effect(match w {
            "target" => EffectScope::Target,
            "each-yours" => EffectScope::EachYours,
            "each" => EffectScope::Each,
            w => return err(line, format!("effect scope {w:?}")),
        }));
    }
    if w == "your-permanents" {
        return Ok(LayerScope::YourPermanents);
    }
    if let Some(base) = w.strip_suffix('s')
        && base != "creature"
        && let Some(i) = crate::dsl::TYPES.iter().position(|t| *t == base)
    {
        return Ok(LayerScope::OfType(1 << i));
    }
    Ok(LayerScope::Static(match w {
        "self" | "this" => Scope::This,
        "creatures" | "all" => Scope::Creatures,
        "your-creatures" | "yours" => Scope::YourCreatures,
        "other-creatures" => Scope::OtherCreatures,
        "attached" => Scope::Attached,
        "others-yours" => Scope::OthersYours,
        "opponents" => Scope::Opponents,
        w => return err(line, format!("static scope {w:?}")),
    }))
}

fn push(d: &mut Def, op: LayerOp, scope: LayerScope, cda: bool) -> Result<(), Problem> {
    d.cr2_layers.list.push(LayerPart { op, scope, cda });
    Ok(())
}

fn set_pt(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let (p, t) = pt(c)?;
    push(d, LayerOp::SetPt(p, t), scope(c)?, false)
}
fn switch_pt(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    push(d, LayerOp::Switch, scope(c)?, false)
}
fn colour_set(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let bits = colour_words(c, "colour-set")?;
    push(d, LayerOp::SetColours(bits), scope(c)?, false)
}
fn colour_add(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let bits = colour_words(c, "colour-add")?;
    push(d, LayerOp::AddColours(bits), scope(c)?, false)
}
fn add_type(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let w = c.word("a card type")?;
    let Some(i) = crate::dsl::TYPES.iter().position(|t| *t == w) else {
        return err(c.line, format!("add-type {w:?}"));
    };
    push(d, LayerOp::AddTypes(1 << i), scope(c)?, false)
}
fn add_supertype(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let w = c.word("a supertype")?;
    let Some(i) = crate::dsl::SUPERTYPES.iter().position(|t| *t == w) else {
        return err(c.line, format!("add-supertype {w:?}"));
    };
    push(d, LayerOp::AddSupertypes(1 << i), scope(c)?, false)
}
fn set_type(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let w = c.word("a card type")?;
    let Some(i) = crate::dsl::TYPES.iter().position(|t| *t == w) else {
        return err(c.line, format!("set-type {w:?}"));
    };
    push(d, LayerOp::SetTypes(1 << i), scope(c)?, false)
}
fn lose_abilities(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    push(d, LayerOp::LoseAll, scope(c)?, false)
}

/// `copy-of INDEX [eot]`: the def's first target becomes a copy of target
/// `INDEX`, until end of turn with `eot` (CR 707.2, 613.1a).
fn copy_of(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let index = u8::try_from(c.uint("a target index")?).map_err(|_| Problem {
        line,
        msg: "copy-of: a target index below 8".to_owned(),
    })?;
    let eot = c.peek_word() == Some("eot");
    if eot {
        c.i += 1;
    }
    push(
        d,
        LayerOp::CopyOf { index, eot },
        LayerScope::Effect(EffectScope::Target),
        false,
    )
}
fn cda_set_pt(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let (p, t) = pt(c)?;
    push(
        d,
        LayerOp::SetPt(p, t),
        LayerScope::Static(Scope::This),
        true,
    )
}
fn cda_pt_count(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let (arg, ext, sub) = super::statics::count_arg(c, false)?;
    if ext != 0 {
        return err(line, "a counted size cannot name a supertype");
    }
    if !sub.is_empty() {
        return err(line, "a counted size cannot name a subtype");
    }
    push(
        d,
        LayerOp::SetPtCount(arg),
        LayerScope::Static(Scope::This),
        true,
    )
}
fn cda_colour(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let bits = colour_words(c, "cda-colour")?;
    push(
        d,
        LayerOp::SetColours(bits),
        LayerScope::Static(Scope::This),
        true,
    )
}

/// The `layers` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "set-pt",
        parse: set_pt,
        help: "set-pt P/T SCOPE [eot]: set power and toughness (CR 613.4b)",
    },
    Word {
        name: "switch-pt",
        parse: switch_pt,
        help: "switch-pt SCOPE [eot]: switch power and toughness (CR 613.4d)",
    },
    Word {
        name: "colour-set",
        parse: colour_set,
        help: "colour-set C... SCOPE [eot]: the colours become these (CR 105.3)",
    },
    Word {
        name: "colour-add",
        parse: colour_add,
        help: "colour-add C... SCOPE [eot]: add colours (CR 105.3)",
    },
    Word {
        name: "add-type",
        parse: add_type,
        help: "add-type TYPE SCOPE [eot]: add a card type (CR 205.1b)",
    },
    Word {
        name: "add-supertype",
        parse: add_supertype,
        help: "add-supertype SUPERTYPE SCOPE [eot]: add a supertype (CR 205.4, 613.1d)",
    },
    Word {
        name: "set-type",
        parse: set_type,
        help: "set-type TYPE SCOPE [eot]: the card type becomes this (CR 205.1a)",
    },
    Word {
        name: "lose-abilities",
        parse: lose_abilities,
        help: "lose-abilities SCOPE [eot]: lose all abilities (CR 113.10)",
    },
    Word {
        name: "copy-of",
        parse: copy_of,
        help: "copy-of INDEX [eot]: the first target becomes a copy of target INDEX (CR 707.2)",
    },
    Word {
        name: "cda-set-pt",
        parse: cda_set_pt,
        help: "cda-set-pt P/T: a characteristic-defining size (CR 604.3, 613.4a)",
    },
    Word {
        name: "cda-pt-count",
        parse: cda_pt_count,
        help: "cda-pt-count WHAT [yours|opponents] [in-graveyards|plus-graveyards]: counted characteristic-defining size (CR 604.3, 613.4a)",
    },
    Word {
        name: "cda-colour",
        parse: cda_colour,
        help: "cda-colour C...: a characteristic-defining colour (CR 604.3)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `layers` lane adds; the
/// engine maps each in `run::engine::program::cr2_layers::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// At most eight statics a row, the base's included.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    let n = d
        .cr2_layers
        .list
        .iter()
        .filter(|p| !matches!(p.scope, LayerScope::Effect(_)))
        .count();
    if d.statics.list.len() + usize::from(d.attach.control) + n > 8 {
        return err(line, "a def has at most 8 statics");
    }
    Ok(())
}
