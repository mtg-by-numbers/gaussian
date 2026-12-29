//! `gx-compile::routine::mana_choices`: splitting a mana-choice body into one
//! activated ability per mana type (CR 106.1, 605.1a).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::mana::{ManaMore, Only};

use crate::layout::MAX_ABILITIES as ABILITIES;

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

/// Whether `e` is a restricted production with a single `Mana::Any` entry, or
/// a counted production of `Mana::Any` (one colour for the whole count), that
/// splits into one ability per colour (CR 106.1, 605.1a). Multiple
/// `Mana::Any` entries represent per-unit choices ("in any combination of
/// colours") and compile in-place via `CHOOSE_VALUE` inside `routine::mana`.
fn is_any(e: &Effect) -> bool {
    match e {
        Effect::AddManaMore(x) => x.mana.iter().filter(|(m, _)| *m == Mana::Any).count() == 1,
        Effect::AddManaCounted { mana, .. } => *mana == Mana::Any,
        // One unit of the commander's identity with a rider (CR 106.6, 903.4f).
        Effect::AddManaWhenSpent(x) => x.identity && x.mana == [(Mana::Any, 1)],
        _ => false,
    }
}

/// The bodies a restricted or counted production of one mana of any colour
/// (`Mana::Any`, CR 106.1) splits into: one per colour in W U B R G order,
/// each the same restriction (CR 106.6), so the colour is the choice of an
/// ability (CR 605.1a). None for a body with none; refused for two, or one
/// nested in another effect, as [`mana_choices`] refuses them.
fn any_colour(b: &Body) -> Result<Option<Vec<(Body, u8)>>, Refusal> {
    let n = crate::walk::all(&b.effects)
        .iter()
        .filter(|e| is_any(e))
        .count();
    if n == 0 {
        return Ok(None);
    }
    if n > 1 {
        return Err("engine:two mana choices".into());
    }
    let Some(i) = b.effects.iter().position(is_any) else {
        return Err("engine:mana choice outside an ability".into());
    };
    let mut out = Vec::with_capacity(5);
    let five = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];
    let counted = matches!(b.effects.get(i), Some(Effect::AddManaCounted { .. }));
    let first_only = if counted {
        "mana-counted-colour-first-only"
    } else {
        "mana-any-colour-first-only"
    };
    let n = if crate::toggle::on(first_only) {
        1
    } else {
        five.len()
    };
    for &m in five.iter().take(n) {
        let mut one = b.clone();
        let mut bit = 0;
        match one.effects.get_mut(i) {
            Some(Effect::AddManaMore(x)) => {
                for (t, _) in x.mana.iter_mut().filter(|(t, _)| *t == Mana::Any) {
                    *t = m;
                }
            }
            Some(Effect::AddManaCounted { mana, .. }) => *mana = m,
            // Only the colours of the commander's identity (CR 903.4f).
            Some(Effect::AddManaWhenSpent(x)) => {
                x.mana = vec![(m, 1)];
                bit = crate::cmdr::bit(m);
            }
            _ => {}
        }
        out.push((one, bit));
    }
    Ok(Some(out))
}

/// Whether `e` is a choice among bundles of mana: every arm one `AddMana`
/// (what the front lowers "two of A, one each of A and B, or two of B" to), or every arm one
/// counted amount or one amount with a use ("choose a color, add that much mana of that color").
fn bundle_arms(e: &Effect) -> Option<&[Vec<Effect>]> {
    let Effect::ChooseAmong(arms) = e else {
        return None;
    };
    let all = arms.len() > 1
        && arms.iter().all(|a| {
            matches!(
                a.as_slice(),
                [Effect::AddMana(_) | Effect::AddManaCounted { .. } | Effect::AddManaMore(_)]
            )
        });
    all.then_some(arms.as_slice())
}

/// The bodies a top-level choice among bundles of mana splits into: one per
/// arm in arm order, the choice replaced by that arm's `AddMana`, so the
/// player chooses the bundle by choosing the ability (CR 106.1, 605.1a). None
/// for a body with none.
fn bundles(b: &Body) -> Result<Option<Vec<(Body, u8)>>, Refusal> {
    let mut at = b
        .effects
        .iter()
        .enumerate()
        .filter(|(_, e)| bundle_arms(e).is_some());
    let (Some((i, e)), None) = (at.next(), at.next()) else {
        return Ok(None);
    };
    let arms = bundle_arms(e).unwrap_or_default();
    if arms.len() > ABILITIES {
        return Err("engine:ability count".into());
    }
    let n = if crate::toggle::on("mana-bundle-first-only") {
        1
    } else {
        arms.len()
    };
    let mut out = Vec::with_capacity(n);
    for arm in arms.iter().take(n) {
        let mut one = b.clone();
        if let Some(slot) = one.effects.get_mut(i)
            && let [only] = arm.as_slice()
        {
            *slot = only.clone();
        }
        out.push((one, 0));
    }
    Ok(Some(out))
}

/// The place of the choice or count under a restriction in `b`, `b` without the restriction, and the restriction
/// (CR 106.6); `None` for a body with no such production.
fn restricted(b: &Body) -> Option<(usize, Body, &Only)> {
    let (i, made, only) = b.effects.iter().enumerate().find_map(|(i, e)| match e {
        Effect::AddManaOnly(made, only) => Some((i, made, only)),
        _ => None,
    })?;
    let mut plain = b.clone();
    *plain.effects.get_mut(i)? = (**made).clone();
    Some((i, plain, only))
}

/// The production `made` under the restriction `only`.
fn under(made: Effect, only: &Only) -> Effect {
    match made {
        Effect::AddMana(mana) => Effect::AddManaMore(Box::new(ManaMore {
            mana,
            only: Some(only.clone()),
        })),
        made => Effect::AddManaOnly(Box::new(made), Box::new(only.clone())),
    }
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
    if let Some((i, plain, only)) = restricted(b) {
        let mut split = mana_choices(&plain)?;
        for (one, _) in split.iter_mut().flatten() {
            if let Some(e) = one.effects.get_mut(i) {
                *e = under(e.clone(), only);
            }
        }
        return Ok(split);
    }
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
        return match bundles(b)? {
            Some(v) => Ok(Some(v)),
            None => any_colour(b),
        };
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
