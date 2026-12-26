//! `gx-compile::effects::play`: "you may play/cast a card of a set" (CR 608.2g, 608.2d, 118.9).

use super::{
    CAST_ANY, CAST_FREE, CAST_MAY, CAST_ONE, CAST_PERMANENT_FACE, CAST_SPELL_FACE, emit_skips,
    filter_ref_regs, patch_skips, set_filter,
};
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::filter::{CardType, Filter, ObjSet};

/// The kind of face a cast of a card that passes `f` may take, as `CAST`'s flag,
/// and the test left for the card (CR 601.3e, 715.3a, 709.3a): "an instant or
/// sorcery spell" is a test of the face being cast, so an adventurer creature
/// card whose Adventure is an instant passes; "a creature spell" is not cast as
/// that Adventure. A filter that names no such type leaves every face. Beside
/// another test the card itself still has to pass, by the face it shows.
pub(crate) fn spell_kind(f: &Filter) -> (u16, Filter) {
    let mut all = Vec::new();
    conjuncts(f, &mut all);
    if all.iter().any(|x| is_spell(x)) {
        let alone = all.iter().all(|x| is_spell(x) || **x == Filter::Card);
        let left = if alone { Filter::Card } else { f.clone() };
        return (CAST_SPELL_FACE, left);
    }
    let lasts = all.iter().any(|x| is_permanent(x));
    (u16::from(lasts) * CAST_PERMANENT_FACE, f.clone())
}

/// The tests that all have to hold for `f` to hold.
fn conjuncts<'a>(f: &'a Filter, out: &mut Vec<&'a Filter>) {
    match f {
        Filter::AllOf(v) => v.iter().for_each(|x| conjuncts(x, out)),
        _ => out.push(f),
    }
}

/// "Instant or sorcery": both types, for the flag does not tell them apart.
fn is_spell(f: &Filter) -> bool {
    let has = |t| matches!(f, Filter::AnyOf(v) if v.contains(&Filter::Type(t)));
    let two = matches!(f, Filter::AnyOf(v) if v.len() == 2);
    two && has(CardType::Instant) && has(CardType::Sorcery)
}

/// A permanent type, or one of several.
fn is_permanent(f: &Filter) -> bool {
    use CardType::{Artifact, Battle, Creature, Enchantment, Land, Planeswalker};
    match f {
        Filter::Type(t) => {
            matches!(
                t,
                Artifact | Battle | Creature | Enchantment | Land | Planeswalker
            )
        }
        Filter::AnyOf(v) => !v.is_empty() && v.iter().all(is_permanent),
        _ => false,
    }
}

/// Emits an [`gx_ir::play::PlayCards`] effect (CR 608.2g, 608.2d, 118.9):
/// fills `s0` from the plain zone set with `FOR_EACH_OBJ` + `SET_ADD s0`, then
/// emits `CAST s0, #flags, #65535`: `CAST_FREE` when `free`, `CAST_ONE` (one
/// card, its caster's choice) or, for a count of any number (`u8::MAX`, CR
/// 107.1c), `CAST_ANY` with its pick list in `s1`, and `CAST_MAY` when `may`
/// (a `May`'s one step).
pub(crate) fn play_cards(
    x: &gx_ir::play::PlayCards,
    may: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let any = x.count == u8::MAX;
    if x.count != 1 && !any {
        return Err("engine:play cards count".into());
    }
    // `CAST_ANY`'s pick list is `s1`: an earlier line's `s1` would be lost.
    let names_s1 = |l: &String| {
        l.split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|w| w == "s1")
    };
    if any && t.lines.iter().any(names_s1) {
        return Err("engine:play cards beside a set register".into());
    }
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = &x.set
    else {
        return Err("engine:play cards set".into());
    };
    let (kind, filter) = spell_kind(filter);
    let set = ObjSet::Zone {
        zone: *zone,
        players: players.clone(),
        filter,
    };
    let (fl, excluded) = set_filter(&set).map_err(|_| "engine:play cards set".to_owned())?;
    let f = filter_ref_regs(c, &fl, t)?;
    let r = t.reg()?;
    t.lines.push("SET_OP s0, s0, #0".into());
    let head = t.lines.len();
    t.lines.push(String::new());
    let skips = emit_skips(t, r, &excluded)?;
    t.lines.push(format!("SET_ADD s0, r{r}, #0"));
    let nx = t.lines.len();
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {f}, #{end}");
    }
    patch_skips(&mut t.lines, &skips, nx);
    let count = if any { CAST_ANY } else { CAST_ONE };
    let flags = (u16::from(x.free) * CAST_FREE) | count | (u16::from(may) * CAST_MAY) | kind;
    if any {
        // Names `s1` so the routine's `regs` byte counts it (`effects::sets`).
        t.lines.push("SET_OP s1, s1, #0".into());
    }
    t.lines.push(format!("CAST s0, #{flags}, #65535"));
    Ok(())
}
