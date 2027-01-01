//! `gx-front::lower::cda`: the cda lowering family: type, colour, size and ability changes (CR 604.3, 613.1d, 613.1e, 613.1f, 613.4a, 613.4b, 702.73a).
//!
//! [`change`] is asked for a `Change` no other arm takes, from a static
//! ability and from a continuous effect a resolution makes. It lowers
//! `AddCardType`, `SetCardTypes` and `ReplaceCardTypes` (layer 4), creature types (layer 4:
//! `Subtypes` adding a list or replacing the creature types with one, and
//! `AllCreatureTypes`), land types (layer 4: `Subtypes` replacing the land
//! types with a list, CR 205.3i, 305.7), `Colors` (layer 5), `SetBasePowerToughness` of
//! constants, both sides or one (layer 7b), and `RemoveAllAbilities` (layer 6) to a [`Cda`] with `cda`
//! false. [`size_count`] is asked for a `CharacteristicDefining` static
//! (CR 604.3) whose size is a count: base power and toughness each become
//! that count in layer 7a (CR 604.3a, 613.4a); a static whose only change
//! sets power alone to a count (a `*/N` card) lowers to
//! `CdaChange::SetPowerCount` (CR 208.2a, 604.3); one whose only change sets
//! its colours lowers to `CdaChange::Colors` ([`own_colours`], CR 604.3, 613.1e). `Keyword::Changeling`
//! (702.73a) is asked for by another seam, not this hook: see the handoff.
//!
//! Refused by name: a size that is not a constant (`shape:variable cda`: it
//! needs a value part) or is a count the front end cannot carry, a colour or
//! card type the tables lack (`CardType::*`), a colour list of another shape
//! (`shape:colours`) and a subtype edit of another shape
//! (`shape:creature types`, `shape:land types`). Removed types and artifact and
//! enchantment subtypes are [`edits`]'s. A `Subtypes` edit that clears a set or
//! replaces enchantment types refuses by its kind in the census
//! (`SubtypeEdit::Clear`, `SubtypeReplacement::Enchantment`).
//!
//! Every CDA lowered here and in the changeling and devoid lane reads its
//! `contributes_to_color_identity` flag ([`identity`], CR 903.4): a CDA that
//! sets a colour and does not contribute it refuses `shape:cda colour identity`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod edits;
pub(super) use edits::adds_for_becomes;

use super::filter::{card_type, colour, number, subtype};
use super::{Refusal, args, kind, presented, shape, statics};
use crate::json::Value;
use crate::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::cda::{Cda, CdaChange, Mode, Types};
use gx_ir::change::Change;
use gx_ir::filter::{CardType, ObjRef, PlayerRef, PlayerSet};
use gx_ir::flow::Measure;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value as Num;

fn variable() -> Refusal {
    shape("variable cda")
}

/// A constant size, or the refusal `shape:variable cda`.
fn constant(v: &Value) -> Result<i16, Refusal> {
    match kind(v) {
        Some("Constant") => args(v)
            .int()
            .and_then(|n| i16::try_from(n).ok())
            .ok_or_else(variable),
        _ => Err(variable()),
    }
}

fn mode(v: &Value) -> Result<Mode, Refusal> {
    match v.str() {
        Some("Set") => Ok(Mode::Set),
        Some("Add") => Ok(Mode::Add),
        other => Err(format!("ChangeMode::{}", other.unwrap_or("?"))),
    }
}

fn strings(v: &Value) -> Option<Vec<&str>> {
    v.arr()?.iter().map(Value::str).collect()
}

/// The subtypes one `Subtypes` edit `e` adds (`Add`, creature types) or
/// replaces (`Replace` of the creature types, CR 205.3m, or of the land types,
/// CR 205.3i, 305.7). An edit of any other subtype is [`edits::subtypes`]'s.
fn subtypes(e: &Value) -> Result<CdaChange, Refusal> {
    if let Some(x) = edits::subtypes(e) {
        return x;
    }
    if e.get("Clear").and_then(Value::str) == Some("Land") {
        return Ok(CdaChange::LandTypes {
            mode: Mode::Set,
            types: Vec::new(),
        });
    }
    if let Some(land) = e.get("Replace").and_then(|r| r.get("Land")) {
        let names = strings(land)
            .filter(|v| !v.is_empty())
            .ok_or_else(|| shape("land types"))?;
        return Ok(CdaChange::LandTypes {
            mode: Mode::Set,
            types: names.into_iter().map(|n| subtype(n).to_owned()).collect(),
        });
    }
    let (mode, list) = match (e.get("Add"), e.get("Replace").map(|r| r.get("Creature"))) {
        (Some(names), None) => (Mode::Add, Some(names)),
        // Wrong lowering (scenario mutant `BecomesTypeKeepsOthers`): "becomes a
        // <creature type>" adds the type, as the release read it to g0.22.0.
        (None, Some(names)) if crate::toggle::on("becomes-type-keeps-others") => (Mode::Add, names),
        (None, Some(names)) => (Mode::Set, names),
        _ => (Mode::Set, None),
    };
    match list.and_then(strings) {
        Some(names) => Ok(CdaChange::CreatureTypes {
            mode,
            set: Types::Listed(names.into_iter().map(|n| subtype(n).to_owned()).collect()),
        }),
        None => Err(shape("creature types")),
    }
}

/// "Every basic land type in addition to its other types" (CR 205.3i, 305.6, 305.7): one change
/// for as many types as a part holds, all of one static or effect.
pub(super) fn every_basic(a: &Value) -> Result<Vec<Change>, Refusal> {
    statics::check_keys(a, &["mode", "scope"])?;
    let word = |k| a.get(k).and_then(Value::str);
    if (word("mode"), word("scope")) != (Some("Add"), Some("Basic")) {
        return Err("Change::LandTypes".to_owned());
    }
    let mut lists = vec![&["Plains", "Island", "Swamp", "Mountain"][..], &["Forest"]];
    // Wrong lowering (scenario mutant): the types of the first part only.
    if crate::toggle::on("every-basic-land-type-but-one") {
        lists.pop();
    }
    Ok(lists
        .into_iter()
        .map(|names| {
            let types = names.iter().map(|n| (*n).to_owned()).collect();
            let change = CdaChange::LandTypes {
                mode: Mode::Add,
                types,
            };
            Change::Cda(Box::new(Cda { change, cda: false }))
        })
        .collect())
}

/// The colours of one `Colors` change.
fn colours(v: &Value) -> Result<Vec<gx_ir::filter::Colour>, Refusal> {
    let names = strings(v).ok_or_else(|| shape("colours"))?;
    names
        .into_iter()
        .map(|n| colour(n).ok_or_else(|| shape("colours")))
        .collect()
}

/// "It is the chosen creature type in addition" (CR 607.2, 613.1d, 205.3m), a
/// creature type added, or "becomes the creature type of your choice" (CR
/// 608.2d, 205.3m), the creature types set: the only `ChosenType`s the engine
/// reads.
fn chosen_type(a: &Value) -> Result<CdaChange, Refusal> {
    match (
        a.get("kind").and_then(Value::str),
        a.get("mode").and_then(Value::str),
    ) {
        (Some("CreatureType"), Some("Add")) => Ok(CdaChange::AddChosenType),
        (Some("CreatureType"), Some("Set")) => Ok(CdaChange::SetChosenType),
        (Some("LandType"), Some("Add")) => Ok(CdaChange::ChosenLandType(Mode::Add)),
        (Some("LandType"), Some("Set")) => Ok(CdaChange::ChosenLandType(Mode::Set)),
        _ => Err(shape("chosen type")),
    }
}

/// "Is the chosen color" / "is the chosen color in addition" (CR 105.3, 607.2d,
/// 613.1e): a static's read of the colour its source chose on entry.
fn chosen_color(a: &Value) -> Result<CdaChange, Refusal> {
    mode(a.get("mode").unwrap_or(&Value::Null)).map(CdaChange::ChosenColor)
}

fn lower(c: &Value) -> Option<Result<CdaChange, Refusal>> {
    let a = args(c);
    let get = |k| a.get(k).unwrap_or(&Value::Null);
    Some(match kind(c)? {
        // CR 205.4, 613.1d: "it becomes legendary" adds a supertype.
        "AddSupertype" => super::filter::supertype(a.str().unwrap_or("?"))
            .map(|s| CdaChange::AddSupertypes(vec![s])),
        "AddCardType" => card_type(a.str().unwrap_or("?")).map(|t| CdaChange::AddTypes(vec![t])),
        "SetCardTypes" | "ReplaceCardTypes" => strings(a)
            .ok_or_else(|| shape("card types"))
            .and_then(|v| v.into_iter().map(card_type).collect())
            .map(CdaChange::SetTypes),
        "Subtypes" => subtypes(a),
        // "Is every creature type" (CR 205.3m, 702.73a).
        "AllCreatureTypes" => Ok(CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: Types::All,
        }),
        "Colors" => mode(get("mode")).and_then(|mode| {
            Ok(CdaChange::Colors {
                mode,
                colours: colours(get("colors"))?,
            })
        }),
        // One side alone is "base power N" or "base toughness N" (`SetPower`
        // and `SetToughness` until schema 238).
        "SetBasePowerToughness" => match (get("power"), get("toughness")) {
            (p, Value::Null) => constant(p).map(CdaChange::SetPower),
            (Value::Null, t) => constant(t).map(CdaChange::SetToughness),
            (p, t) => constant(p).and_then(|p| Ok(CdaChange::SetBasePt(p, constant(t)?))),
        },
        "RemoveAllAbilities" => Ok(CdaChange::LoseAllAbilities),
        "ChosenType" => chosen_type(a),
        "ChosenColor" => chosen_color(a),
        _ => return edits::change(c),
    })
}

/// A static that animates its own source to a base size, replacing its creature types and
/// keeping its other abilities (CR 205.1b), keeps the card types it had: its `SetTypes` is an
/// `AddTypes` of the types it names, so another card type the source already has stays beside
/// the creature type it gains.
pub(super) fn animates_keeping_types(scope: &Scope, changes: &mut [Change]) {
    if *scope != Scope::This {
        return;
    }
    let has = |f: &dyn Fn(&CdaChange) -> bool| {
        changes.iter().any(|c| match c {
            Change::Cda(x) => f(&x.change),
            _ => false,
        })
    };
    let animated = has(&|c| matches!(c, CdaChange::SetBasePt(..)))
        && has(&|c| {
            matches!(
                c,
                CdaChange::CreatureTypes {
                    mode: Mode::Set,
                    ..
                }
            )
        })
        && !has(&|c| matches!(c, CdaChange::LoseAllAbilities));
    if !animated {
        return;
    }
    for c in changes {
        if let Change::Cda(x) = c
            && let CdaChange::SetTypes(types) = &x.change
            && types.contains(&CardType::Creature)
        {
            x.change = CdaChange::AddTypes(types.clone());
        }
    }
}

/// The change a static's `Change` `c` that no other arm takes lowers to, or `None` for today's `Change::` refusal (`super::statics`, `super::effects`).
pub fn change(c: &Value) -> Option<Result<Change, Refusal>> {
    if let Some(x) = counted_base(c) {
        return Some(x);
    }
    Some(lower(c)?.map(|change| Change::Cda(Box::new(Cda { change, cda: false }))))
}

/// "Base power and toughness X/X", or a base power or toughness of X alone, with a number the
/// effect works out as it is made (CR 611.2c, 613.4b): a base size with a side that is not a
/// constant lowers to `Change::SetBasePtExpr`, so the number is fixed when the effect begins.
/// `None` for every other change.
pub(super) fn counted_base(c: &Value) -> Option<Result<Change, Refusal>> {
    if kind(c) != Some("SetBasePowerToughness") {
        return None;
    }
    let a = args(c);
    let sides = ["power", "toughness"].map(|k| a.get(k).unwrap_or(&Value::Null));
    if sides
        .iter()
        .all(|v| super::null(Some(v)) || constant(v).is_ok())
    {
        return None;
    }
    let n = |v: &Value| {
        (!super::null(Some(v)))
            .then(|| number(v).map_err(|_| variable()))
            .transpose()
    };
    let [p, t] = sides;
    Some(n(p).and_then(|power| {
        Ok(Change::SetBasePtExpr {
            power,
            toughness: n(t)?,
        })
    }))
}

/// The ability of a counted-size characteristic-defining static (CR 604.3,
/// 604.3a, 613.4a): its base power and toughness are each the count of a set.
/// `None` for every other static, which keeps its own refusal.
pub fn size_count(x: &Value) -> Option<Result<Ability, Refusal>> {
    if statics::variant(x) != "CharacteristicDefining" {
        return None;
    }
    Some(counted_cda(x)?.and_then(|a| identity(x).map(|()| a)))
}

/// CR 903.4: the colours a characteristic-defining ability sets are part of
/// its card's colour identity, and `gx-compile`'s `layout::identity` counts them.
/// The IR has no place for "does not contribute", so a CDA that sets a colour
/// the release says is no part of the identity (`contributes_to_color_identity`
/// false) refuses (`shape:cda colour identity`). One that sets none (a size,
/// creature types, an empty list of colours, a colour chosen as the permanent
/// enters, CR 105.4) adds nothing to the identity whichever the flag says.
pub(crate) fn identity(x: &Value) -> Result<(), Refusal> {
    let flag = x
        .get("kind")
        .and_then(|k| k.get("CharacteristicDefining"))
        .and_then(|c| c.get("contributes_to_color_identity"));
    let contributes = !matches!(flag, Some(Value::Bool(false)));
    let sets_colour = x
        .get("changes")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .any(|c| {
            kind(c) == Some("Colors")
                && args(c)
                    .get("colors")
                    .and_then(Value::arr)
                    .is_none_or(|cs| !cs.is_empty())
        });
    if !contributes && sets_colour {
        return Err(shape("cda colour identity"));
    }
    Ok(())
}

/// [`size_count`] of a characteristic-defining static, before its colour
/// identity flag is read ([`identity`]).
fn counted_cda(x: &Value) -> Option<Result<Ability, Refusal>> {
    if let Some(a) = chosen_type_static(x) {
        return Some(a);
    }
    if let Some(a) = own_colours(x) {
        return Some(a);
    }
    if let Some(a) = own_creature_types(x) {
        return Some(a);
    }
    if let Some(sides) = split_sides(x) {
        return Some(
            statics::check_keys(x, &["kind", "affected", "changes"]).and_then(|()| split(sides)),
        );
    }
    if let Some(power) = power_value(x) {
        return Some(
            statics::check_keys(x, &["kind", "affected", "changes"])
                .and_then(|()| counted_power(power)),
        );
    }
    let (size, toughness) = size_value(x)?;
    // CR 604.3a (#6229): the toughness is the same count as the power, member
    // for member (`size_value`), so the power's lowering is the toughness's too.
    crate::fields::consume(
        toughness,
        "CR 604.3a: the toughness equals the power, which lowers",
    );
    // TC1-I363: an unread key would lower as an unconditional all-zone count.
    Some(statics::check_keys(x, &["kind", "affected", "changes"]).and_then(|()| counted(size)))
}

/// The ability of a characteristic-defining static, named by no keyword, whose
/// subject is its own source and whose only change sets that source's colours
/// (CR 604.3, 613.1e): "is all colors", "is colorless". `None` for any other shape.
fn own_colours(x: &Value) -> Option<Result<Ability, Refusal>> {
    let cda = x.get("kind")?.get("CharacteristicDefining")?;
    let affected = x.get("affected").unwrap_or(&Value::Null);
    if !super::null(cda.get("keyword")) || statics::scope(affected).ok()? != Scope::This {
        return None;
    }
    let [c] = x.get("changes").and_then(Value::arr)? else {
        return None;
    };
    if kind(c)? != "Colors" || args(c).get("mode").and_then(Value::str) != Some("Set") {
        return None;
    }
    let set = args(c).get("colors").unwrap_or(&Value::Null);
    Some(
        statics::check_keys(x, &["kind", "affected", "changes"])
            .and_then(|()| colours(set))
            .map(|colours| {
                Ability::Static(StaticAbility {
                    scope: Scope::This,
                    changes: vec![Change::Cda(Box::new(Cda {
                        change: CdaChange::Colors {
                            mode: Mode::Set,
                            colours,
                        },
                        cda: true,
                    }))],
                    cond: None,
                })
            }),
    )
}

/// The ability of a characteristic-defining static, named by no keyword, whose
/// subject is its own source and whose only change adds creature types or sets
/// every creature type (CR 604.3, 205.3m, 613.1d). `None` for any other shape.
fn own_creature_types(x: &Value) -> Option<Result<Ability, Refusal>> {
    let cda = x.get("kind")?.get("CharacteristicDefining")?;
    let affected = x.get("affected").unwrap_or(&Value::Null);
    if !super::null(cda.get("keyword")) || statics::scope(affected).ok()? != Scope::This {
        return None;
    }
    let [c] = x.get("changes").and_then(Value::arr)? else {
        return None;
    };
    let change = match kind(c)? {
        "AllCreatureTypes" => Ok(CdaChange::CreatureTypes {
            mode: Mode::Set,
            set: Types::All,
        }),
        "Subtypes" if args(c).get("Add").is_some() => match subtypes(args(c)) {
            Ok(CdaChange::CreatureTypes {
                mode: Mode::Add,
                set: Types::Listed(v),
            }) if !v.is_empty() => Ok(CdaChange::CreatureTypes {
                mode: Mode::Add,
                set: Types::Listed(v),
            }),
            Ok(_) => return None,
            Err(e) => Err(e),
        },
        _ => return None,
    };
    Some(
        statics::check_keys(x, &["kind", "affected", "changes"])
            .and(change)
            .map(|change| {
                Ability::Static(StaticAbility {
                    scope: Scope::This,
                    changes: vec![Change::Cda(Box::new(Cda { change, cda: true }))],
                    cond: None,
                })
            }),
    )
}

/// The power value of a `CharacteristicDefining` static whose subject is its
/// own source and whose only change sets base power alone to a count (CR
/// 208.2a, 604.3): `SetPower` of a count (schema 235). `None` for any other
/// shape.
fn power_value(x: &Value) -> Option<&Value> {
    let affected = x.get("affected").unwrap_or(&Value::Null);
    if statics::scope(affected).ok()? != Scope::This {
        return None;
    }
    let [c] = x.get("changes").and_then(Value::arr)? else {
        return None;
    };
    (kind(c)? == "SetPower" && counts(args(c))).then(|| args(c))
}

/// A counted side of a size: its fixed part `k` (the `1` of `1+*`) and the
/// count it adds to it (CR 107.1a, 208.2a): a count alone, or the sum of a
/// constant and a count, in either order. `None` for any other number.
fn side(v: &Value) -> Option<(i16, &Value)> {
    if counts(v) {
        return Some((0, v));
    }
    let [a, b] = (kind(v)? == "Add").then(|| args(v).arr())?? else {
        return None;
    };
    let k = |x: &Value| {
        (kind(x) == Some("Constant"))
            .then(|| args(x).int().and_then(|n| i16::try_from(n).ok()))
            .flatten()
    };
    match (k(a), k(b)) {
        (Some(n), None) if counts(b) => Some((n, b)),
        (None, Some(n)) if counts(a) => Some((n, a)),
        _ => None,
    }
}

/// The two sides of a `CharacteristicDefining` static over its own source whose
/// only change is a base size with one counted side or two that differ (CR
/// 208.2a, 604.3a): each is `None` (printed, no CDA part) or `(k, count)`
/// ([`side`]). A size with equal, plain counted sides is [`size_value`]'s.
type Sides<'a> = [Option<(i16, &'a Value)>; 2];

fn split_sides<'a>(x: &'a Value) -> Option<Sides<'a>> {
    let affected = x.get("affected").unwrap_or(&Value::Null);
    if statics::scope(affected).ok()? != Scope::This || size_value(x).is_some() {
        return None;
    }
    let changes = x.get("changes").and_then(Value::arr)?;
    let one = |v: Option<&'a Value>| match v {
        v if super::null(v) => Some(None),
        Some(v) => side(v).map(Some),
        None => None,
    };
    let out = match changes {
        [c] if kind(c) == Some("SetBasePowerToughness") => {
            let a = args(c);
            [one(a.get("power"))?, one(a.get("toughness"))?]
        }
        [c1, c2]
            if kind(c1) == Some("SetBasePowerToughness")
                && kind(c2) == Some("SetBasePowerToughness") =>
        {
            let (a1, a2) = (args(c1), args(c2));
            let s1 = [one(a1.get("power"))?, one(a1.get("toughness"))?];
            let s2 = [one(a2.get("power"))?, one(a2.get("toughness"))?];
            match (s1, s2) {
                ([Some(p), None], [None, Some(t)]) | ([None, Some(t)], [Some(p), None]) => {
                    [Some(p), Some(t)]
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    (out != [None, None]).then_some(out)
}

/// The ability of a split-size CDA (CR 208.2a, 604.3a, 613.4a): each counted
/// side adds its count to the printed fixed part (`SetPowerCount`,
/// `SetToughnessCount`, layer 7a); a side with no count keeps its printed
/// number. A count the front end cannot carry refuses `shape:variable cda`.
fn split(sides: Sides<'_>) -> Result<Ability, Refusal> {
    let mut changes = Vec::new();
    for (i, s) in sides.into_iter().enumerate() {
        let Some((_, v)) = s else { continue };
        let n = number(v).map_err(|_| variable())?;
        let change = if i == 0 {
            CdaChange::SetPowerCount(n)
        } else {
            CdaChange::SetToughnessCount(n)
        };
        changes.push(Change::Cda(Box::new(Cda { change, cda: true })));
    }
    Ok(Ability::Static(StaticAbility {
        scope: Scope::This,
        changes,
        cond: None,
    }))
}

/// One counted power as the CDA's ability (CR 208.2a, 604.3, 613.4a): base
/// power becomes the count, base toughness keeps its printed number. A count
/// the front end cannot carry refuses `shape:variable cda`.
fn counted_power(v: &Value) -> Result<Ability, Refusal> {
    let n = number(v).map_err(|_| variable())?;
    Ok(Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Cda(Box::new(Cda {
            change: CdaChange::SetPowerCount(n),
            cda: true,
        }))],
        cond: None,
    }))
}

/// The ability of a `CharacteristicDefining` static whose subject is its own
/// source and whose only change is `ChosenType` or `ChosenColor` (CR 607.2d):
/// the release marks it characteristic-defining, but it acts in layer 4 or 5
/// like any other static (CR 613.1d, 613.1e), so it lowers with `cda` false.
fn chosen_type_static(x: &Value) -> Option<Result<Ability, Refusal>> {
    let affected = x.get("affected").unwrap_or(&Value::Null);
    if statics::scope(affected).ok()? != Scope::This {
        return None;
    }
    let [c] = x.get("changes").and_then(Value::arr)? else {
        return None;
    };
    let why = match kind(c) {
        Some("ChosenType") => "chosen type",
        Some("ChosenColor") => "chosen colour",
        _ => return None,
    };
    Some(
        statics::check_keys(x, &["kind", "affected", "changes"])
            .and_then(|()| change(c).unwrap_or_else(|| Err(shape(why))))
            .map(|ch| {
                Ability::Static(StaticAbility {
                    scope: Scope::This,
                    changes: vec![ch],
                    cond: None,
                })
            }),
    )
}

/// The size value of a `CharacteristicDefining` static whose subject is its
/// own source and whose only change is a base size with equal, counted sides
/// (CR 604.3a), as its power and its toughness; `None` for a CDA of any other
/// shape.
fn size_value(x: &Value) -> Option<(&Value, &Value)> {
    let affected = x.get("affected").unwrap_or(&Value::Null);
    if statics::scope(affected).ok()? != Scope::This {
        return None;
    }
    let [c] = x.get("changes").and_then(Value::arr)? else {
        return None;
    };
    if kind(c) != Some("SetBasePowerToughness") {
        return None;
    }
    let a = args(c);
    let (p, t) = (a.get("power")?, a.get("toughness")?);
    (p == t && counts(p)).then_some((p, t))
}

/// Whether `v` is an unscaled count/aggregation a CDA size can carry
/// (CR 107.1a, 202.3, 604.3, 700.5).
fn base_counts(v: &Value) -> bool {
    match kind(v) {
        Some("CountObjects" | "CountDistinct") => true,
        Some("CountManaSymbols") => super::lanes::m1_thisway::devotion(v).is_ok(),
        Some("Aggregate") => {
            let a = args(v);
            // The greatest mana value of a set, or the mana values together.
            matches!(
                a.get("aggregation").and_then(Value::str),
                Some("Maximum" | "Sum")
            ) && a.get("property").and_then(Value::str) == Some("ManaValue")
        }
        Some("Maximum") => matches!(
            args(v).arr(),
            Some([a, b]) if kind(a) == Some("Aggregate")
                && kind(b) == Some("Aggregate")
                && base_counts(a)
                && base_counts(b)
        ),
        Some("Add") => matches!(
            args(v).arr(),
            Some([a, b]) if kind(a) == Some("CountObjects") && kind(b) == Some("CountObjects")
        ),
        Some(_) => own_amount(v),
        None => false,
    }
}

/// Whether `v` is a CDA size count, alone or scaled by a small positive constant
/// (`1..=7`, matching `gx_prog::count::SCALE_MAX`; CR 107.1a, 604.3).
fn counts(v: &Value) -> bool {
    if base_counts(v) {
        return true;
    }
    let Some([a, b]) = (kind(v) == Some("Multiply"))
        .then(|| args(v).arr())
        .flatten()
    else {
        return false;
    };
    let small = |x: &Value| {
        kind(x) == Some("Constant") && args(x).int().is_some_and(|n| (1..=7).contains(&n))
    };
    (small(a) && base_counts(b)) || (small(b) && base_counts(a))
}

/// Whether `v` is an amount of one player or of the source that a defining size reads (CR 604.3a):
/// the controller's own this-turn tally (CR 500.4) or life total (CR 119.1), the counters of one
/// kind on the source itself, on the controller or on a set of permanents (CR 122.1), the controller's party (CR 700.8),
/// the most cards an opponent has in hand (CR 402.1), or a number less the greatest life total. Another player's, or counters of every kind, are not.
fn own_amount(v: &Value) -> bool {
    let most = |e: &Expr, life: bool| match e {
        Expr::AmongPlayers(true, Measure::Life, PlayerSet::All) => life,
        Expr::AmongPlayers(true, Measure::Count(_), PlayerSet::Opponents(PlayerRef::You)) => !life,
        _ => false,
    };
    let Ok(Num::Expr(e)) = number(v) else {
        return false;
    };
    match &*e {
        Expr::TurnHistory(PlayerSet::One(PlayerRef::You), _)
        | Expr::Life(PlayerRef::You)
        | Expr::PlayerCounters(_, PlayerSet::One(PlayerRef::You))
        | Expr::CountersOn(Some(_), ObjRef::Source)
        // CR 700.8, 122.1: the creatures of a party, the counters of one kind on permanents together.
        | Expr::PartySize(PlayerRef::You)
        | Expr::CountersIn(Some(_), _) => true,
        Expr::Sub(Num::Fixed(_), Num::Expr(x)) => most(x, true),
        e => most(e, false),
    }
}

/// One counted size as the CDA's ability: `Value::Count` for a set, or
/// `Value::Expr` for a sum the compiler narrows (CR 107.1a). A count the front
/// end cannot carry refuses `shape:variable cda`.
fn counted(v: &Value) -> Result<Ability, Refusal> {
    let n = number(v).map_err(|_| variable())?;
    Ok(Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Cda(Box::new(Cda {
            change: CdaChange::SetBasePtCount(n),
            cda: true,
        }))],
        cond: None,
    }))
}

/// A printed `*` with no offset and nothing subtracted (CR 208.2a): the
/// parser's `{"Star":{"offset":0,"subtract":false}}`.
pub(super) fn star(v: &Value) -> bool {
    let Some(s) = v.get("Star") else {
        return false;
    };
    s.get("offset").and_then(Value::int).unwrap_or(0) == 0
        && !matches!(s.get("subtract"), Some(Value::Bool(true)))
}

/// Whether the reading's `power_toughness` under a `Variable` printed kind is
/// a plain `*/*` (CR 208.2a): the two `star(..)` objects (the shape the unit
/// fixtures build), or `[0, 0]`, the release shape. The release holds only the
/// fixed part there, so `*/*` is `[0, 0]`, while `1+*/1+*` is `[1, 1]` and `*/4`
/// is `[0, 4]`; neither of those is plain.
pub(super) fn plain_star_sides(sides: &[Value]) -> bool {
    match sides {
        [p, t] => (star(p) && star(t)) || (p.int() == Some(0) && t.int() == Some(0)),
        _ => false,
    }
}

/// Which printed size a face's characteristic-defining static defines (CR
/// 604.3, 208.2a): none, both sides ([`size_count`]'s counted base), or the
/// counted sides of a split size ([`split_sides`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Sized {
    /// No size-defining CDA: a printed `*` refuses.
    No,
    /// Base power and toughness are each defined.
    Both,
    /// The sides a count defines, each with the fixed part printed beside the
    /// `*` (`None`: a printed number, the CDA does not define it).
    Split([Option<i16>; 2]),
}

/// The fixed part a printed side states (CR 208.2a): a number (the release's
/// shape) or the `Star` object of the unit fixtures.
fn fixed_part(v: &Value) -> Option<i16> {
    let star = v.get("Star")?;
    if matches!(star.get("subtract"), Some(Value::Bool(true))) {
        return None;
    }
    i16::try_from(star.get("offset").and_then(Value::int).unwrap_or(0)).ok()
}

impl Sized {
    /// The base size a printed `*` side starts the walk at (CR 208.2a), or
    /// `None` when this CDA does not define that printed shape: `*/*` for
    /// [`Sized::Both`] ([`plain_star_sides`]), and for [`Sized::Split`] each
    /// counted side's fixed part and each other side's printed number.
    pub(super) fn base(self, sides: &[Value]) -> Option<(i16, i16)> {
        match (self, sides) {
            (Self::Both, s) if plain_star_sides(s) => Some((0, 0)),
            (Self::Split(ks), [p, t]) => {
                let one = |k: Option<i16>, v: &Value| match k {
                    // An offset the CDA's own addend must equal (CR 208.2a).
                    Some(k) => (v.int().or_else(|| fixed_part(v).map(i64::from))
                        == Some(i64::from(k)))
                    .then_some(
                        // Engine point: the printed fixed part is dropped.
                        if crate::toggle::on("cda-printed-offset-dropped") {
                            0
                        } else {
                            k
                        },
                    ),
                    None => v.int().and_then(|n| i16::try_from(n).ok()),
                };
                Some((one(ks[0], p)?, one(ks[1], t)?))
            }
            _ => None,
        }
    }
}

/// Which size one of the face's characteristic-defining statics (CR 604.3)
/// sets, so a printed `*` is a counted base (CR 208.2a, 604.3a): both sides,
/// the shape [`size_count`] takes, or power alone.
pub(super) fn cda_size(f: &FaceRec) -> Sized {
    let statics = f
        .card
        .get("abilities")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .map(presented)
        .filter(|a| kind(a) == Some("Static"))
        .map(args)
        .filter(|s| statics::variant(s) == "CharacteristicDefining");
    let mut out = Sized::No;
    for s in statics {
        let changes = s.get("changes").and_then(Value::arr).unwrap_or(&[]);
        if let Some(sides) = split_sides(s) {
            out = Sized::Split(sides.map(|x| x.map(|(k, _)| k)));
            continue;
        }
        if changes.iter().any(|c| {
            kind(c) == Some("SetBasePowerToughness")
                && !super::null(args(c).get("power"))
                && !super::null(args(c).get("toughness"))
        }) {
            return Sized::Both;
        }
        if power_value(s).is_some() {
            out = Sized::Split([Some(0), None]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{identity, size_count};
    use crate::json::{Value, parse};
    use gx_ir::ability::Ability;
    use gx_ir::cda::{CdaChange, Mode};
    use gx_ir::change::Change;
    use gx_ir::filter::Colour;

    /// A characteristic-defining static with `changes` and the flag `flag`.
    fn cda(flag: bool, changes: &str) -> Value {
        let s = format!(
            r#"{{"kind":{{"CharacteristicDefining":{{"contributes_to_color_identity":{flag},
            "keyword":null}}}},"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
            "changes":[{changes}]}}"#
        );
        parse(s.as_bytes()).expect("sample JSON parses")
    }

    const WHITE: &str = r#"{"kind":"Colors","args":{"colors":["White"],"mode":"Set"}}"#;
    const NONE: &str = r#"{"kind":"Colors","args":{"colors":[],"mode":"Set"}}"#;
    const TYPES: &str = r#"{"kind":"AllCreatureTypes"}"#;

    /// CR 903.4: a colour a CDA sets and contributes is in the identity the deck
    /// check counts; one it does not contribute has no place there and refuses,
    /// and a CDA that sets no colour adds none either way.
    #[test]
    fn a_cda_colour_outside_the_identity_refuses() {
        assert_eq!(identity(&cda(true, WHITE)), Ok(()));
        assert_eq!(
            identity(&cda(false, WHITE)),
            Err("shape:cda colour identity".into())
        );
        for flag in [true, false] {
            assert_eq!(identity(&cda(flag, NONE)), Ok(()));
            assert_eq!(identity(&cda(flag, TYPES)), Ok(()));
        }
    }

    /// CR 604.3, 613.1e: a card that sets its own colours keeps them as a
    /// characteristic-defining change, no colour included; an added colour and a
    /// second change are not this shape.
    #[test]
    fn a_static_that_sets_its_own_cards_colours_lowers() {
        let set = |x: &Value| match size_count(x) {
            Some(Ok(Ability::Static(s))) => match s.changes.as_slice() {
                [Change::Cda(c)] if c.cda => match &c.change {
                    CdaChange::Colors {
                        mode: Mode::Set,
                        colours,
                    } => Some(colours.clone()),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        };
        assert_eq!(set(&cda(true, WHITE)), Some(vec![Colour::W]));
        assert_eq!(set(&cda(true, NONE)), Some(vec![]));
        let add = WHITE.replace("Set", "Add");
        for other in [add, format!("{WHITE},{TYPES}")] {
            assert!(size_count(&cda(true, &other)).is_none(), "{other}");
        }
    }

    /// CR 604.3, 205.3m, 613.1d: a card that adds creature types to itself or
    /// sets every creature type lowers as a creature-type CDA; non-creature
    /// subtypes, empty lists, and multi-change CDAs do not.
    #[test]
    fn a_static_that_sets_its_own_creature_types_lowers() {
        let got = |changes: &str| match size_count(&cda(true, changes)) {
            Some(Ok(Ability::Static(s))) => match s.changes.as_slice() {
                [Change::Cda(c)] if c.cda => Some(c.change.clone()),
                _ => None,
            },
            _ => None,
        };
        assert_eq!(
            got(TYPES),
            Some(CdaChange::CreatureTypes {
                mode: Mode::Set,
                set: gx_ir::cda::Types::All,
            })
        );
        let party = r#"{"kind":"Subtypes","args":{"Add":["Cleric","Rogue","Warrior","Wizard"]}}"#;
        assert_eq!(
            got(party),
            Some(CdaChange::CreatureTypes {
                mode: Mode::Add,
                set: gx_ir::cda::Types::Listed(vec![
                    "Cleric".into(),
                    "Rogue".into(),
                    "Warrior".into(),
                    "Wizard".into(),
                ]),
            })
        );
        let land = r#"{"kind":"Subtypes","args":{"Add":["Forest"]}}"#;
        let empty = r#"{"kind":"Subtypes","args":{"Add":[]}}"#;
        for other in [land, empty] {
            assert!(size_count(&cda(true, other)).is_none(), "{other}");
        }
    }
}
