//! `gx-front::lower::choose_value`: the one value a spell, an ability or an entering permanent has
//! its controller choose and keeps for what reads "the chosen .." (CR 607.2, 608.2d, 614.1c).
//!
//! | `ChooseValue` of one value by `One(AbilityController)` | [`Choose`] |
//! |---|---|
//! | `CreatureType`, no options | [`Choose::CreatureType`] (CR 205.3m) |
//! | `Color`, any or `Other` than one | [`Choose::Colour`], [`Choose::ColourExcept`] (CR 105.1) |
//! | `Player`, any or an opponent | [`Choose::Player`], [`Choose::Opponent`] (CR 607.2d) |
//! | `CardName`, one `CardsInOracle` term | [`Choose::CardName`] with the cards the term leaves (CR 201.4, 201.4a) |
//!
//! [`one`] is the one reader. A permanent's entry keeps its answer (`lower::enter`); a resolution
//! ([`effect`]) keeps a type or a name on the resolving object, and a colour is one of five lists
//! there. The instructions and abilities after it read `Chosen(..)`, lowered by
//! `lower::filter`. Any other chooser, count or term refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::enter::{CardNames, Choose};
use gx_ir::filter::{CardType, Supertype};

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The value the `ChooseValue` arguments `a` have the controller choose (module docs).
pub(super) fn one(a: &Value) -> Result<Choose, Refusal> {
    let refuse = || shape("choice of a value");
    let (who, t) = (at(a, "choosers"), at(a, "terms"));
    let by_you = kind(who) == Some("One") && kind(args(who)) == Some("AbilityController");
    let n = at(at(t, "count"), "Exactly");
    let single = kind(n) == Some("Constant") && args(n).int() == Some(1);
    let plain = ["except", "ordered", "random", "secret", "unchosen"]
        .iter()
        .all(|k| t.get(k).is_none_or(super::statics::is_inert));
    if !by_you || !single || !plain {
        return Err(refuse());
    }
    let options = at(t, "options").arr().unwrap_or(&[]);
    match (at(a, "kind").str(), options) {
        (Some("CreatureType"), []) => Ok(Choose::CreatureType),
        (Some("Color"), []) => Ok(Choose::Colour),
        (Some("Color"), [o]) if any_colour(o) => Ok(Choose::Colour),
        // CR 105.1, 614.1c: "choose a colour other than black".
        (Some("Color"), [o]) => super::enter::other_colour(o)
            .map(Choose::ColourExcept)
            .ok_or_else(refuse),
        (Some("Player"), _) => super::enter::player_choice(options).ok_or_else(refuse),
        (Some("CardName"), [o]) => names(o).map(Choose::CardName),
        _ => Err(refuse()),
    }
}

/// Whether option `o` is any colour.
fn any_colour(o: &Value) -> bool {
    let x = args(o);
    kind(o) == Some("Term")
        && at(x, "family").str() == Some("ChoosableColor")
        && at(x, "form").str() == Some("AnyColor")
        && x.get("operands").is_none_or(super::statics::is_inert)
}

/// The form and operands of the term `o` of the cards there are.
fn cards(o: &Value) -> Option<(&str, &[Value])> {
    let x = args(o);
    (kind(o) == Some("Term") && at(x, "family").str() == Some("CardsInOracle"))
        .then_some((at(x, "form").str()?, at(x, "operands").arr().unwrap_or(&[])))
}

/// The word the operand `o` names in `family`.
fn word<'a>(o: &'a Value, family: &str) -> Option<&'a str> {
    let x = args(o);
    (kind(o) == Some("Vocabulary") && at(x, "family").str() == Some(family))
        .then(|| at(x, "form").str())
        .flatten()
}

/// The names term `o` allows, by what the card is (CR 201.4a).
fn names(o: &Value) -> Result<CardNames, Refusal> {
    let (form, ops) = cards(o).ok_or_else(|| shape("choice of a name"))?;
    let refuse = || shape(&format!("choice of a name {form}"));
    let card_type = |v: &Value| -> Result<CardType, Refusal> {
        super::filter::card_type(word(v, "CardType").ok_or_else(refuse)?)
    };
    let basic = |v: &Value| {
        let w = word(v, "SuperType").map(super::filter::supertype);
        matches!(w, Some(Ok(Supertype::Basic)))
    };
    let mut out = CardNames::default();
    match (form, ops) {
        ("AnyOracleCard", []) => {}
        ("IsCardtype", [t]) => out.is = Some(card_type(t)?),
        ("IsNonCardtype", [t]) => out.is_not[0] = Some(card_type(t)?),
        ("IsNonSupertype", [w]) if basic(w) => out.no_basic_land = true,
        // "Other than a basic land card name".
        ("Not", [o]) if is_basic_land(o) => out.no_basic_land = true,
        ("And", [a, b]) => {
            let (a, b) = (names(a)?, names(b)?);
            let not: Vec<CardType> = [a.is_not, b.is_not]
                .into_iter()
                .flatten()
                .flatten()
                .collect();
            out.is = match (a.is, b.is) {
                (Some(_), Some(_)) => return Err(refuse()),
                (x, y) => x.or(y),
            };
            out.is_not = match not[..] {
                [] => [None, None],
                [x] => [Some(x), None],
                [x, y] => [Some(x), Some(y)],
                _ => return Err(refuse()),
            };
            out.no_basic_land = a.no_basic_land || b.no_basic_land;
        }
        _ => return Err(refuse()),
    }
    // "Nonbasic" alone would leave out no nonland card; no text says it of any card but a land.
    if form == "And" && out.no_basic_land && out.is != Some(CardType::Land) {
        return Err(refuse());
    }
    Ok(out)
}

/// Whether term `o` is "a basic land card".
fn is_basic_land(o: &Value) -> bool {
    let Some(("And", [a, b])) = cards(o) else {
        return false;
    };
    let is = |v, form: &str, family, w: &str| matches!(cards(v), Some((f, [o])) if f == form && word(o, family) == Some(w));
    is(a, "IsSupertype", "SuperType", "Basic") && is(b, "IsCardtype", "CardType", "Land")
}

/// A `ChooseValue` as the ability resolves, of a value the resolving object keeps; `None` for
/// another operation, and for a colour, which other readers have.
pub(super) fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if k != "ChooseValue" || !matches!(at(a, "kind").str(), Some("CreatureType" | "CardName")) {
        return None;
    }
    Some(one(a).and_then(|c| match c {
        Choose::CreatureType => Ok(Effect::ChooseCreatureType),
        Choose::CardName(of) => Ok(Effect::ChooseCardName(of)),
        _ => Err(shape("choice of a value")),
    }))
}
