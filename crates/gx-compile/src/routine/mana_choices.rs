//! `gx-compile::routine::mana_choices`: splitting a mana-choice body into one
//! activated ability per mana type (CR 106.1, 605.1a).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use gx_ir::effect::{Body, Effect};

/// Activated abilities a face may have (`gx-core` `MAX_ABILITIES`).
const ABILITIES: usize = 8;

/// Splits a top-level `Effect::If` whose `then` and `otherwise` branches each
/// carry one `AddManaChoice` with identical colours and identity flag into one
/// ability per colour (CR 106.1, 605.1a).
fn if_branch_mana_choices(b: &Body) -> Result<Option<Vec<(Body, u8)>>, Refusal> {
    let Some((i, ti, oi, colours, a_then, a_else, identity)) =
        b.effects.iter().enumerate().find_map(|(i, e)| {
            let Effect::If {
                then, otherwise, ..
            } = e
            else {
                return None;
            };
            let (ti, c1, a1, id1) = then.iter().enumerate().find_map(|(j, x)| match x {
                Effect::AddManaChoice {
                    colours,
                    amount,
                    identity,
                } => Some((j, colours, *amount, *identity)),
                _ => None,
            })?;
            let (oi, c2, a2, id2) = otherwise.iter().enumerate().find_map(|(j, x)| match x {
                Effect::AddManaChoice {
                    colours,
                    amount,
                    identity,
                } => Some((j, colours, *amount, *identity)),
                _ => None,
            })?;
            (c1 == c2 && id1 == id2).then_some((i, ti, oi, c1, a1, a2, id1))
        })
    else {
        return Ok(None);
    };
    if colours.len() > ABILITIES {
        return Err("engine:ability count".into());
    }
    let mut out = Vec::with_capacity(colours.len());
    for &m in colours {
        let mut one = b.clone();
        if let Some(Effect::If {
            then, otherwise, ..
        }) = one.effects.get_mut(i)
        {
            if let Some(e) = then.get_mut(ti) {
                *e = Effect::AddMana(vec![(m, a_then)]);
            }
            if let Some(e) = otherwise.get_mut(oi) {
                *e = Effect::AddMana(vec![(m, a_else)]);
            }
        }
        let bit = if identity { crate::cmdr::bit(m) } else { 0 };
        out.push((one, bit));
    }
    Ok(Some(out))
}

/// The bodies of the mana abilities a body with a choice of mana types
/// compiles to (CR 106.1, 605.1a): one per type in W U B R G C order, each
/// with the choice replaced by that type, so the player chooses the type
/// by choosing the ability and no choice op exists. Each comes with the
/// colour's WUBRG bit its controller's commander identity must have when
/// the choice is limited to that identity (CR 903.4f), else 0. None for a
/// body with no choice; refused for two choices in one body, nested ones
/// included ([`crate::walk::all`]), and for a choice nested in another
/// effect, which cannot be split into abilities (made at resolution, CR
/// 608.2d: not built).
pub fn mana_choices(b: &Body) -> Result<Option<Vec<(Body, u8)>>, Refusal> {
    let all = crate::walk::all(&b.effects);
    let choices: Vec<_> = all
        .iter()
        .filter(|e| matches!(e, Effect::AddManaChoice { .. }))
        .copied()
        .collect();
    let Some(Effect::AddManaChoice {
        colours,
        amount,
        identity,
    }) = choices.first().copied()
    else {
        return Ok(None);
    };
    if choices.len() == 2
        && let Some(split) = if_branch_mana_choices(b)?
    {
        return Ok(Some(split));
    }
    if choices.len() > 1 {
        return Err("engine:two mana choices".into());
    }
    let Some(i) = b
        .effects
        .iter()
        .position(|e| matches!(e, Effect::AddManaChoice { .. }))
    else {
        return Err("engine:mana choice outside an ability".into());
    };
    if colours.len() > ABILITIES {
        return Err("engine:ability count".into());
    }
    let mut out = Vec::with_capacity(colours.len());
    for &m in colours {
        let mut one = b.clone();
        if let Some(e) = one.effects.get_mut(i) {
            *e = Effect::AddMana(vec![(m, *amount)]);
        }
        let bit = if *identity { crate::cmdr::bit(m) } else { 0 };
        out.push((one, bit));
    }
    Ok(Some(out))
}
