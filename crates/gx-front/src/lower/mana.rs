//! `gx-front::lower::mana`: the mana lowering family: mana productions beyond the fixed ones, and restrictions on spending mana (CR 106.1, 106.6, 106.6a).
//!
//! [`production`] lowers a repeated production ("add three mana of any one
//! colour", "add two mana in any combination of colours") when its count is
//! a constant: one type, or one choice of type made once for all the units
//! (`Once`), is the existing `AddMana` or `AddManaChoice` with the product
//! as its amount (CR 106.1, 106.4). A choice made for each unit
//! (`EachUnit`) needs one choice per unit and is refused `shape:mana each unit`;
//! a count that is not a constant is refused `shape:mana repeat amount`.
//!
//! [`restriction`] lowers a fixed production of colourless mana that may be
//! spent only to cast spells of a card type or to activate abilities of
//! sources of one (CR 106.6, 106.6a) to `AddManaMore`; the restriction is the
//! closed set of `gx_ir::mana::Use`, the corpus's most printed kinds. A
//! restriction outside it, riders on spending (`shape:mana when spent`),
//! mana that lasts past its step (`shape:mana persists`), mana of a colour
//! or a choice with a restriction, are each refused by their own name.
//!
//! Bumps [`VERSION`] (only its own: the cache key hashes every family's,
//! `super::families::key`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{number, player_set};
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::effect::{Effect, Mana};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::mana::{ManaMore, Use};
use gx_ir::value::Value as Num;

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "ManaProduction::Repeat",
    "ManaChoiceTiming::Once",
    "ManaChoiceTiming::EachUnit",
    "ManaUse::CastSpell",
    "ManaUse::ActivateAbility",
    "ManaUse::Either",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "mana/1";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// A production's parts: fixed amounts per type, or one choice of type.
enum Prod {
    Fixed(Vec<(Mana, u8)>),
    Choice(Vec<Mana>, u8),
}

/// One `Amount` of a mana type: its type and its constant count.
fn amount(x: &Value) -> Result<(Mana, u8), Refusal> {
    let am = x.get("Amount").ok_or_else(|| shape("mana production"))?;
    let n = match number(field(am, "amount"))? {
        Num::Fixed(n) => u8::try_from(n).map_err(|_| shape("mana amount"))?,
        _ => return Err(shape("mana amount")),
    };
    let c = super::ability::mana(am.get("color").and_then(Value::str))
        .ok_or_else(|| shape("mana colour"))?;
    Ok((c, n))
}

/// The count of a `Repeat`, a constant of 1 to 255.
fn count(r: &Value) -> Result<u8, Refusal> {
    match number(field(r, "amount")) {
        Ok(Num::Fixed(n)) => u8::try_from(n)
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| shape("mana repeat amount")),
        _ => Err(shape("mana repeat amount")),
    }
}

/// A production of one type or a choice of types, its units scaled by
/// `times` (the count of a `Repeat` made once, CR 106.4).
fn prod(m: &Value, times: u8) -> Result<Prod, Refusal> {
    let scale = |n: u8| n.checked_mul(times).ok_or_else(|| shape("mana amount"));
    if m.get("Amount").is_some() {
        let (c, n) = amount(m)?;
        return Ok(Prod::Fixed(vec![(c, scale(n)?)]));
    }
    if let Some(xs) = m.get("All").and_then(Value::arr) {
        let mut out = Vec::new();
        for x in xs {
            let (c, n) = amount(x)?;
            out.push((c, scale(n)?));
        }
        return Ok(Prod::Fixed(out));
    }
    if let Some(xs) = m.get("ChooseOne").and_then(Value::arr) {
        let alts = xs.iter().map(amount).collect::<Result<Vec<_>, _>>()?;
        let n = alts.first().map_or(0, |a| a.1);
        if alts.len() < 2 || alts.iter().any(|a| a.1 != n) {
            return Err(shape("mana choice"));
        }
        let mut colours: Vec<Mana> = alts.into_iter().map(|a| a.0).collect();
        colours.sort_unstable();
        colours.dedup();
        return Ok(Prod::Choice(colours, scale(n)?));
    }
    if let Some(r) = m.get("Repeat") {
        return repeat(r, times);
    }
    Err(shape("mana production"))
}

/// A `Repeat` (CR 106.1): its production made `count` times, the choice of a
/// type, if any, made once.
fn repeat(r: &Value, times: u8) -> Result<Prod, Refusal> {
    let n = count(r)?;
    let once = match r.get("choice").and_then(Value::str) {
        Some("Once") => true,
        Some("EachUnit") => false,
        _ => return Err(shape("mana repeat choice")),
    };
    let times = n.checked_mul(times).ok_or_else(|| shape("mana amount"))?;
    let p = prod(field(r, "production"), times)?;
    // A choice for each unit is one choice per unit (CR 106.1): not one
    // ability per type, so the compile cannot build it.
    if matches!(p, Prod::Choice(..)) && !once && n > 1 {
        return Err(shape("mana each unit"));
    }
    Ok(p)
}

/// The effect a `ManaProduction` `m` that no other arm takes lowers to, or `None` for today's `ManaProduction::` refusal (`add_mana`, before the commander-identity family).
pub fn production(m: &Value) -> Option<Result<Effect, Refusal>> {
    let r = m.get("Repeat")?;
    Some(repeat(r, 1).map(|p| match p {
        Prod::Fixed(v) => Effect::AddMana(v),
        Prod::Choice(colours, amount) => Effect::AddManaChoice {
            colours,
            amount,
            identity: false,
        },
    }))
}

/// A `CardType` name as the use it names, when the set has one.
fn card_type(name: &str) -> Option<Use> {
    Some(match name {
        "Creature" => Use::Creature,
        "Artifact" => Use::Artifact,
        "Planeswalker" => Use::Planeswalker,
        "Land" => Use::Land,
        _ => return None,
    })
}

/// A filter of spells or sources as a use of the closed set.
fn filter_use(f: &Value) -> Result<Use, Refusal> {
    let out = match kind(f) {
        Some("Any") => Some(Use::Any),
        Some("CardType") => args(f).str().and_then(card_type),
        Some("Not") if kind(args(f)) == Some("CardType") => {
            (args(args(f)).str() == Some("Creature")).then_some(Use::NonCreature)
        }
        Some("AnyOf") => {
            let names: Vec<&str> = args(f)
                .arr()
                .unwrap_or(&[])
                .iter()
                .filter(|x| kind(x) == Some("CardType"))
                .filter_map(|x| args(x).str())
                .collect();
            let both = names.len() == 2 && names.contains(&"Instant") && names.contains(&"Sorcery");
            both.then_some(Use::InstantOrSorcery)
        }
        _ => None,
    };
    out.ok_or_else(|| shape("mana restriction filter"))
}

/// The (spell, ability) uses one restriction clause allows.
fn clause(c: &Value, spell: &mut Use, ability: &mut Use) -> Result<(), Refusal> {
    let Some([(k, a)]) = c.obj() else {
        return Err(shape("mana restriction"));
    };
    let (slot, u) = match k.as_str() {
        "CastSpell" => (&mut *spell, filter_use(a)?),
        "ActivateAbility" => (&mut *ability, filter_use(field(a, "sources"))?),
        "Persists" => return Err(shape("mana persists")),
        "WhenSpent" | "SpentOn" | "SpentGives" => return Err(shape("mana when spent")),
        "SpendAs" => return Err(shape("spend as")),
        "Purpose" => return Err(shape("mana purpose")),
        "Not" => return Err(shape("mana restriction not")),
        _ => return Err(shape("mana restriction")),
    };
    // Two clauses of one kind are a union the set has no member for.
    if *slot != Use::None {
        return Err(shape("mana restriction"));
    }
    *slot = u;
    Ok(())
}

/// The effect an `AddMana` operation's arguments `a` with a non-null `restriction` (`ManaUse`, `SpendAs`) lower to, or `None` for today's `shape:add mana` refusal (`add_mana`).
pub fn restriction(a: &Value) -> Option<Result<Effect, Refusal>> {
    // Only the controller's own mana (CR 106.3); else today's refusal.
    if !matches!(
        player_set(field(a, "players")),
        Ok(PlayerSet::One(PlayerRef::You))
    ) {
        return None;
    }
    let r = field(a, "restriction");
    // A restriction of no kind this family knows keeps today's refusal.
    let known = [
        "CastSpell",
        "ActivateAbility",
        "Either",
        "Persists",
        "WhenSpent",
        "SpentOn",
        "SpentGives",
        "SpendAs",
        "Purpose",
        "Not",
    ];
    if r.obj()
        .and_then(<[_]>::first)
        .is_none_or(|(k, _)| !known.contains(&k.as_str()))
    {
        return None;
    }
    let (mut spell, mut ability) = (Use::None, Use::None);
    let clauses = match r.get("Either").and_then(Value::arr) {
        Some(cs) => cs,
        None => std::slice::from_ref(r),
    };
    let lowered = clauses
        .iter()
        .try_for_each(|c| clause(c, &mut spell, &mut ability))
        .and_then(|()| mana_of(field(a, "mana")))
        .and_then(|mana| {
            // Nothing allowed is mana no spell or ability could use.
            if spell == Use::None && ability == Use::None {
                return Err(shape("mana restriction"));
            }
            Ok(Effect::AddManaMore(Box::new(ManaMore {
                mana,
                spell,
                ability,
            })))
        });
    Some(lowered)
}

/// Lower an `AddMana` operation's arguments (`super::ability::effect`).
pub(super) fn add_mana(a: &Value) -> Result<Effect, Refusal> {
    if !matches!(
        player_set(field(a, "players"))?,
        PlayerSet::One(PlayerRef::You)
    ) || !null(a.get("restriction"))
    {
        // A restriction on spending the mana: the mana family, else today's
        // refusal.
        if !null(a.get("restriction"))
            && let Some(r) = restriction(a)
        {
            return r;
        }
        return Err(shape("add mana"));
    }
    let m = field(a, "mana");
    let one = |x: &Value| -> Result<(Mana, u8), Refusal> {
        let am = x.get("Amount").ok_or_else(|| shape("mana production"))?;
        let n = match number(field(am, "amount"))? {
            Num::Fixed(n) => u8::try_from(n).map_err(|_| shape("mana amount"))?,
            _ => return Err(shape("mana amount")),
        };
        let c = super::ability::mana(am.get("color").and_then(Value::str))
            .ok_or_else(|| shape("mana colour"))?;
        Ok((c, n))
    };
    let list = if m.get("Amount").is_some() {
        vec![one(m)?]
    } else if let Some(xs) = m.get("All").and_then(Value::arr) {
        xs.iter().map(one).collect::<Result<_, _>>()?
    } else if let Some(xs) = m.get("ChooseOne").and_then(Value::arr) {
        // CR 106.1, 106.4: one type among several, each the same amount.
        let alts = xs.iter().map(one).collect::<Result<Vec<_>, _>>()?;
        let amount = alts.first().map_or(0, |a| a.1);
        if alts.iter().any(|a| a.1 != amount) {
            return Err(shape("mana choice"));
        }
        let mut colours: Vec<Mana> = alts.into_iter().map(|a| a.0).collect();
        colours.sort_unstable();
        colours.dedup();
        if amount == 0 || colours.len() < 2 {
            return Err(shape("mana choice"));
        }
        return Ok(Effect::AddManaChoice {
            colours,
            amount,
            identity: false,
        });
    } else {
        if let Some(r) = production(m).or_else(|| super::cmdr::mana(m)) {
            return r;
        }
        return Err(format!(
            "ManaProduction::{}",
            m.obj()
                .and_then(|o| o.first())
                .map_or("?", |(k, _)| k.as_str())
        ));
    };
    Ok(Effect::AddMana(list))
}

/// The colourless units a restricted production adds; a colour or a choice
/// is refused (a colour is a printed symbol, which a card's colour identity
/// reads, CR 903.4, and the identity reads no `AddManaMore` yet).
fn mana_of(m: &Value) -> Result<Vec<(Mana, u8)>, Refusal> {
    match prod(m, 1)? {
        Prod::Choice(..) => Err(shape("mana restricted choice")),
        Prod::Fixed(v) if v.iter().any(|(c, _)| *c != Mana::C) => {
            Err(shape("mana restricted colour"))
        }
        Prod::Fixed(v) => Ok(v),
    }
}
