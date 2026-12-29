//! `gx-compile::routine::mana`: mana with a restriction on how it is spent (CR 106.6) as routine ops.
//!
//! A restricted unit is an `ADD_MANA` whose constant word carries the
//! unit's restriction class (the key's low byte, `gx_state::event::mana::key`):
//! [`class`] codes a `gx_ir::mana::Only`, by card type in the byte itself (1 to
//! 63) or as a row of the program's `mana_only` table (`64 + k`). The
//! routine's constants are the `adds` pairs (type and amount, always class
//! 0, as `gx-bench` `real.rs` words them) and then the raw `words`, whose
//! first index is the final count of `adds`, known only when
//! `routine::compile` assembles the text. Its placeholder pass resolves
//! `k@F<off>` to the constant operand `k<base + off>`, so a restricted word
//! names its own constant. One dummy `(type, 0)` pair goes into `adds` per
//! word so the ability is a mana ability (`layout.rs`: a mana ability has
//! `adds`). The program's `has_restricted_mana` (`gx-bench` `real/mana.rs`)
//! and `mana_only` (`real.rs`, `Subtypes::mana_only`) and the
//! engine's `admit` (`gx-core` `control/admit.rs`) read the word.

pub(crate) mod class;
mod classed;
mod different;
mod each;
mod persist;

use super::{Compiled, Text};
use crate::filter::{Refusal, RiderKey};
use gx_ir::effect::{Effect, Mana};
use gx_ir::filter::{CardType, Filter};
use gx_ir::mana::ManaMore;
use gx_ir::value::Value;

/// The five colours in W U B R G order (CR 105.1).
const FIVE: [Mana; 5] = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];
/// The unit key's attribute nibble: the unit may pay generic pips
/// (`gx_state::event::mana::GENERIC`).
const GENERIC: u16 = 2;
/// The attribute nibble's `gx_state::event::mana::OF_TYPE` bit: the class byte is
/// the rank of the creature type the source chose, which `ADD_MANA` fills in.
const OF_TYPE: u16 = 4;
/// `gx_state::event::mana::OF_TYPE_ABILITY`: the unit also pays an ability of a creature of that type.
const OF_TYPE_ABILITY: u16 = 8;

/// Whether a constant `word` is mana of the type its source chose (CR 106.6, 607.2d).
pub(crate) fn of_chosen_type(word: u32) -> bool {
    (word >> 12) as u16 & (OF_TYPE | OF_TYPE_ABILITY) != 0
}

/// Compiles mana limited to creature spells of the type its source chose (CR 106.6,
/// 205.3m), and maybe to abilities of creatures of it (`attr`, [`class::chosen`]): one
/// `ADD_MANA` per type whose word has the class byte 1 `ADD_MANA` replaces with the rank
/// of the chosen type.
fn chosen_line(x: &ManaMore, attr: u16, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if x.mana
        .iter()
        .any(|&(m, n)| n == 0 || matches!(m, Mana::Any | Mana::Chosen))
    {
        return Err("compile:mana chosen type".into());
    }
    let attr = GENERIC | attr;
    for &(m, n) in &x.mana {
        let ty = m as u8;
        let off = c.words.len();
        c.words
            .push(u32::from(1 | u16::from(ty) << 8 | attr << 12) | u32::from(n) << 16);
        c.adds.push((ty, 0));
        t.lines
            .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
    }
    Ok(())
}

/// Compiles a restricted production `x` into `t`: one `ADD_MANA` per type,
/// each naming a raw word of the production's class (CR 106.6).
pub(super) fn line(x: &ManaMore, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Some(attr) = x.only.as_ref().and_then(class::chosen) {
        return chosen_line(x, attr, c, t);
    }
    let any_units = x.mana.iter().filter(|(m, _)| *m == Mana::Any).count();
    // One mana of any colour is split into one ability per colour first
    // (`routine::mana_choices`, CR 605.1a): left here, it is of no mana ability.
    // Multiple `(Mana::Any, 1)` entries are per-unit choices ("in any
    // combination of colours") compiled via `CHOOSE_VALUE` below.
    if any_units >= 1
        && (x.mana.len() != any_units || any_units > 1 && x.mana.iter().any(|&(_, n)| n != 1))
    {
        return Err("compile:mana any colour outside a mana ability".into());
    }
    let class = class::of(x.only.as_ref(), t.st)?;
    if let [(Mana::Any, n)] = x.mana[..] {
        // One colour for all of it, chosen as the effect resolves (CR 106.1, 608.2d).
        return classed::pick(&FIVE, n, class, c, t);
    }
    if any_units > 1 {
        return each_unit(any_units, class, c, t);
    }
    for &(m, n) in &x.mana {
        let ty = m as u8;
        let key = u16::from(class) | u16::from(ty) << 8 | GENERIC << 12;
        let off = c.words.len();
        c.words.push(u32::from(key) | u32::from(n) << 16);
        c.adds.push((ty, 0));
        t.lines
            .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
    }
    Ok(())
}

/// Compiles `x`, 2 or 3 units of different colours under its restriction
/// (CR 106.1, 106.6): the picks of `different`, each word of the class `x`'s
/// uses code. Mana of a chosen creature type, or units other than one of any
/// colour each, is refused by name.
fn different_more(x: &ManaMore, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = u8::try_from(x.mana.len()).unwrap_or(0);
    let chosen = x.only.as_ref().and_then(class::chosen).is_some();
    if chosen || !(2..=3).contains(&n) || x.mana.iter().any(|&u| u != (Mana::Any, 1)) {
        return Err("compile:mana different colours restricted".into());
    }
    let class = class::of(x.only.as_ref(), t.st)?;
    different::line(n, class, c, t)
}

/// Compiles mana that makes a trigger when spent (CR 106.6, 603.7a): one `ADD_MANA`
/// per type, each word's class the rider's row (`Subtypes::rider_class`).
pub(super) fn when_spent(
    x: &gx_ir::mana::ManaWhenSpent,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    rider_units(&x.mana, &RiderKey::trigger(x), c, t)
}

/// Compiles mana that gives haste to the creature spell it is spent on (CR 106.6,
/// 702.10): the same words, the class a haste row of the program's table. Any
/// keyword but haste refuses `compile:mana rider keyword`.
pub(super) fn haste(
    x: &gx_ir::mana::ManaRider,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if x.keyword != gx_ir::keyword::Keyword::Haste {
        return Err("compile:mana rider keyword".into());
    }
    let subtype = match &x.spells {
        Filter::Type(CardType::Creature) => None,
        f => match class::creature_and(f) {
            Some(Filter::Subtype(name)) => Some(name.clone()),
            _ => return Err("engine:mana rider spells".into()),
        },
    };
    let key = RiderKey::Haste(subtype, x.until);
    rider_units(&x.mana, &key, c, t)?;
    t.st.rider_note(key, None);
    Ok(())
}

/// The words of a rider production: `mana` with the class of `key`'s row.
fn rider_units(
    mana: &[(Mana, u8)],
    key: &RiderKey,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if mana
        .iter()
        .any(|(m, _)| matches!(m, Mana::Any | Mana::Chosen))
    {
        return Err("compile:mana rider colour".into());
    }
    let class = t.st.rider_class(key)?;
    for &(m, n) in mana {
        let ty = m as u8;
        let key = u16::from(class) | u16::from(ty) << 8 | GENERIC << 12;
        let off = c.words.len();
        c.words.push(u32::from(key) | u32::from(n) << 16);
        c.adds.push((ty, 0));
        t.lines
            .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
    }
    Ok(())
}

/// Compiles `units` independent choices of 1 mana of any of the five colours
/// with restriction `class` (0 for unrestricted) via `CHOOSE_VALUE` (CR 106.1,
/// 605.3b).
fn each_unit(units: usize, class: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let d = t.reg()?;
    let e = t.reg()?;
    let mut offs = [0usize; 5];
    for (i, &m) in FIVE.iter().enumerate() {
        let ty = m as u8;
        let key = u16::from(class) | u16::from(ty) << 8 | GENERIC << 12;
        offs[i] = c.words.len();
        c.words.push(u32::from(key) | (1u32 << 16));
        c.adds.push((ty, 0));
    }
    for _ in 0..units {
        t.lines.push(format!(
            "CHOOSE_VALUE r{d}, #{}, {}",
            gx_prog::op::OPTION_BASE + 5,
            t.mana_seat()
        ));
        let mut ends = Vec::with_capacity(4);
        for (i, &off) in offs.iter().enumerate() {
            let last = i + 1 == 5;
            let skip = (!last).then(|| {
                t.lines.push(format!("EQ r{e}, r{d}, #{i}"));
                let at = t.pc();
                t.lines.push(String::new());
                at
            });
            t.lines
                .push(format!("ADD_MANA {}, k@F{off}", t.mana_seat()));
            if let Some(at) = skip {
                let end_jump = t.pc();
                t.lines.push(String::new());
                ends.push(end_jump);
                let next = t.pc();
                t.lines[at] = format!("JUMP_IF_NOT r{e}, #{next}");
            }
        }
        let end = t.pc();
        for at in ends {
            t.lines[at] = format!("JUMP #{end}");
        }
    }
    Ok(())
}

/// The most units one `ADD_MANA` word carries (its amount is one byte).
const MOST: u16 = 255;

/// Compiles `per` mana of type `m` for each of `count`, the count read when
/// the ability runs (CR 106.4, 605.3b): the word is the type's unrestricted
/// word with no units plus the units shifted into the amount byte, so a count
/// of 0 is a word of no units, which adds nothing (CR 106.5). A count over
/// 255 units adds 255: the word's one byte (`gx_state::event::mana::word`).
pub(super) fn counted(
    m: Mana,
    per: u8,
    count: &Value,
    class: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // One colour for the whole count, outside a mana ability (a mana ability
    // is split into one ability per colour first, `routine::mana_choices`,
    // CR 605.1a): chosen as the effect resolves (CR 608.2d).
    if m == Mana::Any {
        return counted_pick(per, count, class, c, t);
    }
    let n = super::amount(count, c, t)?;
    let ty = m as u8;
    let (base, shift) = (c.words.len(), c.words.len() + 1);
    c.words
        .push(u32::from(class) | u32::from(u16::from(ty) << 8 | GENERIC << 12));
    c.words.push(1 << 16);
    c.adds.push((ty, 0));
    let w = t.reg()?;
    t.lines.push(format!("MUL r{w}, {n}, #{per}"));
    // CR 107.1b: a number below 0 (a negative power) is 0, so no mana.
    t.lines.push(format!("MAX r{w}, r{w}, #0"));
    t.lines.push(format!("MIN r{w}, r{w}, #{MOST}"));
    t.lines.push(format!("MUL r{w}, r{w}, k@F{shift}"));
    t.lines.push(format!("ADD r{w}, r{w}, k@F{base}"));
    t.lines.push(format!("ADD_MANA {}, r{w}", t.mana_seat()));
    Ok(())
}

/// Compiles `per` mana of one colour for each of `count`, the colour chosen once
/// as the effect resolves (CR 106.1, 608.2d): the count's amount is computed as
/// in [`counted`], then `CHOOSE_VALUE` poses one option per colour in W U B R G
/// order and each arm adds that colour's word with the amount.
fn counted_pick(
    per: u8,
    count: &Value,
    class: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = super::amount(count, c, t)?;
    let shift = c.words.len();
    c.words.push(1 << 16);
    let mut bases = [0usize; 5];
    for (b, &m) in bases.iter_mut().zip(&FIVE) {
        let ty = m as u8;
        *b = c.words.len();
        c.words
            .push(u32::from(class) | u32::from(u16::from(ty) << 8 | GENERIC << 12));
        c.adds.push((ty, 0));
    }
    let (w, d, e, u) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("MUL r{w}, {n}, #{per}"));
    // CR 107.1b: a number below 0 (a negative power) is 0, so no mana.
    t.lines.push(format!("MAX r{w}, r{w}, #0"));
    t.lines.push(format!("MIN r{w}, r{w}, #{MOST}"));
    t.lines.push(format!("MUL r{w}, r{w}, k@F{shift}"));
    t.lines.push(format!(
        "CHOOSE_VALUE r{d}, #{}, {}",
        gx_prog::op::OPTION_BASE + 5,
        t.mana_seat()
    ));
    let mut ends = Vec::with_capacity(4);
    for (i, &base) in bases.iter().enumerate() {
        let skip = (i + 1 < FIVE.len()).then(|| {
            t.lines.push(format!("EQ r{e}, r{d}, #{i}"));
            let at = t.pc();
            t.lines.push(String::new());
            at
        });
        t.lines.push(format!("ADD r{u}, r{w}, k@F{base}"));
        t.lines.push(format!("ADD_MANA {}, r{u}", t.mana_seat()));
        if let Some(at) = skip {
            ends.push(t.pc());
            t.lines.push(String::new());
            let next = t.pc();
            t.lines[at] = format!("JUMP_IF_NOT r{e}, #{next}");
        }
    }
    let end = t.pc();
    for at in ends {
        t.lines[at] = format!("JUMP #{end}");
    }
    Ok(())
}

/// Whether `e` is a mana-producing effect [`line_of`] compiles.
pub(super) fn is_line(e: &Effect) -> bool {
    matches!(
        e,
        Effect::AddManaChoice { .. }
            | Effect::AddMana(_)
            | Effect::AddManaMore(_)
            | Effect::AddManaRider(_)
            | Effect::AddManaWhenSpent(_)
            | Effect::AddManaCounted { .. }
            | Effect::AddManaCountedEach { .. }
            | Effect::AddManaDifferent(_)
            | Effect::AddManaDifferentMore(_)
            | Effect::AddManaPersists(..)
            | Effect::AddManaOnly(..)
            | Effect::AddManaFor(..)
    )
}

/// Mana-producing effects (CR 106.1, 106.3, 106.6).
pub(super) fn line_of(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::AddManaChoice { .. } => super::flow::mana_pick(e, c, t)?,
        Effect::AddMana(list) => super::add_mana(list, c, t),
        Effect::AddManaMore(x) => line(x, c, t)?,
        Effect::AddManaRider(x) => haste(x, c, t)?,
        Effect::AddManaWhenSpent(x) => when_spent(x, c, t)?,
        Effect::AddManaCounted {
            mana: m,
            per,
            count,
        } => counted(*m, *per, count, 0, c, t)?,
        Effect::AddManaCountedEach { colours, count } => each::line(colours, count, 0, c, t)?,
        Effect::AddManaDifferent(n) => different::line(*n, 0, c, t)?,
        Effect::AddManaDifferentMore(x) => different_more(x, c, t)?,
        Effect::AddManaPersists(inner, d) => persist::line(inner, *d, c, t)?,
        Effect::AddManaOnly(made, only) => {
            if class::chosen(only).is_some() {
                return Err("compile:mana chosen type".into());
            }
            classed::line(made, class::of(Some(only), t.st)?, c, t)?;
        }
        // CR 106.4: that player's pool, and that player's choice of the type.
        Effect::AddManaFor(who, made) => {
            let to = super::value::player(who, t)?;
            t.mana_to = (!crate::toggle::on("mana-for-the-controller")).then_some(to);
            let done = line_of(made, c, t);
            t.mana_to = None;
            done?;
        }
        _ => return Err("compile:not a mana line".into()),
    }
    Ok(())
}
