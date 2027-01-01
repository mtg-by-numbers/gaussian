//! `gx-front::lower::choose_value`: the one value a spell, an ability or an entering permanent has
//! its controller choose and keeps for what reads "the chosen .." (CR 607.2, 608.2d, 614.1c).
//!
//! | `ChooseValue` of one value by `One(AbilityController)` | [`Choose`] |
//! |---|---|
//! | `CreatureType`, no options | [`Choose::CreatureType`] (CR 205.3m); as an ability resolves one type may be left out ("other than Wall") |
//! | `CreatureType`, the ones a card lists, as a permanent enters | [`Choose::TypeAmong`] (CR 205.3m) |
//! | `Color`, any or `Other` than one | [`Choose::Colour`], [`Choose::ColourExcept`] (CR 105.1) |
//! | `Player`, any or an opponent | [`Choose::Player`], [`Choose::Opponent`] (CR 607.2d) |
//! | `CardName`, one `CardsInOracle` term | [`Choose::CardName`] with the cards the term leaves (CR 201.4, 201.4a) |
//! | `CardType`: any, the ones listed, or all but the ones named | [`Choose::CardType`] (CR 205.2a) |
//! | `BasicLandType`, any | [`Choose::LandType`] of the five (CR 305.6) |
//! | `LandType`, any or the basic ones listed | [`Choose::LandType`] (CR 205.3i) |
//! | `Parity`, any | [`Choose::Parity`] |
//! | `Direction`, any | [`Choose::Word`] of two, left and right |
//! | `Number` with the numbers from one printed end to the other | [`Choose::Number`] (CR 107.1); as an ability resolves `Effect::BindValue` of `Expr::PickNumber` |
//!
//! [`one`] is the one reader. A permanent's entry keeps its answer (`lower::enter`); a resolution
//! ([`effect`]) keeps a type or a name on the resolving object, a name of any player's choice, and a
//! value of a short list is one list of effects each (`lower::chosen`). The instructions and abilities after it read `Chosen(..)`, lowered by
//! `lower::filter`. Any other count or term refuses.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::players::chosen::keep;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::{Effect, KeptChoice};
use gx_ir::enter::{CardNames, Choose};
use gx_ir::filter::{CardType, PlayerRef, Supertype};

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The value the `ChooseValue` arguments `a` have the controller choose (module docs).
pub(super) fn one(a: &Value) -> Result<Choose, Refusal> {
    match (player(a), value(a)?) {
        (Ok(PlayerRef::You), (of, None)) => Ok(of),
        _ => Err(shape("choice of a value")),
    }
}

/// The one player whom the `ChooseValue` arguments `a` have choose.
fn player(a: &Value) -> Result<PlayerRef, Refusal> {
    let who = at(a, "choosers");
    match kind(who) {
        Some("One") => super::filter::player_ref(args(who)),
        _ => Err(shape("choice of a value")),
    }
}

/// Whether the terms `t` have one value chosen in the open, by its chooser and not at random.
fn single(t: &Value) -> bool {
    let n = at(at(t, "count"), "Exactly");
    kind(n) == Some("Constant")
        && args(n).int() == Some(1)
        && ["ordered", "random", "secret", "unchosen"]
            .iter()
            .all(|k| t.get(k).is_none_or(super::statics::is_inert))
}

/// The value the `ChooseValue` arguments `a` have a player choose, and the creature type left out.
fn value(a: &Value) -> Result<(Choose, Option<&str>), Refusal> {
    let refuse = || shape("choice of a value");
    let t = at(a, "terms");
    let except = at(t, "except").arr().unwrap_or(&[]);
    if !single(t) {
        return Err(refuse());
    }
    let options = at(t, "options").arr().unwrap_or(&[]);
    let kind = at(a, "kind").str();
    // CR 205.2a: every card type, less those named.
    if kind == Some("CardType") {
        return card_types(options, except).map(|of| (Choose::CardType(of), None));
    }
    // CR 205.3m: "choose a creature type other than Wall".
    let except = match except {
        [] => None,
        [w] if kind == Some("CreatureType") => Some(word(w, "CreatureType").ok_or_else(refuse)?),
        _ => return Err(refuse()),
    };
    let of = match (kind, options) {
        (Some("CreatureType"), []) => Ok(Choose::CreatureType),
        (Some("CreatureType"), some) if except.is_none() => {
            among(some).map(Choose::TypeAmong).ok_or_else(refuse)
        }
        (Some("BasicLandType"), []) => Ok(Choose::LandType(Choose::BASIC_LAND_TYPES)),
        (Some("LandType"), []) => Ok(Choose::LandType(Choose::ANY_LAND_TYPE)),
        (Some("LandType"), some) => basic_lands(some).map(Choose::LandType),
        (Some("Parity"), []) => Ok(Choose::Parity),
        // Left or right, in this order.
        (Some("Direction"), []) => Ok(Choose::Word(2)),
        (Some("Color"), []) => Ok(Choose::Colour),
        (Some("Color"), [o]) if any_colour(o) => Ok(Choose::Colour),
        // CR 105.1, 614.1c: "choose a colour other than black", or "choose black or red".
        (Some("Color"), [o]) => super::enter::other_colour(o)
            .map(Choose::ColourExcept)
            .or_else(|| super::enter::colour_list(o).map(Choose::ColourMask))
            .ok_or_else(refuse),
        (Some("Player"), _) => super::enter::player_choice(options).ok_or_else(refuse),
        (Some("CardName"), [o]) => names(o).map(Choose::CardName),
        (Some("Number"), all) => between(all)
            .map(|(lo, hi)| Choose::Number(lo, hi))
            .ok_or_else(|| shape("choice of a number")),
        _ => Err(refuse()),
    };
    Ok((of?, except))
}

/// The card types a choice offers, a bit each: those of `options`, or every one (CR 205.2a), less
/// those of `except`.
fn card_types(options: &[Value], except: &[Value]) -> Result<u16, Refusal> {
    let mask = |all: &[Value]| {
        all.iter().try_fold(0u16, |m, o| {
            let w = word(o, "CardType").ok_or_else(|| shape("choice of a card type"))?;
            Ok::<_, Refusal>(m | 1 << super::filter::card_type(w)? as u16)
        })
    };
    let all = match options {
        [] => (1u16 << CARD_TYPES) - 1,
        some => mask(some)?,
    };
    Ok(all & !mask(except)?)
}

/// The list of creature types that `all` is ([`Choose::TYPE_LISTS`]; CR 205.3m).
fn among(all: &[Value]) -> Option<u8> {
    let named: Vec<&str> = all
        .iter()
        .map(|o| word(o, "CreatureType"))
        .collect::<Option<_>>()?;
    let at = Choose::TYPE_LISTS.iter().position(|l| *l == named)?;
    u8::try_from(at).ok()
}

/// How many card types there are (CR 205.2a).
const CARD_TYPES: u16 = 15;

/// The mask of the basic land types listed (CR 305.6).
fn basic_lands(all: &[Value]) -> Result<u8, Refusal> {
    all.iter().try_fold(0, |m, o| {
        let w = word(o, "LandType");
        let at = super::mech::BASICS.iter().position(|b| Some(*b) == w);
        at.map(|i| m | 1 << i)
            .ok_or_else(|| shape("choice of a land type"))
    })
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

/// The numbers a printed "between .. and .." offers: the lowest and the highest, and all of them
/// between (CR 107.1). With no printed end there is no list, and it refuses.
fn between(options: &[Value]) -> Option<(u8, u8)> {
    let number = |o: &Value| {
        let n = (kind(o) == Some("Integer")).then(|| args(o).int())??;
        u8::try_from(n).ok()
    };
    let (lo, hi) = (number(options.first()?)?, number(options.last()?)?);
    let all = (lo..=hi).map(Some).eq(options.iter().map(number));
    (all && lo < hi).then_some((lo, hi))
}

/// "Choose a number between .. and .." as the ability resolves (CR 608.2d).
fn number(a: &Value) -> Result<Effect, Refusal> {
    match (value(a)?, player(a)?) {
        ((Choose::Number(lo, hi), None), PlayerRef::You) => {
            let n = gx_ir::arith::Expr::PickNumber(lo, hi);
            Ok(Effect::BindValue(
                gx_ir::arith::CHOSEN_NUMBER,
                gx_ir::value::Value::Expr(Box::new(n)),
            ))
        }
        _ => Err(shape("choice of a number")),
    }
}

/// The effects of the body `ins` of an ability when it is the choice of a direction or a card name and no
/// more: nothing is left to read it but the other abilities of the source, which keeps it
/// (CR 607.2d). A player is `players::chosen`'s.
pub(super) fn kept(ins: &[Value]) -> Option<Result<Vec<Effect>, Refusal>> {
    let [inst] = ins else { return None };
    let o = (kind(inst) == Some("Effect")).then(|| at(args(inst), "operation"))?;
    if kind(o) != Some("ChooseValue") {
        return None;
    }
    let word = match at(args(o), "kind").str() {
        Some("Direction") => true,
        Some("CardName") => false,
        _ => return None,
    };
    Some(value(args(o)).and_then(|c| match (c, player(args(o))?) {
        ((Choose::Word(n), None), PlayerRef::You) if word => {
            let each = (0..n).map(|i| vec![keep(KeptChoice::Word(i))]);
            Ok(vec![Effect::ChooseAmong(each.collect())])
        }
        ((Choose::CardName(of), None), who) => Ok(vec![
            Effect::ChooseCardName(who, of),
            keep(KeptChoice::Name),
        ]),
        _ => Err(shape("choice of a value")),
    }))
}

/// A `ChooseValue` as the ability resolves, of a value the resolving object keeps; `None` for
/// another operation, and for a colour, which other readers have.
pub(super) fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    if k == "ChooseValue" && at(a, "kind").str() == Some("Number") {
        return Some(number(a));
    }
    if k != "ChooseValue" || !matches!(at(a, "kind").str(), Some("CreatureType" | "CardName")) {
        return None;
    }
    Some(value(a).and_then(|c| match (c, player(a)?) {
        ((Choose::CreatureType, except), PlayerRef::You) => {
            Ok(Effect::ChooseCreatureType(except.map(str::to_owned)))
        }
        ((Choose::CardName(of), None), who) => Ok(Effect::ChooseCardName(who, of)),
        _ => Err(shape("choice of a value")),
    }))
}
