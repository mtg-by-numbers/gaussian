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
//! several`), a set of players (`engine:token controller`) and what
//! [`token_entry`] refuses. A copy may enter attached, attacking or blocking.
//! Every other `CreateTokens` answers `None`, which keeps the shared lowering.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{card_type, number, obj_ref, player_set, supertype};
use crate::lower::{args, kind, token_entry, Refusal};
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::effect::{Effect, KEPT, Pick};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::tokens::{CopyEach, CopyExcept, CopyTokens};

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
    if plain == Some("Changeling")
        || matches!(
            super::m1p_kw::ability(w),
            Some(Ok(Ability::Keyword(Keyword::Changeling)))
        )
    {
        // Wrong lowering (scenario mutant `CopyExceptDropsChangeling`, CR 707.9a, 702.73a).
        if !crate::toggle::on("copy-except-drops-changeling") {
            out.add_keywords.push(Keyword::Changeling);
        }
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

/// Adds the ability `w` that the copy has if it is a creature (CR 707.9f): a keyword, and the only one.
pub(crate) fn if_creature(w: &Value, out: &mut CopyExcept) -> Result<(), Refusal> {
    let bare = out.add_keywords.is_empty() && out.add_abilities.is_empty();
    add_ability(w, out)?;
    if !bare || out.add_keywords.len() != 1 {
        return Err("CopyException::AddAbilities".into());
    }
    out.if_creature = true;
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
            // CR 707.9b, 202.3a: "it has no mana cost".
            "RemoveManaCost" if !out.no_mana_cost => out.no_mana_cost = true,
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
    ..Hooks::NONE
};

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
        let of = each.get("objects").unwrap_or(&Value::Null);
        return Some(copy_all(tokens, (of, each), a));
    }
    let copy = recipe.get("Copy")?;
    // CR 607.2a, 707.2: "the exiled card", each card exiled with this.
    if let Some(all) = copy.get("object").and_then(crate::lower::filter::linked_one) {
        // Wrong lowering (scenario mutant): the copy is without the exceptions.
        let plain = crate::toggle::on("exiled-card-copied-plainly");
        return Some(copy_all(tokens, (all, if plain { &Value::Null } else { copy }), a));
    }
    Some((|| {
        if tokens.len() != 1 {
            return Err("engine:token several".into());
        }
        let except = except(copy.get("exceptions").unwrap_or(&Value::Null))?;
        let entry = token_entry::read(a)?;
        let (who, seats) = crate::lower::tokens::makers(a.get("players").unwrap_or(&Value::Null))?;
        // One set of tokens that enter so is one player's.
        if entry.state.is_some() && seats.is_some() {
            return Err("engine:token controller".into());
        }
        let amount = tokens.first().and_then(|t| t.get("amount"));
        let count = number(amount.unwrap_or(&Value::Null))?;
        let of = obj_ref(copy.get("object").unwrap_or(&Value::Null))?;
        let made = Box::new(CopyTokens {
            count,
            who,
            of,
            except,
            tapped: entry.tapped,
        });
        let mut out =
            crate::lower::tokens::by_makers(seats, vec![entry.of(Effect::CreateTokenCopies(made))]);
        out.pop().ok_or_else(|| "engine:token several".into())
    })())
}

/// `CreateTokens` whose one recipe is a `CopyOne`, "a copy of a creature you control": its controller
/// picks the permanent as the ability resolves, which is no target (CR 608.2d), then the copy is made
/// (CR 707.2). `Picked(u8::MAX)` is the pick just made, forgotten after. `None` for any other recipe.
pub(crate) fn copy_one(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let [t] = a.get("tokens")?.arr()? else {
        return None;
    };
    let one = t.get("recipe")?.get("CopyOne")?;
    let chosen = || {
        let from = one.get("objects").unwrap_or(&Value::Null);
        let who = match player_set(a.get("players").unwrap_or(&Value::Null))? {
            PlayerSet::One(who @ PlayerRef::You) => who,
            _ => return Err("engine:token controller".into()),
        };
        if t.get("words").and_then(Value::str) != Some("CreatingEffect") {
            return Err(crate::lower::shape("token copy words"));
        }
        let (pick, of) = match crate::lower::ability::unions::chosen_of(from)? {
            Some(set) => (Effect::ChoosePermanent(who, set), ObjRef::Picked(u8::MAX)),
            None => (one_exiled(who, crate::lower::filter::set(from)?)?, ObjRef::Moved(PICKED)),
        };
        let entry = token_entry::read(a)?;
        let made = Effect::CreateTokenCopies(Box::new(CopyTokens {
            count: number(t.get("amount").unwrap_or(&Value::Null))?,
            who,
            of,
            except: except(one.get("exceptions").unwrap_or(&Value::Null))?,
            tapped: entry.tapped,
        }));
        Ok(vec![pick, entry.of(made)])
    };
    Some(chosen())
}

/// The id of the card [`one_exiled`] picks.
const PICKED: u8 = KEPT + 62;

/// "A card exiled with this", or "one of them" from a trigger's event group: `who` picks one of
/// them as the ability resolves (CR 608.2d, 607.2a, 603.2c).
fn one_exiled(who: PlayerRef, from: ObjSet) -> Result<Effect, Refusal> {
    let mut from = from;
    match &mut from {
        ObjSet::Zone {
            zone: Zone::Exile,
            filter,
            ..
        } => {
            // Wrong lowering (scenario mutant): any card in exile may be copied.
            if crate::toggle::on("copy-of-any-exiled-card") {
                *filter = gx_ir::filter::Filter::Any;
            }
        }
        ObjSet::EventGroup => {}
        _ => return Err("engine:token copy chosen elsewhere".into()),
    }
    Ok(Effect::Pick(Box::new(Pick {
        by: who,
        from,
        also: Vec::new(),
        share: gx_ir::effect::Share::Apart,
        whole: None,
        n: Some(gx_ir::value::Value::Fixed(1)),
        up_to: false,
        at_random: false,
        rule: None,
        keep: PICKED,
        rest: None,
        each: None,
        pile: false,
        votes: false,
    })))
}

/// `CreateTokens` of one copy of each member of the set `of`, with the exceptions of `recipe` (CR 707.2, 608.2f).
fn copy_all(tokens: &[Value], (of, recipe): (&Value, &Value), a: &Value) -> Result<Effect, Refusal> {
    if tokens.len() != 1 {
        return Err("engine:token several".into());
    }
    let entry = token_entry::read(a)?;
    let PlayerSet::One(who) = player_set(a.get("players").unwrap_or(&Value::Null))? else {
        return Err("engine:token controller".into());
    };
    let amount = tokens.first().and_then(|t| t.get("amount"));
    if !matches!(number(amount.unwrap_or(&Value::Null))?, gx_ir::value::Value::Fixed(1)) {
        return Err("engine:token copy each amount".into());
    }
    Ok(entry.of(Effect::CreateTokenCopiesEach(Box::new(CopyEach {
        who,
        of: crate::lower::filter::set(of)?,
        except: except(recipe.get("exceptions").unwrap_or(&Value::Null))?,
        tapped: entry.tapped,
    }))))
}
