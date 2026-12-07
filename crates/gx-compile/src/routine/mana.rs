//! `gx-compile::routine::mana`: mana with a restriction on how it is spent (CR 106.6) as routine ops.
//!
//! A restricted unit is an `ADD_MANA` whose constant word carries the
//! unit's restriction class (`gx_ir::mana::ManaMore::class`, the key's low
//! byte, `gx_state::event::mana::key`). A card-type restriction codes itself
//! (`class`, 1 to 63); a lone spell subtype (`ManaMore::spell_subtype`) is
//! numbered by the program's subtype table (`Subtypes::mana_class`), class
//! `64 + k` for its place in the program's `mana_subtypes` list (a creature
//! spell of the subtype, `spell` `Use::Creature`, is its own place; so is one
//! that also pays the abilities of the subtype's sources, `ability_subtype`). The
//! routine's constants are the `adds` pairs (type and amount, always class
//! 0, as `gx-bench` `real.rs` words them) and then the raw `words`, whose
//! first index is the final count of `adds`, known only when
//! `routine::compile` assembles the text. Its placeholder pass resolves
//! `k@F<off>` to the constant operand `k<base + off>`, so a restricted word
//! names its own constant. One dummy `(type, 0)` pair goes into `adds` per
//! word so the ability is a mana ability (`layout.rs`: a mana ability has
//! `adds`). The program's `has_restricted_mana` (`gx-bench` `real/mana.rs`)
//! and `mana_subtypes` (`real.rs`, `Subtypes::mana_subtypes`) and the
//! engine's `admit` (`gx-core` `control/admit.rs`) read the word.

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::Mana;
use gx_ir::mana::ManaMore;
use gx_ir::value::Value;

/// The unit key's attribute nibble: the unit may pay generic pips
/// (`gx_state::event::mana::GENERIC`).
const GENERIC: u16 = 2;

/// Compiles a restricted production `x` into `t`: one `ADD_MANA` per type,
/// each naming a raw word of the production's class (CR 106.6).
pub(super) fn line(x: &ManaMore, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // One unit carries one restriction class: a hand-built `ManaMore` naming
    // a spell subtype beside an ability or card-type spell restriction cannot
    // express both (CR 106.6a), so refuse instead of silently dropping either;
    // `None`/`None` with no subtype cannot compile to unrestricted class 0.
    use gx_ir::mana::Use;
    if x.ability_subtype.is_some() && x.ability_subtype != x.spell_subtype {
        return Err("compile:mana ability subtype".into());
    }
    if x.spell_subtype.is_some() {
        if x.ability != Use::None {
            return Err("compile:mana subtype with ability".into());
        }
        // Any spell of the subtype, or a creature spell of it (CR 205.3).
        if !matches!(x.spell, Use::Any | Use::Creature)
            || (x.ability_subtype.is_some() && x.spell != Use::Any)
        {
            return Err("compile:mana subtype with spell type".into());
        }
    } else if x.spell == Use::None && x.ability == Use::None {
        return Err("compile:mana no use".into());
    }
    // One mana of any colour is split into one ability per colour first
    // (`routine::mana_choices`, CR 605.1a): left here, it is no mana ability.
    if x.mana.iter().any(|(m, _)| *m == Mana::Any) {
        return Err("compile:mana any colour outside a mana ability".into());
    }
    let class = match &x.spell_subtype {
        _ if crate::toggle::on("mana-restriction-ignored") => 0,
        Some(name) => {
            t.st.mana_class(name, x.spell == Use::Creature, x.ability_subtype.is_some())?
        }
        None => x.class(),
    };
    for &(m, n) in &x.mana {
        let ty = m as u8;
        let key = u16::from(class) | u16::from(ty) << 8 | GENERIC << 12;
        let off = c.words.len();
        c.words.push(u32::from(key) | u32::from(n) << 16);
        c.adds.push((ty, 0));
        t.lines.push(format!("ADD_MANA ctx.controller, k@F{off}"));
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
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = super::amount(count, c, t)?;
    let ty = m as u8;
    let (base, shift) = (c.words.len(), c.words.len() + 1);
    c.words.push(u32::from(u16::from(ty) << 8 | GENERIC << 12));
    c.words.push(1 << 16);
    c.adds.push((ty, 0));
    let w = t.reg()?;
    t.lines.push(format!("MUL r{w}, {n}, #{per}"));
    t.lines.push(format!("MIN r{w}, r{w}, #{MOST}"));
    t.lines.push(format!("MUL r{w}, r{w}, k@F{shift}"));
    t.lines.push(format!("ADD r{w}, r{w}, k@F{base}"));
    t.lines.push(format!("ADD_MANA ctx.controller, r{w}"));
    Ok(())
}
