//! `gx-front::lower::lanes::m1p_copytok`: the M1P-6 lane's lowering, token
//! copies of an object (CR 707.2, 701.7a).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `CreateTokens` of one `Copy { object, exceptions }` recipe, one player, plain or tapped entry | `Effect::CreateTokenCopies { count, who, of, except, tapped }` | 707.2, 701.7a, 111.2 |
//! | `CreateTokens` of one `CopyEach { objects, exceptions }` recipe, amount 1 | `Effect::CreateTokenCopiesEach { who, of, except, tapped }` | 707.2, 701.7a, 608.2f |
//!
//! | Exception | `CopyExcept` field | CR |
//! |---|---|---|
//! | `SetPowerToughness` of two constants | `set_pt` | 707.9b |
//! | `Colors { mode: Set, colors: Listed }` | `set_colours` | 707.9b, 202.2f |
//! | `Colors { mode: Add, colors: Listed }` | `add_colours` | 707.9b |
//! | `Subtypes { Replace: { kind: subtypes } }` ("it's a Vehicle artifact") | `add_subtypes`, `subtypes_only` | 707.9b, 205.1a |
//! | `SetTypes { card_types: [Creature], subtypes }` ("it's a Zombie") | `add_subtypes`, `subtypes_only` | 707.9b, 205.1a |
//! | `SetCardTypes` ("it loses all other card types") | `add_types`, `types_only` | 707.9b, 205.1a |
//! | `AddSupertypes` | `add_supertypes` | 707.9b, 205.4 |
//! | `Subtypes { Add }` (four at most) | `add_subtypes` | 707.9b |
//! | `AddCardTypes` | `add_types` | 707.9b |
//! | `RemoveSupertypes` | `remove_supertypes` | 707.9b |
//! | `AddAbilities` of plain keywords | `add_keywords` | 707.9a |
//! | `AddAbilities` of any other ability that an effect may give ([`crate::lower::grant`]) | `add_abilities` | 707.9a, 113.10 |
//! | `AddCurrentAbility` ("it has this ability") | `this_ability` | 707.9a |
//! | `SetName` | `name` | 707.9b, 201.2 |
//!
//! The count lowers as any token count does (a constant, X, a count), so a
//! kicked "create five of those tokens instead" is the kicked branch's own
//! constant. Refused by name: any other exception (`CopyException::<kind>`:
//! `RemoveManaCost`, a computed size), several recipes (`engine:token
//! several`), a set of players (`engine:token controller`) and any entry
//! state, counters or controller (`engine:token entry`; "tapped" is allowed).
//! Every other `CreateTokens` answers `None`, which keeps the shared lowering.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{card_type, number, obj_ref, player_set, supertype};
use crate::lower::{args, empty, kind, null, Refusal};
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerSet;
use gx_ir::keyword::Keyword;
use gx_ir::tokens::{CopyEach, CopyExcept, CopyTokens};

/// The parser kinds this lane lowers (joined to `lower::lowered`): a card
/// whose copy carries an exception refuses by the exception's kind.
pub const KINDS: &[&str] = &[
    "TokenRecipe::Copy",
    "TokenRecipe::CopyEach",
    "CopyException::SetPowerToughness",
    "CopyException::Colors",
    "CopyException::Subtypes",
    "CopyException::SetTypes",
    "CopyException::AddCardTypes",
    "CopyException::SetCardTypes",
    "CopyException::AddSupertypes",
    "CopyException::RemoveSupertypes",
    "CopyException::AddAbilities",
    "CopyException::AddCurrentAbility",
    "CopyException::SetName",
    "CopyColors::Listed",
];

/// The names of an exception's list argument.
fn names(v: &Value) -> Option<Vec<&str>> {
    v.arr()?.iter().map(Value::str).collect()
}

/// One constant size of a "base power and toughness" exception.
fn size(v: Option<&Value>) -> Option<i16> {
    let v = v.filter(|v| kind(v) == Some("Constant"))?;
    i16::try_from(args(v).int()?).ok()
}

/// The colours of a `Colors { mode, colors: Listed }` exception: the only ones (`Set`) or added ones (`Add`).
fn colours(a: &Value, mode: &str) -> Option<Vec<gx_ir::filter::Colour>> {
    let c = a.get("colors")?;
    if a.get("mode").and_then(Value::str) != Some(mode) || kind(c) != Some("Listed") {
        return None;
    }
    names(args(c))?.into_iter().map(crate::lower::filter::colour).collect()
}

/// The creature types of a `SetTypes { card_types: [Creature], subtypes }` exception.
fn creature_types(a: &Value) -> Option<Vec<String>> {
    (names(a.get("card_types")?)? == ["Creature"]).then(|| subtypes(a.get("subtypes")?))?
}

/// The one to four subtypes of a list.
fn subtypes(l: &Value) -> Option<Vec<String>> {
    let add = names(l)?;
    (1..=4).contains(&add.len()).then(|| add.into_iter().map(str::to_owned).collect())
}

/// Adds the ability `w` of an `AddAbilities` exception to `out`: a plain keyword as its bit, any
/// other as an effect that gives it reads it (CR 113.10, 707.9a).
fn add_ability(w: &Value, out: &mut CopyExcept) -> Result<(), Refusal> {
    let plain = (kind(w) == Some("Keyword"))
        .then(|| kind(crate::lower::ability::keyword_node(args(w))))
        .flatten();
    if let Some(k) = plain.and_then(Keyword::of) {
        out.add_keywords.push(k);
        return Ok(());
    }
    if let Some(Ok(Ability::Keyword(Keyword::Changeling))) = super::m1p_kw::ability(w) {
        out.add_keywords.push(Keyword::Changeling);
        return Ok(());
    }
    let given = Value::Obj(vec![
        ("args".to_owned(), w.clone()),
        ("kind".to_owned(), Value::Str("GrantAbility".to_owned())),
    ]);
    let since = crate::fields::mark();
    for c in crate::lower::grant::expand(&given, crate::lower::statics::change)? {
        let Change::GrantAbility(a) = c else {
            return Err("CopyException::AddAbilities".into());
        };
        out.add_abilities.push(*a);
    }
    crate::fields::read_rewritten(since, w, args(&given));
    Ok(())
}

/// The exception `k` of card types, subtypes or supertypes, as the fields it fills; `None` for any other and
/// for a second one that fills the same field.
fn types(k: &str, a: &Value, out: &mut CopyExcept) -> Option<()> {
    let card_types = |free: bool| free.then(|| list(a, card_type)).flatten();
    match k {
        "Subtypes" if out.add_subtypes.is_empty() && a.get("Replace").is_some() => {
            // The one kind whose subtypes the exception names the only ones of.
            let of = a.get("Replace")?;
            let [(kind, _)] = of.obj()? else { return None };
            card_type(kind).ok()?;
            out.add_subtypes = subtypes(of.get(kind)?)?;
            out.subtypes_only = true;
        }
        "Subtypes" if !out.subtypes_only => {
            out.add_subtypes.extend(subtypes(a.get("Add")?)?);
            return (out.add_subtypes.len() <= 4).then_some(());
        }
        "SetTypes" if out.add_subtypes.is_empty() => {
            out.add_subtypes = creature_types(a)?;
            out.subtypes_only = true;
        }
        "AddCardTypes" => out.add_types = card_types(out.add_types.is_empty())?,
        "SetCardTypes" => {
            out.add_types = card_types(out.add_types.is_empty())?;
            out.types_only = true;
        }
        "RemoveSupertypes" if out.remove_supertypes.is_empty() => out.remove_supertypes = list(a, supertype)?,
        "AddSupertypes" if out.add_supertypes.is_empty() => out.add_supertypes = list(a, supertype)?,
        _ => return None,
    }
    Some(())
}

/// The names of an exception's list, each read by `of`; an empty list is none.
fn list<T>(a: &Value, of: fn(&str) -> Result<T, Refusal>) -> Option<Vec<T>> {
    let t = names(a).filter(|t| !t.is_empty())?;
    t.into_iter().map(|n| of(n).ok()).collect()
}

/// The copy exceptions of one recipe or of one "enters as a copy", as the template fields they fill (CR
/// 707.9b). Each field is set at most once; any other shape refuses by kind.
pub(crate) fn except(list: &Value) -> Result<CopyExcept, Refusal> {
    let mut out = CopyExcept::default();
    for x in list.arr().unwrap_or(&[]) {
        let k = kind(x).unwrap_or("?");
        let a = args(x);
        let no = || format!("CopyException::{k}");
        match k {
            "SetPowerToughness" if out.set_pt.is_none() => {
                let (p, t) = (size(a.get("power")), size(a.get("toughness")));
                out.set_pt = Some(p.zip(t).ok_or_else(no)?);
            }
            "Colors" if out.set_colours.is_none() && out.add_colours.is_empty() => {
                match colours(a, "Set") {
                    Some(c) => out.set_colours = Some(c),
                    None => out.add_colours = colours(a, "Add").filter(|c| !c.is_empty()).ok_or_else(no)?,
                }
            }
            "AddAbilities" => {
                let l = a.arr().filter(|l| !l.is_empty()).ok_or_else(no)?;
                l.iter().try_for_each(|w| add_ability(w, &mut out))?;
            }
            "AddCurrentAbility" => out.this_ability = true,
            "SetName" if out.name.is_none() => {
                let n = args(x).str().filter(|n| !n.is_empty()).ok_or_else(no)?;
                out.name = Some(n.to_owned());
            }
            _ => types(k, a, &mut out).ok_or_else(no)?,
        }
    }
    Ok(out)
}

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether `sel` chooses `Exactly(Constant(1))` object.
fn exactly_one(sel: &Value) -> bool {
    sel.get("choose")
        .and_then(|c| c.get("Exactly"))
        .filter(|x| kind(x) == Some("Constant"))
        .and_then(|x| args(x).int())
        == Some(1)
}

/// Whether activation cost part `part` moves exactly one object (CR 400.7j).
fn moves_one(part: &Value) -> bool {
    if let Some(m) = part.get("Move")
        && let Some([sel]) = m.get("selections").and_then(Value::arr)
    {
        return exactly_one(sel);
    }
    part.get("Sacrifice").is_some_and(exactly_one)
}

/// Whether `v` is a single-recipe `CreateTokens` copy of the one object cost
/// part `k` of `parts` moved (`CostObjects { Activation, After, Performed }`).
fn copy_performed(v: &Value, parts: &[Value]) -> bool {
    if kind(v) != Some("CreateTokens") {
        return false;
    }
    let Some([tok]) = args(v).get("tokens").and_then(Value::arr) else {
        return false;
    };
    let Some(obj) = tok.get("recipe").and_then(|r| r.get("Copy")).and_then(|c| c.get("object"))
    else {
        return false;
    };
    let Some(idx) = crate::lower::filter::paid_object(obj, ("After", "Performed")) else {
        return false;
    };
    let payment = args(obj)
        .get("objects")
        .and_then(|o| args(o).get("payment"))
        .and_then(Value::str);
    payment == Some("Activation") && parts.get(usize::from(idx)).is_some_and(moves_one)
}

/// Counts `(total, matched)` `CostObjectView::Performed` nodes inside `v`.
fn tally_performed(v: &Value, parts: &[Value], n: &mut [u32; 2]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally_performed(x, parts, n));
    }
    let Some(members) = v.obj() else { return };
    if kind(v) == Some("CostObjects")
        && args(v).get("view").and_then(Value::str) == Some("Performed")
    {
        n[0] += 1;
    }
    if copy_performed(v, parts) {
        n[1] += 1;
    }
    members
        .iter()
        .for_each(|(_, x)| tally_performed(x, parts, n));
}

/// Exempts `CostObjectView::Performed` strictly inside an `Activated` ability
/// whose every `Performed` node is a token copy of one object moved by a cost
/// part (CR 400.7j, 707.2).
fn exempt(a: &Value, k: &str) -> bool {
    if k != "CostObjectView::Performed" || kind(a) != Some("Activated") {
        return false;
    }
    let Some(parts) = args(a)
        .get("cost")
        .and_then(|c| c.get("parts"))
        .and_then(Value::arr)
    else {
        return false;
    };
    let mut n = [0; 2];
    tally_performed(a, parts, &mut n);
    n[0] > 0 && n[0] == n[1]
}

/// `CreateTokens` whose one recipe is a `Copy`; `None` for every other
/// operation and recipe.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateTokens" {
        return None;
    }
    let tokens = a.get("tokens")?.arr()?;
    let recipe = tokens.first()?.get("recipe")?;
    // CR 707.2: a copy's characteristics are the copied object's; the words
    // say only that the creating effect makes it.
    let words = || tokens.first().and_then(|t| t.get("words")).and_then(Value::str);
    if (recipe.get("Copy").is_some() || recipe.get("CopyEach").is_some())
        && words() != Some("CreatingEffect")
    {
        return Some(Err(crate::lower::shape("token copy words")));
    }
    if let Some(each) = recipe.get("CopyEach") {
        return Some(copy_each(tokens, each, a));
    }
    let copy = recipe.get("Copy")?;
    Some((|| {
        if tokens.len() != 1 {
            return Err("engine:token several".into());
        }
        let except = except(copy.get("exceptions").unwrap_or(&Value::Null))?;
        let e = a.get("entry").unwrap_or(&Value::Null);
        let at = match e.get("states").and_then(Value::arr) {
            None | Some([]) => None,
            Some([s]) if s.get("Attacking").and_then(Value::obj).is_some() => {
                Some(super::token_attacking::defender(s.get("Attacking").unwrap())?)
            }
            _ => return Err("engine:token entry".into()),
        };
        if !(null(e.get("controller")) && empty(e.get("counters"))) {
            return Err("engine:token entry".into());
        }
        let PlayerSet::One(who) = player_set(a.get("players").unwrap_or(&Value::Null))? else {
            return Err("engine:token controller".into());
        };
        let amount = tokens.first().and_then(|t| t.get("amount"));
        let count = number(amount.unwrap_or(&Value::Null))?;
        let of = obj_ref(copy.get("object").unwrap_or(&Value::Null))?;
        let made = Box::new(CopyTokens {
            count,
            who,
            of,
            except,
            tapped: matches!(e.get("tapped"), Some(Value::Bool(true))),
        });
        Ok(match at {
            None => Effect::CreateTokenCopies(made),
            Some(at) => Effect::CreateTokenCopiesAttacking(made, at),
        })
    })())
}

/// `CreateTokens` of one `CopyEach` recipe: one copy of each member of the set (CR 707.2, 608.2f).
fn copy_each(tokens: &[Value], each: &Value, a: &Value) -> Result<Effect, Refusal> {
    if tokens.len() != 1 {
        return Err("engine:token several".into());
    }
    let e = a.get("entry").unwrap_or(&Value::Null);
    if !(null(e.get("controller")) && empty(e.get("counters")) && empty(e.get("states"))) {
        return Err("engine:token entry".into());
    }
    let PlayerSet::One(who) = player_set(a.get("players").unwrap_or(&Value::Null))? else {
        return Err("engine:token controller".into());
    };
    let amount = tokens.first().and_then(|t| t.get("amount"));
    if !matches!(number(amount.unwrap_or(&Value::Null))?, gx_ir::value::Value::Fixed(1)) {
        return Err("engine:token copy each amount".into());
    }
    Ok(Effect::CreateTokenCopiesEach(Box::new(CopyEach {
        who,
        of: crate::lower::filter::set(each.get("objects").unwrap_or(&Value::Null))?,
        except: except(each.get("exceptions").unwrap_or(&Value::Null))?,
        tapped: matches!(e.get("tapped"), Some(Value::Bool(true))),
    })))
}
