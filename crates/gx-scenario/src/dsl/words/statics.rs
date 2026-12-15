//! `gx-scenario::dsl::words::statics`: `subtype NAME` and `static ...`:
//! subtypes and static abilities (CR 205.3a, 604, 613.1d, 613.4c,
//! 613.1f). `static cant-lose` and `static cant-win-opponents` are the two
//! player prohibitions of a game's end (CR 101.2, 104.3a, 104.2b): each adds
//! one replacement definition to the def's face, the same `ReplDef` a real
//! card serves.

use super::Word;
use super::ability::where_word;
use crate::dsl::{Cur, Def, Problem, Where, err};
use gx_state::event::EventKind;
use gx_view::repl_index::{ReplDef, class, filter, qual, routine};

/// The `arg` bits of a counted P/T part the scenario words name, as
/// `gx_view::ce::part` reads them: bit 18 a hand size, bit 19 the graveyards
/// alone, bit 20 the battlefield and the graveyards, bits 16..18 the relation.
pub(super) const COUNT_HAND: u64 = gx_view::ce::part::COUNT_HAND;
/// See [`COUNT_HAND`].
pub(super) const COUNT_YARD: u64 = gx_view::ce::part::COUNT_YARD;
/// See [`COUNT_HAND`].
pub(super) const COUNT_PLUS_YARD: u64 = gx_view::ce::part::COUNT_PLUS_YARD;
/// The greatest mana value among the controller's commanders (`commanders`;
/// CR 202.3, 613.4c, 903.3).
pub(super) const COUNT_CMDR_MV: u64 = gx_view::ce::part::COUNT_CMDR_MV;
pub(super) const COUNT_CMDR_CASTS: u64 = gx_view::ce::part::COUNT_CMDR_CASTS;
/// The counted objects are untapped (CR 110.5).
pub(super) const COUNT_UNTAPPED: u64 = gx_view::ce::part::COUNT_UNTAPPED;
/// The count skips the effect's source (CR 611.3a, 109.2).
pub(super) const COUNT_OTHER_SOURCE: u64 = gx_view::ce::part::COUNT_OTHER_SOURCE;
/// The count skips the object the source is attached to (CR 301.5f, 303.4m).
pub(super) const COUNT_OTHER_ATTACHED: u64 = gx_view::ce::part::COUNT_OTHER_ATTACHED;
/// Bits 26..32: a keyword bit index + 1 the counted objects must have.
pub(super) const COUNT_KEYWORD_SHIFT: u32 = gx_view::ce::part::COUNT_KEYWORD_SHIFT;
/// Bits 48..64: card types the counted object must have none of (CR 205.2).
pub(super) const COUNT_TYPES_NOT_SHIFT: u32 = gx_view::ce::part::COUNT_TYPES_NOT_SHIFT;
/// `host-hand`: the hand of the controller of the object its source is
/// attached to (CR 301.5f, 303.4m), under [`COUNT_HAND`].
pub(super) const COUNT_HAND_HOST: u64 = gx_view::ce::part::COUNT_HAND_HOST;
/// See [`COUNT_HAND`].
const REL_SHIFT: u32 = 16;

/// A def's subtypes and static abilities.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StaticWords {
    /// `subtype NAME`: its subtypes, at most four (CR 205.3a).
    pub subtypes: Vec<String>,
    /// `static ...`: its statics (layer 4 subtypes, 7c pump, 6 grant).
    pub list: Vec<SubStatic>,
    /// The quality filters of its `grants-protection-from` statics, by the
    /// index [`SubOp::GrantProtectionFrom`] holds (CR 702.16a).
    pub qualities: Vec<super::ability::FilterWords>,
}

/// What a `static` word changes: a layer-4 subtype (CR 613.1d, 205.3),
/// base power and toughness in layer 7b (`set-pt`, CR 613.4b),
/// power and toughness in layer 7c (`pump`, CR 613.4c) or a keyword in
/// layer 6 (`grant`, CR 613.1f; its bit).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubOp {
    Add,
    Remove,
    Set,
    /// Layer 4: add the creature type the source itself chose as it entered
    /// (`add-chosen-type`, no name; CR 613.1d, 607.2).
    AddChosenType,
    SetPt(i16, i16),
    /// Layer 7b: base size of the last card exiled with it (`set-pt-linked N`).
    SetPtLinked(u8),
    /// Layer 4: that card's creature types (`add-types-linked N`).
    AddTypesLinked(u8),
    Pump(i16, i16),
    /// Layer-7c dynamic pump `(p, t)` per object the packed count `arg` names
    /// (`pump-per`; CR 613.4c, 107.1a).
    PumpPer(i16, i16, u64, u16),
    /// Layer 7c: each affected object's power and toughness double what the
    /// earlier effects made them (`double-size`, CR 613.4c, 613.8b).
    Double,
    Grant(u64),
    /// Layer 6: the affected objects lose these keywords (`lose-keyword`,
    /// CR 613.1f, 702.11e).
    Lose(u64),
    /// Layer 6: grant protection from the `K`th quality of
    /// [`StaticWords::qualities`] (`grants-protection-from "FILTER"`; CR
    /// 702.16a, 613.1f).
    GrantProtectionFrom(u8),
    /// Layer 6: grant the `K`th granted trigger of the card's
    /// [`Def::granted_triggers`] to the affected object (CR 113.10, 613.1f).
    /// The engine numbers its routine after the card's own triggers.
    GrantTrigger(u8),
    /// Rules layer: the affected object does not untap during its
    /// controller's untap step (`cant-untap`; CR 502.3, 613.11).
    CantUntap,
    /// "You can't lose the game": a `SeatLeaves` row of the can't class,
    /// affected its controller (CR 101.2, 104.3a).
    CantLose,
    /// "Your opponents can't win the game": a `GameOver` row of the can't
    /// class, affected every other seat (CR 101.2, 104.2b).
    CantWinOpponents,
    /// "Cards in graveyards can't enter the battlefield": a `ZoneMove` row of
    /// the can't class on the entering move, from a graveyard only, any card
    /// (CR 614.17d).
    CantEnterFromGraveyard,
    /// As [`SubOp::CantEnterFromGraveyard`], from a library.
    CantEnterFromLibrary,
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
    /// `attached`: the object its source is attached to (CR 301.5f, 303.4m).
    Attached,
    /// `others-yours`: its controller's creatures but its source.
    OthersYours,
    /// `opponents`: creatures an opponent controls.
    Opponents,
}

/// `static add-subtype|remove-subtype|set-subtype NAME SCOPE` (or `set-pt`,
/// `pump`, `cant-untap`, `grant`), optionally followed by `where ...` scope
/// filters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubStatic {
    pub op: SubOp,
    pub name: String,
    pub scope: Scope,
    /// Optional residual/clause filters (`where power>=3`, ...) compiled as
    /// the part's [`Program::part_filter`](gx_view::ce::part::Program::part_filter).
    pub wheres: Vec<Where>,
}

/// `+P/+T` (either sign) as a power and toughness change.
pub(super) fn pump(line: u32, w: &str) -> Result<SubOp, Problem> {
    let n = |x: &str| x.parse::<i16>().ok();
    match w.split_once('/').map(|(p, t)| (n(p), n(t))) {
        Some((Some(p), Some(t))) => Ok(SubOp::Pump(p, t)),
        _ => err(line, format!("static pump {w:?}: +P/+T")),
    }
}

/// `P/T` (either sign) as a base power and toughness setting.
fn set_pt(line: u32, w: &str) -> Result<SubOp, Problem> {
    let n = |x: &str| x.parse::<i16>().ok();
    match w.split_once('/').map(|(p, t)| (n(p), n(t))) {
        Some((Some(p), Some(t))) => Ok(SubOp::SetPt(p, t)),
        _ => err(line, format!("static set-pt {w:?}: P/T")),
    }
}

/// The count a `pump-per` or `cda-pt-count` word names (CR 604.3, 613.4a): a
/// card type, `hand` or `commanders`, an optional `yours` or `opponents`
/// relation, an optional `in-graveyards` (the graveyards alone) or
/// `plus-graveyards` (the battlefield and the graveyards), and any of `other`
/// (the source is not counted), `other-attached` (its host is not), `untapped`,
/// `subtype NAME` (CR 205.3m), `supertype WORD` (CR 205.4, the counted object
/// has that supertype, `ext`), `with KEYWORD` (CR 702) and `without TYPE`
/// (CR 205.2, a type it must not have). The `arg` `gx_view::ce::part` reads.
/// `commanders` is the greatest mana value among the controller's commanders in
/// whatever zone they are (CR 202.3, 903.3, 903.3e) and takes no relation or
/// graveyard word; `commander-casts` is the times the controller cast a
/// commander from the command zone (CR 903.8), likewise.
pub(super) fn count_arg(c: &mut Cur<'_>, commanders: bool) -> Result<(u64, u16, String), Problem> {
    let line = c.line;
    let w = c.word(if commanders {
        "a card type, permanent, card, hand, host-hand, commanders or commander-casts"
    } else {
        "a card type, permanent, card, hand or host-hand"
    })?;
    if w == "commanders" {
        if !commanders {
            return err(line, "a counted size cannot read commanders");
        }
        return Ok((COUNT_CMDR_MV, 0, String::new()));
    }
    if w == "commander-casts" {
        if !commanders {
            return err(line, "a counted size cannot read commander casts");
        }
        return Ok((COUNT_CMDR_MV | COUNT_CMDR_CASTS, 0, String::new()));
    }
    let mut arg = if w == "host-hand" {
        COUNT_HAND | COUNT_HAND_HOST
    } else if w == "hand" {
        COUNT_HAND
    } else if w == "permanent" || w == "card" {
        // "each permanent" or "each card": any card type, narrowed by the
        // words after it; the zone word says which kind the objects are.
        0
    } else {
        let Some(i) = crate::dsl::TYPES.iter().position(|t| *t == w) else {
            return err(line, format!("counted {w:?}"));
        };
        1u64 << i
    };
    let rel = match c.peek_word() {
        Some("yours") => 1,
        Some("opponents") => 2,
        _ => 0,
    };
    if rel != 0 {
        c.i += 1;
        arg |= rel << REL_SHIFT;
    }
    match c.peek_word() {
        Some("in-graveyards") => {
            c.i += 1;
            arg |= COUNT_YARD;
        }
        Some("plus-graveyards") => {
            c.i += 1;
            arg |= COUNT_PLUS_YARD;
        }
        _ => {}
    }
    let mut ext = 0u16;
    let mut subtype = String::new();
    // The tests past the type mask (CR 110.5, 611.3a, 702, 205.2, 205.3m), any order.
    loop {
        match c.peek_word() {
            Some("other") => {
                c.i += 1;
                arg |= COUNT_OTHER_SOURCE;
            }
            Some("other-attached") => {
                c.i += 1;
                arg |= COUNT_OTHER_ATTACHED;
            }
            Some("subtype") => {
                c.i += 1;
                if !subtype.is_empty() {
                    return err(line, "counted subtype: at most one");
                }
                subtype = c.word("a subtype name")?.to_string();
            }
            // "basic": a supertype bit of the second word (CR 205.4).
            Some("supertype") => {
                c.i += 1;
                let t = c.word("a supertype (basic, snow)")?;
                let Some(i) = crate::dsl::SUPERTYPES.iter().position(|x| *x == t) else {
                    return err(line, format!("counted supertype {t:?}"));
                };
                ext |= 1u16 << i;
            }
            Some("untapped") => {
                c.i += 1;
                arg |= COUNT_UNTAPPED;
            }
            // "with flying": one keyword bit, the index + 1 (CR 702).
            Some("with") => {
                c.i += 1;
                let k = c.word("a keyword name (first-strike)")?;
                let Some(bits) = super::face::keyword(k) else {
                    return err(line, format!("counted with {k:?}"));
                };
                arg |= u64::from(bits.trailing_zeros() + 1) << COUNT_KEYWORD_SHIFT;
            }
            // "without land": a card type the counted object must not have
            // (CR 205.2, "each nonland permanent").
            Some("without") => {
                c.i += 1;
                let t = c.word("a card type")?;
                let Some(i) = crate::dsl::TYPES.iter().position(|x| *x == t) else {
                    return err(line, format!("counted without {t:?}"));
                };
                arg |= 1u64 << (u32::try_from(i).unwrap_or(0) + COUNT_TYPES_NOT_SHIFT);
            }
            _ => return Ok((arg, ext, subtype)),
        }
    }
}

/// The two player prohibitions a `static` word may name (CR 101.2, 104.3a,
/// 104.2b), or `None` for the layer-4/6/7 words.
fn player_op(w: &str) -> Option<SubOp> {
    match w {
        "cant-lose" => Some(SubOp::CantLose),
        "cant-win-opponents" => Some(SubOp::CantWinOpponents),
        "cant-enter-from-graveyard" => Some(SubOp::CantEnterFromGraveyard),
        "cant-enter-from-library" => Some(SubOp::CantEnterFromLibrary),
        _ => None,
    }
}

/// The replacement definition a player prohibition serves: a drop of the
/// event, of the can't class, affected its controller or their opponents
/// (CR 101.2, 104.3a, 104.2b). The same shape a real card's compile serves.
fn player_def(op: SubOp) -> Option<ReplDef> {
    let (kind, qualifier, affected) = match op {
        SubOp::CantLose => (EventKind::SeatLeaves, qual::LOST, filter::YOU),
        SubOp::CantWinOpponents => (EventKind::GameOver, qual::WON, filter::OPPONENT),
        SubOp::CantEnterFromGraveyard => (
            EventKind::ZoneMove,
            gx_view::repl_index::rebound::FROM_GRAVEYARD,
            filter::ANY,
        ),
        SubOp::CantEnterFromLibrary => (
            EventKind::ZoneMove,
            gx_view::repl_index::rebound::FROM_LIBRARY,
            filter::ANY,
        ),
        _ => return None,
    };
    let enter = matches!(
        op,
        SubOp::CantEnterFromGraveyard | SubOp::CantEnterFromLibrary
    );
    Some(ReplDef {
        kind,
        zq: if enter {
            1 << gx_state::zone::ZoneClass::Enter as u16
        } else {
            0
        },
        qualifier,
        class: class::CANT,
        flags: 0,
        routine: routine::code(routine::DROP, 0),
        affected,
        source: filter::ANY,
    })
}

/// A `grant KW` or `lose-keyword KW` static part: the keyword's bit, wrapped by
/// `op`, and its name.
fn keyword_op(
    c: &mut Cur<'_>,
    word: &str,
    op: fn(u64) -> SubOp,
) -> Result<(SubOp, String), Problem> {
    let line = c.line;
    let k = c.word("a keyword name (first-strike)")?;
    let Some(bit) = super::face::keyword(k) else {
        return err(line, format!("static {word} {k:?}"));
    };
    Ok((op(bit), k.to_string()))
}

/// The link number a `set-pt-linked` or `add-types-linked` word names.
fn link(c: &mut Cur<'_>) -> Result<u8, Problem> {
    let line = c.line;
    let n = c.uint("a link number (0..=255)")?;
    u8::try_from(n).or_else(|_| err(line, format!("link {n}: at most 255")))
}

fn sub_static(
    c: &mut Cur<'_>,
    qualities: &mut Vec<super::ability::FilterWords>,
) -> Result<SubStatic, Problem> {
    let line = c.line;
    let first = c.word(
        "add-subtype, add-chosen-type, remove-subtype, set-subtype, set-pt, set-pt-linked, add-types-linked, pump, pump-per, grant, lose-keyword, grants-toxic, grants-protection-from, cant-untap, cant-lose, cant-win-opponents, cant-enter-from-graveyard or cant-enter-from-library",
    )?;
    if let Some(op) = player_op(first) {
        return Ok(SubStatic {
            op,
            name: String::new(),
            scope: Scope::This,
            wheres: Vec::new(),
        });
    }
    let (op, name) = match first {
        "add-subtype" => (SubOp::Add, c.word("a subtype name")?.to_string()),
        "add-chosen-type" => (SubOp::AddChosenType, String::new()),
        "remove-subtype" => (SubOp::Remove, c.word("a subtype name")?.to_string()),
        "set-subtype" => (SubOp::Set, c.word("a subtype name")?.to_string()),
        "set-pt" => (set_pt(line, c.word("P/T")?)?, String::new()),
        "set-pt-linked" => (SubOp::SetPtLinked(link(c)?), String::new()),
        "add-types-linked" => (SubOp::AddTypesLinked(link(c)?), String::new()),
        "pump" => (pump(line, c.word("+P/+T")?)?, String::new()),
        // CR 613.4c, 107.1a: "this gets +1/+1 for each ..." of a count.
        "pump-per" => {
            let (arg, ext, sub) = count_arg(c, true)?;
            (SubOp::PumpPer(1, 1, arg, ext), sub)
        }
        "grant" => keyword_op(c, "grant", SubOp::Grant)?,
        "lose-keyword" => keyword_op(c, "lose-keyword", SubOp::Lose)?,
        // CR 702.164a, 613.1f: a toxic N grant carries N in the `arg` byte
        // above the keyword bits, as a ward grant carries its code.
        "grants-toxic" => {
            let n = c.uint("a toxic value (1..=255)")?;
            let Some(n) = u8::try_from(n).ok().filter(|&v| v >= 1) else {
                return err(line, format!("grants-toxic {n}: expected 1..=255"));
            };
            (
                SubOp::Grant(
                    gx_view::chars::kw::TOXIC | (u64::from(n) << gx_view::chars::TOXIC_ARG),
                ),
                "toxic".to_string(),
            )
        }
        // CR 702.16a, 613.1f: protection from a non-colour quality.
        "grants-protection-from" => {
            let f = super::ability::filter_words(line, &c.string("protection filter words")?)?;
            let Ok(k) = u8::try_from(qualities.len()) else {
                return err(line, "at most 255 grants-protection-from statics");
            };
            qualities.push(f);
            (SubOp::GrantProtectionFrom(k), String::new())
        }
        // CR 502.3, 613.11: a rules-layer part, which applies after the
        // layers, so a `where power>=3` scope reads the final power.
        "cant-untap" => (SubOp::CantUntap, String::new()),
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
    let mut wheres = Vec::new();
    while c.peek_word() == Some("where") {
        c.i += 1;
        wheres.push(where_word(c)?);
    }
    Ok(SubStatic {
        op,
        name,
        scope,
        wheres,
    })
}

fn subtype(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.statics
        .subtypes
        .push(c.word("a subtype name")?.to_string());
    Ok(())
}

fn static_(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let s = sub_static(c, &mut d.statics.qualities)?;
    if let Some(def) = player_def(s.op) {
        d.repl.defs.push(def);
    }
    d.statics.list.push(s);
    Ok(())
}

/// At most four subtypes (02 "Subtypes in faces and filters") and eight
/// statics, `control-enchanted` included, and a `grant-trigger` names one
/// of the def's granted triggers.
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    if d.statics.subtypes.len() > gx_prog::filter::SUBTYPE_CELLS {
        return err(line, "a def has at most 4 subtypes");
    }
    if d.statics.list.len() + usize::from(d.attach.control) > 8 {
        return err(
            line,
            "a def has at most 8 statics, control-enchanted included",
        );
    }
    for s in &d.statics.list {
        if let SubOp::GrantTrigger(k) = s.op
            && usize::from(k) >= d.granted_triggers.len()
        {
            return err(
                line,
                format!(
                    "static grant-trigger {k}: the def has {} granted triggers",
                    d.granted_triggers.len()
                ),
            );
        }
    }
    Ok(())
}

/// The subtype and static words.
pub const WORDS: &[Word] = &[
    Word {
        name: "subtype",
        parse: subtype,
        help: "subtype NAME: a subtype (CR 205.3a)",
    },
    Word {
        name: "static",
        parse: static_,
        help: "static OP ARG SCOPE: a static ability, or cant-lose / cant-win-opponents (CR 604)",
    },
];
