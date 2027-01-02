//! `gx-front::lower::statics`: oracle-grammar static abilities lowered to
//! `gx-ir::statics` (CR 604).
//!
//! Lowered: an `Ordinary` static (CR 604.1, 604.2) over objects, whose
//! subject is its source ("this object"), the object its source is attached
//! to ("enchanted" or "equipped", CR 301.5f, 303.4m) or an object set
//! ([`set`], CR 611.3a), and whose changes are power and toughness by fixed
//! numbers (layer 7c, CR 613.4c), grants of the keywords `gx-ir` has
//! (layer 6, CR 613.1f) and control by the static's controller (layer 2,
//! CR 613.1b). A player subject ("you", or your opponents) lowers only as a
//! `PlayerRule::Prohibit` of losing or winning the game (CR 101.2, 104.3a,
//! 104.2b): one `Scope::Players` carrying `Change::ProhibitGameEnd`; every
//! other player-rule prohibition subject refuses `shape:prohibition subject`
//! and a loss with a reason `shape:prohibition reason`. A
//! `CharacteristicDefining` static whose subject is its own source and whose
//! only change is a base size lowers in `lower::cda`:
//! a counted size becomes a `CdaChange::SetBasePtCount` there (CR 604.3a,
//! 613.4a) and every other shape of that kind keeps its own refusal.
//! A `Conditional` (CR 611.3a) lowers through [`conditional`] to the one
//! `Static` carrying the one condition it names (CR 110.5, 611.3a, 903.3,
//! 119.1); a `then` of two or more statics, or one with an `otherwise` list of
//! statics, is one static per item through [`conditional_list`]: each `then`
//! item carries that condition and each `otherwise` item carries its negation
//! (CR 611.3a); an "unless" on that static's own attack and block restrictions
//! is [`StaticCond::NoOtherPower`] (CR 508.1c, 509.1b), and a `Compare` of the
//! controller's life against their `StartingLife` plus a constant is
//! [`StaticCond::LifeOverStart`] (CR 119.1, 103.4); a `PlayerIsActive` of the
//! ability's controller is [`StaticCond::DuringYourTurn`] (CR 102.1, 500.1).
//! Every non-array `otherwise` and every condition this module does not read
//! keep their refusals.
//! Everything else refuses by its kind name:
//! another static kind (`StaticKind::*`), another change (`Change::*`), a pump
//! amount that is not a constant (`Expr::*`), any other object reference
//! (`ObjectRef::*`, `ObjectSet::*`), and any unread key on the static
//! object whose value is not null, empty, `false`, or `0`
//! (`shape:static with an unread key: <key>`). Whether the engine can run what lowers
//! is decided by `gx-compile::statics`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::set;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use cond::cond;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Prop};
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::{Cmp, Value as Num};
use std::cell::RefCell;

mod cond;
mod gate;
pub(in crate::lower) use cond::{defender_controls_one, over_start};
pub(super) mod lose;
mod object;
mod tree;
pub(super) use tree::asked_of;
mod affected;
pub(super) mod yard;

std::thread_local! {
    /// The card types of the face being lowered (CR 205.2), set by
    /// [`with_self_types`]: a count that excludes its own source ("another
    /// artifact you control") lowers only when the source is not of the
    /// counted type, so dropping the exclusion changes nothing.
    static SELF_TYPES: RefCell<Vec<CardType>> = const { RefCell::new(Vec::new()) };
}

std::thread_local! {
    /// The name of the face being lowered (CR 201.1), set by [`with_self`]: what mana its own source made is asked
    /// by.
    static SELF_NAME: RefCell<String> = const { RefCell::new(String::new()) };
}

/// The name of the face being lowered, `None` outside one.
pub(super) fn self_name() -> Option<String> {
    let name = SELF_NAME.with(|n| n.borrow().clone());
    (!name.is_empty()).then_some(name)
}

/// Runs `f` with `types` as the card types and `name` as the name of the face it lowers; the previous
/// ones come back afterwards. [`super::lower`] sets them for every face.
pub(super) fn with_self<R>(types: Vec<CardType>, name: &str, f: impl FnOnce() -> R) -> R {
    let old = SELF_NAME.with(|n| n.replace(name.to_owned()));
    let out = with_self_types(types, f);
    SELF_NAME.with(|n| *n.borrow_mut() = old);
    out
}

/// Whether the face being lowered prints `t` as a card type (CR 205.2).
pub(super) fn self_is_type(t: CardType) -> bool {
    SELF_TYPES.with(|types| types.borrow().contains(&t))
}

/// Runs `f` with `types` as the card types of the face it lowers; the previous
/// types come back afterwards.
pub fn with_self_types<R>(types: Vec<CardType>, f: impl FnOnce() -> R) -> R {
    struct Restore(Vec<CardType>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let old = std::mem::take(&mut self.0);
            SELF_TYPES.with(|t| *t.borrow_mut() = old);
        }
    }
    let _restore = Restore(SELF_TYPES.with(|t| t.replace(types)));
    f()
}

fn tag(v: &Value) -> &str {
    v.obj()
        .and_then(|o| o.first())
        .map_or_else(|| v.str().unwrap_or("?"), |(k, _)| k.as_str())
}

/// The variant name of a tagged value (a `Change`, a `StaticKind`): its `kind`
/// field, a bare string for a unit variant and the one key of an object for a
/// variant that carries fields.
pub(super) fn variant(x: &Value) -> &str {
    tag(x.get("kind").unwrap_or(&Value::Null))
}

/// The subject: `EffectSubjects::Objects` of one reference or a set, or the
/// `Players` a prohibition names (CR 101.2, 104.3a, 104.2b, 119.7, 121.3).
pub(super) fn scope(affected: &Value) -> Result<Scope, Refusal> {
    scope_with(affected, false)
}

fn scope_with(affected: &Value, all_players: bool) -> Result<Scope, Refusal> {
    let Some([(k, objs)]) = affected.obj() else {
        return Err(format!("EffectSubjects::{}", tag(affected)));
    };
    if k == "Players" {
        let players = super::filter::player_set(objs)?;
        return match players {
            PlayerSet::One(PlayerRef::You) | PlayerSet::Opponents(PlayerRef::You) => {
                Ok(Scope::Players(players))
            }
            PlayerSet::All if all_players => Ok(Scope::Players(players)),
            // CR 303.4b: the player an Aura is attached to.
            PlayerSet::One(PlayerRef::EnchantedBy(gx_ir::filter::ObjRef::Source))
                if all_players =>
            {
                Ok(Scope::Players(players))
            }
            _ => Err(shape("prohibition subject")),
        };
    }
    if k != "Objects" {
        return Err(format!("EffectSubjects::{k}"));
    }
    if kind(objs) != Some("One") {
        return match kind(objs) {
            Some("Zone") => Ok(Scope::Objects(set(objs)?)),
            Some("AnyZone") => elsewhere(args(objs)),
            other => Err(format!("ObjectSet::{}", other.unwrap_or("?"))),
        };
    }
    let r = args(objs);
    match kind(r) {
        Some("Source") => Ok(Scope::This),
        Some("AttachedTo") if kind(args(r)) == Some("Source") => Ok(Scope::Attached),
        Some("AttachedTo") => Err(shape("attached to another object")),
        other => Err(format!("ObjectRef::{}", other.unwrap_or("?"))),
    }
}

/// The cards of every zone but the battlefield that pass `f`, which says so ("that aren't on the
/// battlefield"); any other set of all zones is refused.
fn elsewhere(f: &Value) -> Result<Scope, Refusal> {
    match super::filter::filter(f)? {
        f if super::filter::off_field(&f) => Ok(Scope::Elsewhere(f)),
        _ => Err("ObjectSet::AnyZone".into()),
    }
}

/// A pump of a static (CR 613.4c): two constants, or two numbers, each read by
/// the one number reader, that the compile turns into parts or refuses.
fn pump(p: &Value, t: &Value) -> Result<Change, Refusal> {
    let whole = |n: &Num| match n {
        Num::Fixed(k) => i16::try_from(*k).ok().map(Amount::Fixed),
        _ => None,
    };
    // CR 107.1a: "+1/+0 for each ..." is printed as nought times the count.
    let side = |v| {
        Ok::<_, Refusal>(match super::filter::number(v)? {
            Num::Expr(e)
                if matches!(
                    *e,
                    Expr::Mul(Num::Fixed(0), _) | Expr::Mul(_, Num::Fixed(0))
                ) =>
            {
                crate::fields::consume(v, "CR 107.1a: nought for each of them is nought");
                Num::Fixed(0)
            }
            n => n,
        })
    };
    let (power, toughness) = (side(p)?, side(t)?);
    Ok(match (whole(&power), whole(&toughness)) {
        (Some(power), Some(toughness)) => Change::Pump { power, toughness },
        _ => Change::PumpExpr { power, toughness },
    })
}

/// A keyword a static or effect may grant. Devoid (CR 702.114a) is a
/// characteristic-defining ability (CR 604.3, 613.3) and the engine builds no
/// granted ones, so a grant of it refuses. Exalted (CR 702.83a) and flanking
/// (CR 702.25a) do read granted bits: their triggers test the attacking or
/// blocking creature's Layer 6 characteristics (`kw::EXALTED`, `kw::FLANKING`),
/// so a grant of either lowers like any other Layer 6 keyword.
pub(super) fn grantable(k: Keyword) -> Result<Keyword, Refusal> {
    if k == Keyword::Devoid {
        return Err("engine:granted devoid".into());
    }
    Ok(k)
}

/// One `Change`.
pub(super) fn change(c: &Value) -> Result<Change, Refusal> {
    let a = args(c);
    match kind(c) {
        Some("Pump") => {
            let p = a.get("power").unwrap_or(&Value::Null);
            let t = a.get("toughness").unwrap_or(&Value::Null);
            // A doubling pump reads each affected object's own size, not a
            // number the static carries (CR 613.4c, 613.8b).
            if let Some(c) = super::effects::pump_of_affected(p, t) {
                return c;
            }
            pump(p, t)
        }
        // CR 702.21a, 613.1f: granted ward, a mana or life cost.
        Some("GrantKeyword") if kind(super::ability::keyword_node(a)) == Some("Ward") => {
            super::ability::ward::ward(a)
                .unwrap_or_else(|| Err("Keyword::Ward".into()))
                .map(Change::GrantKeyword)
        }
        Some("GrantKeyword") => {
            let k = super::ability::keyword_node(a);
            if let Some(k) = super::mech::with_quality(k) {
                return k.map(Change::GrantKeyword);
            }
            let n = kind(k).unwrap_or("?");
            let k = Keyword::of(n).ok_or_else(|| format!("Keyword::{n}"))?;
            grantable(k).map(Change::GrantKeyword)
        }
        Some("GrantAbility") => super::grant::change(a),
        Some("GainAbilitiesOf") => gain_of(a),
        // Layer 6 (CR 613.1f): loses a keyword.
        Some("LosesAbility") => lose::change(a),
        // Layer 2 (CR 613.1b): the static's controller controls the object.
        Some("SetController") => match kind(a) {
            Some("AbilityController") => Ok(Change::Control),
            // CR 726.5: whoever is the monarch, as long as the static applies.
            Some("Holder") if args(a).str() == Some("Monarch") => Ok(Change::MonarchControls),
            other => Err(format!("PlayerRef::{}", other.unwrap_or("?"))),
        },
        // A rule of a seat: only "can't lose" and "can't win" the game have a
        // home here (CR 101.2, 104.3a, 104.2b); every other rule keeps its
        // `Change::PlayerRule` refusal.
        Some("PlayerRule") if is_prohibit(a) => prohibit(a),
        Some("PlayerRule") if draw_limit(a).is_some() => {
            draw_limit(a).ok_or_else(|| "PlayerRule::LimitPerTurn".to_owned())
        }
        other => super::cda::change(c)
            .or_else(|| super::rule::change(c))
            .unwrap_or_else(|| Err(format!("Change::{}", other.unwrap_or("?")))),
    }
}

/// The face `card` with each "gains this card's other abilities" of an ability written out as one
/// `GrantAbility` for every other printed ability of the face, so that they are read as any given
/// ability is: the one that has them is their source (CR 113.10, 113.10b). `None` for a face that says
/// nothing of the kind, or has no other ability; [`gain_of`] then refuses the change.
///
/// They are the printed ones, which is right only while the ability that says so is one of a card that was
/// exiled as its cost: a permanent could have lost or gained abilities (CR 613.1f).
pub(super) fn other_abilities(card: &Value) -> Option<Value> {
    let says = |c: &Value| {
        let of = |k| super::field(args(c), k);
        // Asked of every node of every face, so without a read on the field ledger (`Value::obj` is one).
        let gains = |(k, v): &(String, Value)| k == "kind" && v.str() == Some("GainAbilitiesOf");
        matches!(c, Value::Obj(m) if m.iter().any(gains))
            && single_form(of("kinds")) == Some("OtherThanThisAbility")
            && kind(of("objects")) == Some("One")
            && kind(args(of("objects"))) == Some("Source")
            && super::is_false(args(c).get("once_each_turn"))
            && super::empty(args(c).get("spend_as"))
    };
    let printed = card.get("abilities")?;
    let written = super::replace_members(printed, &mut |_, a| {
        if !super::any_node(a, &says) {
            return None;
        }
        let mut given: Vec<Value> = (printed.arr()?.iter())
            .filter(|x| !core::ptr::eq(*x, a))
            .map(|x| super::node("GrantAbility", x.clone()))
            .collect();
        if given.is_empty() {
            return None;
        }
        // Wrong lowering (scenario mutant, CR 113.10): vigilance is given in their place.
        if crate::toggle::on("given-other-abilities-dropped") {
            given = vec![super::node(
                "GrantKeyword",
                super::node("Vigilance", Value::Null),
            )];
        }
        Some(super::replace_nodes(a, &mut |v| {
            let (before, after) = v.arr()?.split_at(v.arr()?.iter().position(says)?);
            Some(Value::Arr([before, &given, &after[1..]].concat()))
        }))
    })?;
    super::replace_members(card, &mut |k, _| {
        (k == "abilities").then(|| written.clone())
    })
}

/// "Has all activated / loyalty abilities of" a set of cards or permanents (CR 113.10, 606.2,
/// 613.1f), or each keyword of a list that an object of a set has. Abilities of other kinds, a limit
/// of the whole ("each of them only once each turn") and other sets are refused.
pub(super) fn gain_of(a: &Value) -> Result<Change, Refusal> {
    if a.get("once_each_turn") != Some(&Value::Bool(false)) {
        return Err("Change::GainAbilitiesOf once each turn".to_owned());
    }
    if a.get("spend_as").is_some_and(|v| *v != Value::Null) {
        return Err("Change::GainAbilitiesOf spend_as".to_owned());
    }
    let kinds = a.get("kinds").unwrap_or(&Value::Null);
    let objects = a.get("objects").unwrap_or(&Value::Null);
    match single_form(kinds) {
        Some("ActivatedAbility") => {
            let of = super::filter::the_exiled(objects).unwrap_or(objects);
            if let Some(set) = other_names(of)? {
                return Ok(Change::GainActivatedOf(Box::new(set)));
            }
            match super::filter::set(of)? {
                s @ gx_ir::filter::ObjSet::Zone {
                    zone: gx_ir::filter::Zone::Exile | gx_ir::filter::Zone::Graveyard,
                    ..
                } => Ok(Change::GainActivatedOf(Box::new(s))),
                s @ (gx_ir::filter::ObjSet::Top(_)
                | gx_ir::filter::ObjSet::Zone {
                    zone: gx_ir::filter::Zone::Battlefield,
                    players: None,
                    ..
                }) => Ok(Change::GainActivatedOf(Box::new(s))),
                _ => Err("Change::GainAbilitiesOf set".to_owned()),
            }
        }
        Some("LoyaltyAbility") => match super::filter::set(objects)? {
            s @ (gx_ir::filter::ObjSet::One(gx_ir::filter::ObjRef::Source)
            | gx_ir::filter::ObjSet::Zone {
                zone: gx_ir::filter::Zone::Battlefield,
                ..
            }) => Ok(Change::GainLoyaltyOf(Box::new(s))),
            _ => Err("Change::GainAbilitiesOf set".to_owned()),
        },
        _ => {
            let list = if kind(kinds) == Some("List") {
                args(kinds).arr().unwrap_or(&[])
            } else {
                &[]
            };
            // A ward's cost is a quality that no list names (CR 702.21a).
            let one = |t: &Value| {
                if kind(t) == Some("Term")
                    && args(t).get("family").and_then(Value::str) == Some("CheckHasable")
                    && args(t).get("form").and_then(Value::str) == Some("AnyProtectionFromColor")
                {
                    return Some(Keyword::Protection(0x1F));
                }
                lose::any_quality(t)
                    .ok()
                    .filter(|k| !matches!(k, Keyword::Ward(_)))
            };
            let keywords = list.iter().map(one).collect::<Option<Vec<_>>>();
            let keywords = keywords.filter(|k| !k.is_empty());
            Ok(Change::GainKeywordsOf(Box::new(
                gx_ir::change::KeywordsOf {
                    keywords: keywords.ok_or_else(|| "Change::GainAbilitiesOf kinds".to_owned())?,
                    set: super::filter::set(objects)?,
                },
            )))
        }
    }
}

/// "[Permanents] that don't have the same name as this creature" (CR 201.2a): the set `of` without that test, with
/// the test as a filter of the source's name. `None` for a set that says nothing of the kind.
fn other_names(of: &Value) -> Result<Option<gx_ir::filter::ObjSet>, Refusal> {
    use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
    let test = |v: &Value| {
        let named = (kind(v) == Some("Not")).then(|| args(v))?;
        let one = (kind(named) == Some("SharesNameWithAny")).then(|| args(named))?;
        (kind(one) == Some("One") && kind(args(one)) == Some("Source")).then_some(())
    };
    let (Some(a), Some("Zone")) = (of.get("args"), kind(of)) else {
        return Ok(None);
    };
    let filter = a.get("filter").filter(|f| kind(f) == Some("AllOf"));
    let Some(all) = filter.and_then(|f| args(f).arr()) else {
        return Ok(None);
    };
    let rest: Vec<Value> = all.iter().filter(|v| test(v).is_none()).cloned().collect();
    if rest.len() + 1 != all.len() {
        return Ok(None);
    }
    let since = crate::fields::mark();
    let narrowed = replaced(of, filter, &rest);
    let set = super::filter::set(&narrowed)?;
    crate::fields::read_rewritten(since, of, &narrowed);
    let ObjSet::Zone {
        zone: zone @ Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Ok(None);
    };
    let other = Filter::Not(Box::new(Filter::SharesNameWith(ObjRef::Source)));
    Ok(Some(ObjSet::Zone {
        zone,
        players: None,
        filter: Filter::AllOf(vec![filter, other]),
    }))
}

/// `v` with the arguments of the node `at` in it replaced by the list `with`.
fn replaced(v: &Value, at: Option<&Value>, with: &[Value]) -> Value {
    match v {
        Value::Obj(_) if Some(v) == at => Value::Obj(vec![
            ("kind".into(), Value::Str("AllOf".into())),
            ("args".into(), Value::Arr(with.to_vec())),
        ]),
        Value::Obj(all) => Value::Obj(
            all.iter()
                .map(|(k, v)| (k.clone(), replaced(v, at, with)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The `CheckHasable` form of a single-term `kinds` node (bare `Term` or one-element `List`).
fn single_form(v: &Value) -> Option<&str> {
    let term = if kind(v) == Some("List") {
        match args(v).arr() {
            Some([t]) => t,
            _ => return None,
        }
    } else {
        v
    };
    (kind(term) == Some("Term")
        && args(term).get("family").and_then(Value::str) == Some("CheckHasable"))
    .then(|| args(term).get("form").and_then(Value::str))
    .flatten()
}

/// Whether a `PlayerRule` change's one variant is `Prohibit`.
fn is_prohibit(a: &Value) -> bool {
    matches!(a.obj(), Some([(k, _)]) if k == "Prohibit")
}

/// The prohibition a `PlayerRule::Prohibit` names: `LoseGame` with no reason
/// is "can't lose the game" (`win: false`) and `WinGame` is "can't win the
/// game" (`win: true`); `GainLife`, `LoseLife` and `Draw` are "can't gain life", "can't lose
/// life" and "can't draw cards"; any other action refuses by its name (CR
/// 101.2, 104.3a, 104.2b, 119.7, 119.8, 121.3).
/// "Can't draw more than N cards each turn" (CR 121.2b).
pub(super) fn draw_limit(a: &Value) -> Option<Change> {
    let limit = a.get("LimitPerTurn")?;
    let n = (limit.get("amount")).filter(|n| kind(n) == Some("Constant"))?;
    let n = u8::try_from(args(n).int()?).ok().filter(|&n| n > 0)?;
    (limit.obj()?.len() == 2 && limit.get("action")?.str() == Some("Draw"))
        .then_some(Change::NoDraws(n))
}

fn prohibit(a: &Value) -> Result<Change, Refusal> {
    let Some([(k, action)]) = a.obj() else {
        return Err(format!("PlayerRule::{}", variant(a)));
    };
    if k != "Prohibit" {
        return Err(format!("PlayerRule::{k}"));
    }
    if action.str() == Some("WinGame") {
        return Ok(Change::ProhibitGameEnd { win: true });
    }
    if tag(action) == "LoseGame" {
        // A loss for a reason is a narrower rule: `player_rule` lowers the one for 0 or less life.
        let body = action.get("LoseGame").unwrap_or(&Value::Null);
        if !is_inert(body.get("reason").unwrap_or(&Value::Null)) {
            return Err(shape("prohibition reason"));
        }
        return Ok(Change::ProhibitGameEnd { win: false });
    }
    // CR 101.2, 119.7, 121.3: the gain or the draw does not happen.
    match action.str() {
        Some("GainLife") => return Ok(Change::NoLifeGain),
        Some("LoseLife") => return Ok(Change::NoLifeLoss),
        Some("Draw") => return Ok(Change::NoDraws(0)),
        _ => {}
    }
    // CR 614.17, 122.1: the player gets no such counters.
    if let Some(r) = super::rule::cant_happen(action, true) {
        return r.map(|r| Change::Rule(Box::new(r)));
    }
    Err(format!(
        "PlayerAction::{}",
        action.str().unwrap_or_else(|| tag(action))
    ))
}

/// Whether an unread static field carries no information (`null`, `[]`, `{}`,
/// `false`, or `0`).
pub(super) fn is_inert(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) | Value::Int(0) | Value::Uint(0) => true,
        Value::Arr(a) => a.is_empty(),
        Value::Obj(o) => o.is_empty(),
        _ => false,
    }
}

/// Refuses any key on `x` outside `read` (the keys the caller lowers) unless
/// its value is empty or inert (TC1-I363: no silent drops).
pub(in crate::lower) fn check_keys(x: &Value, read: &[&str]) -> Result<(), Refusal> {
    let Some(entries) = x.obj() else {
        return Ok(());
    };
    for (k, v) in entries {
        if !read.contains(&k.as_str()) && !is_inert(v) {
            return Err(shape(&format!("static with an unread key: {k}")));
        }
    }
    Ok(())
}

/// Lowers a `Static`: a cost modifier (CR 601.2f) is the `costred` family's, a rule for a
/// player `player_rule`'s, any other this module's.
pub fn by_family(x: &Value) -> Result<Ability, Refusal> {
    super::costred::ability(x)
        .or_else(|| super::player_rule::ability(x))
        .unwrap_or_else(|| ability(x))
}

/// The arguments of one `Ability::Static`.
pub fn ability(x: &Value) -> Result<Ability, Refusal> {
    // A characteristic-defining ability whose size is a count (CR 604.3a).
    if let Some(a) = super::cda::size_count(x) {
        return a;
    }
    if kind(x) != Some("Ordinary") {
        return Err(format!("StaticKind::{}", variant(x)));
    }
    check_keys(x, &["kind", "affected", "changes"])?;
    if let Some(s) = super::rule::blocked_as_though(x) {
        return s.map(Ability::Static);
    }
    if let Some(k) = super::rule::attached_only_to(x) {
        return k.map(Ability::Keyword);
    }
    let all_players = super::player_rule::all_events_cant_happen(
        x.get("changes").and_then(Value::arr).unwrap_or(&[]),
    );
    let affected = x.get("affected").unwrap_or(&Value::Null);
    let scope = match super::player_rule::past_hexproof(x, affected) {
        Some(s) => s?,
        None => match super::player_rule::whole_stack(x, affected) {
            Some(s) => s,
            None => scope_with(affected, all_players)?,
        },
    };
    let listed = x.get("changes").and_then(Value::arr).unwrap_or(&[]);
    if scope == Scope::Attached
        && let Some(a) = super::again::granted_to_attached(listed)
    {
        return a;
    }
    let changes = match lose::barred(listed) {
        Some(c) => vec![c?],
        None => listed
            .iter()
            .map(|c| match affected::size(c, &scope) {
                Some(own) => own.map(|c| vec![c]),
                None => super::grant::expand(c, change),
            })
            .collect::<Result<Vec<_>, _>>()?
            .concat(),
    };
    if changes.is_empty() {
        return Err(shape("static with no change"));
    }
    Ok(Ability::Static(StaticAbility {
        scope,
        changes,
        cond: None,
    }))
}

/// Whether `x` is a record whose non-inert keys are all in `read`.
fn keys_are(x: &Value, read: &[&str]) -> bool {
    x.obj().is_none_or(|entries| {
        entries
            .iter()
            .all(|(k, v)| read.contains(&k.as_str()) || is_inert(v))
    })
}

/// Refuses any non-inert key on a condition's arguments outside `read`.
pub(super) fn cond_keys(x: &Value, read: &[&str]) -> Result<(), Refusal> {
    let Some(entries) = x.obj() else {
        return Ok(());
    };
    for (k, v) in entries {
        if !read.contains(&k.as_str()) && !is_inert(v) {
            return Err(shape(&format!("condition with an unread key: {k}")));
        }
    }
    Ok(())
}

/// Whether `c` is `PlayerState { player: AbilityController, state: MaxSpeed }`.
pub(super) fn is_max_speed(c: &Value) -> bool {
    kind(c) == Some("PlayerState") && super::players::who::is_max_speed_you(args(c))
}

/// Whether `a` is a `Conditional` gated on the controller having max speed.
pub(super) fn is_max_speed_conditional(a: &Value) -> bool {
    kind(a) == Some("Conditional") && is_max_speed(args(a).get("condition").unwrap_or(&Value::Null))
}

/// CR 702.178a: "Max speed — [Activated | Triggered]" inside a `Conditional`.
fn max_speed_non_static(one: &Value) -> Option<Result<Ability, Refusal>> {
    use gx_ir::ability::ActCond;
    use gx_ir::effect::Effect;
    use gx_ir::filter::PlayerRef;
    use gx_ir::flow::Cond;

    let mut inner = one;
    while kind(inner) == Some("WithPresentation") {
        inner = args(inner).get("ability")?;
    }
    match kind(inner) {
        Some("Activated") => Some((|| {
            let Ability::Activated {
                cost,
                mut limits,
                body,
            } = super::ability::ability(inner)?
            else {
                return Err(shape("conditional then"));
            };
            if limits.cond.is_some() {
                return Err(shape("conditional limits"));
            }
            if !crate::toggle::on("max-speed-activation-gate-dropped") {
                limits.cond = Some(ActCond::MaxSpeed);
            }
            Ok(Ability::Activated { cost, limits, body })
        })()),
        Some("Triggered") => Some((|| {
            let Ability::Triggered { event, mut body } = super::ability::ability(inner)? else {
                return Err(shape("conditional then"));
            };
            if !crate::toggle::on("max-speed-trigger-gate-dropped") {
                let gate = Cond::MaxSpeed(PlayerRef::You);
                match body.effects.first_mut() {
                    Some(Effect::Intervening(Cond::OnEvent(_))) => {
                        return Err(shape("conditional trigger intervening"));
                    }
                    Some(Effect::Intervening(existing)) => {
                        *existing = Cond::All(vec![gate, existing.clone()]);
                    }
                    _ => body
                        .effects
                        .insert(0, Effect::Intervening(Cond::OnEvent(Box::new(gate)))),
                }
            }
            Ok(Ability::Triggered { event, body })
        })()),
        _ => None,
    }
}

/// "As long as this permanent is harnessed, it has [a triggered ability]" (CR 702.186b), of any test `c` of the
/// source: the permanent has the ability or not as the event happens (CR 603.2), and what has triggered resolves
/// whatever the source is by then (CR 113.7a). So it is that trigger with the condition on its event. `None` for
/// another ability than a trigger, or where `c` asks of anything but the source.
fn while_source_is(c: &Value, one: &Value) -> Option<Result<Ability, Refusal>> {
    let of_source = |c: &Value| {
        kind(c) == Some("ObjectMatches") && args(c).get("object").and_then(kind) == Some("Source")
    };
    let all = match kind(c) {
        Some("AllOf") => args(c).arr()?.iter().all(of_source),
        _ => of_source(c),
    };
    if kind(one) != Some("Triggered") || !all {
        return None;
    }
    // Wrong lowering (CR 702.186b): it has the ability whatever it is.
    if crate::toggle::on("source-test-of-a-trigger-dropped") {
        return Some(super::ability::ability(one));
    }
    use super::players::took::obj;
    let x = args(one);
    let asked = obj(&[("condition", c.clone()), ("event", x.get("event")?.clone())]);
    let event = obj(&[("Filtered", asked)]);
    let asked = super::anyof::with(one, "args", &super::anyof::with(x, "event", &event));
    Some(super::ability::ability(&asked))
}

/// The arguments of one `Ability::Conditional` (CR 611.3a, 702.178a): its
/// `then` holds one `Static` (or, for max speed, one `Activated` or
/// `Triggered` ability; for a test of the source, one `Triggered`), which carries the condition it names. A `then` of two
/// or more statics is the card path's [`conditional_list`]; what reaches here
/// is one item, or an empty list, which keeps `shape:conditional list`.
pub fn conditional(x: &Value) -> Result<Ability, Refusal> {
    cond_keys(x, &["condition", "then", "otherwise"])?;
    if !is_inert(x.get("otherwise").unwrap_or(&Value::Null)) {
        return Err(shape("conditional otherwise"));
    }
    let then = x.get("then").and_then(Value::arr).unwrap_or(&[]);
    let [one] = then else {
        return Err(shape("conditional list"));
    };
    // CR 615.1, 122.1: a counter-rider prevention while this has a counter.
    if let Some(r) = super::replace_counter::conditional(x) {
        return r;
    }
    let c = x.get("condition").unwrap_or(&Value::Null);
    // An entry that asks what its player controls is its own entry with that test (CR 614.12).
    if let Some(e) = super::enter::under(c, one) {
        return e;
    }
    if is_max_speed(c)
        && let Some(r) = max_speed_non_static(one)
    {
        return r;
    }
    if let Some(r) = while_source_is(c, one) {
        return r;
    }
    // CR 603.2d, 611.3a: the conditional form of an extra trigger gates the
    // extra trigger, not a static's effect.
    if kind(one) == Some("TriggerRule") {
        return again_when(c, one);
    }
    if kind(one) != Some("Static") {
        return Err(format!("Ability::{}", kind(one).unwrap_or("?")));
    }
    gated(c, one, false)
}

/// The static ability `one` under the condition `c`, or with `invert` while that does not hold (CR 611.3a).
fn gated(c: &Value, one: &Value, invert: bool) -> Result<Ability, Refusal> {
    let gate = |s: &StaticAbility| cond(c, s).map(|g| if invert { negate(g) } else { g });
    match super::ability::ability(one)? {
        Ability::Static(mut s) => {
            let when = gate(&s)?;
            // CR 510.1a: the rule itself is about a power below 0, and says nothing without that.
            if matches!(s.changes.as_slice(), [Change::Rule(r)] if **r == Rule::PositivePower) {
                let below = Filter::Compare(Prop::Power, Cmp::Lt, Num::Fixed(0));
                return (when == StaticCond::SourceMatches(Box::new(below)))
                    .then_some(Ability::Static(s))
                    .ok_or_else(|| shape("assigned as a positive power"));
            }
            s.cond = Some(when);
            Ok(Ability::Static(s))
        }
        // CR 601.2f, 611.3a: "during your turn, spells you cast cost {1} less to cast".
        Ability::CostMod(mut m) => {
            m.cond = Some(gate(&no_change())?);
            Ok(Ability::CostMod(m))
        }
        _ => Err(shape("conditional then")),
    }
}

/// A static that changes nothing: what a condition is read beside when it is no layer's.
fn no_change() -> StaticAbility {
    StaticAbility {
        scope: Scope::This,
        changes: Vec::new(),
        cond: None,
    }
}

/// Flash that a card itself has while `c` holds (CR 702.8a, 611.3a).
pub(super) fn own_flash(c: &Value) -> Result<Ability, Refusal> {
    let mut s = StaticAbility {
        scope: Scope::This,
        changes: vec![Change::GrantKeyword(Keyword::Flash)],
        cond: None,
    };
    s.cond = Some(cond(c, &s)?);
    Ok(Ability::Static(s))
}

/// The extra-trigger ability `one` with the condition `c` on it (CR 603.2d).
fn again_when(c: &Value, one: &Value) -> Result<Ability, Refusal> {
    let Ability::TriggersAgain(mut t) = super::again::ability(args(one))? else {
        return Err(shape("conditional then"));
    };
    t.condition = Some(cond(c, &no_change())?);
    Ok(Ability::TriggersAgain(t))
}

/// The abilities one printed ability `a` lowers to when it is a `Conditional`
/// whose `then` holds two or more statics or whose `otherwise` is non-inert
/// (CR 611.3a): one static per item in `then` order followed by `otherwise`
/// order, `then` carrying the condition and `otherwise` carrying its negation.
/// `None` for the single-ability path: not a `Conditional`, an empty `then`
/// (keeps `shape:conditional list` / `shape:conditional otherwise`), or one
/// `then` item with an inert `otherwise` ([`conditional`]). Any item that is
/// not a `Static`, and the condition on each item, refuse as [`conditional`]
/// refuses them.
pub fn conditional_list(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Conditional") {
        return None;
    }
    let x = args(a);
    let then = x.get("then").and_then(Value::arr).unwrap_or(&[]);
    let otherwise = x.get("otherwise").unwrap_or(&Value::Null);
    if then.is_empty() || (then.len() < 2 && is_inert(otherwise)) {
        return None;
    }
    Some(split_list(x, then, otherwise))
}

/// A static that gives protection from each of the colours of what it affects, or among the objects of a
/// set (CR 702.16a, 611.3a): one static for each colour, over what has that colour or while the set has
/// one of that colour. `None` for any other ability.
pub(super) fn protection_from_colours(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    use super::mech::{ColoursOf, each_colour};
    if kind(a) != Some("Static") {
        return None;
    }
    let x = args(a);
    let [c] = x.get("changes")?.arr()? else {
        return None;
    };
    let (of, each) = each_colour(c)?;
    let one = |(test, change): &(Value, Value)| {
        let since = crate::fields::mark();
        let whole = super::anyof::with(x, "changes", &Value::Arr(vec![change.clone()]));
        let Ability::Static(mut s) = ability(&whole)? else {
            return Err(shape("protection from colours"));
        };
        crate::fields::read_rewritten(since, x, &whole);
        let test = super::filter::filter(test)?;
        match &of {
            // Wrong lowering (scenario mutant): from every colour, whatever it has.
            _ if crate::toggle::on("protection-from-colours-it-lacks") => {}
            ColoursOf::Affected => match &mut s.scope {
                Scope::Objects(gx_ir::filter::ObjSet::Zone { filter, .. }) => {
                    *filter = super::filter::and(filter.clone(), test);
                }
                _ => return Err("engine:protection quality".into()),
            },
            ColoursOf::Among(set) => {
                let mut set = super::filter::set(set)?;
                let gx_ir::filter::ObjSet::Zone { filter, .. } = &mut set else {
                    return Err("engine:protection quality".into());
                };
                *filter = super::filter::and(filter.clone(), test);
                s.cond = Some(gate::counted(&set, 1)?);
            }
            ColoursOf::One(_) => return Err("engine:protection quality".into()),
        }
        Ok(Ability::Static(s))
    };
    Some(each.iter().map(one).collect())
}

/// Negates a static condition, collapsing a double negation so
/// `StaticCond::Not` stays one level deep (CR 611.3a).
fn negate(c: StaticCond) -> StaticCond {
    match c {
        StaticCond::Not(inner) => *inner,
        StaticCond::HostControllerIsMonarch => StaticCond::HostControllerNotMonarch,
        StaticCond::HostControllerNotMonarch => StaticCond::HostControllerIsMonarch,
        other => StaticCond::Not(Box::new(other)),
    }
}

/// One static per item of a `Conditional`'s `then` and (when present)
/// `otherwise` lists, each with the condition computed for its own static
/// (CR 611.3a: the condition reads the static, so it is never shared from
/// another item; `otherwise` items carry its negation).
fn split_list(x: &Value, then: &[Value], otherwise: &Value) -> Result<Vec<Ability>, Refusal> {
    cond_keys(x, &["condition", "then", "otherwise"])?;
    let else_items = if is_inert(otherwise) {
        &[][..]
    } else if let Some(arr) = otherwise.arr() {
        arr
    } else {
        return Err(shape("conditional otherwise"));
    };
    let c = x.get("condition").unwrap_or(&Value::Null);
    let mut out = Vec::with_capacity(then.len() + else_items.len());
    for (items, invert) in [(then, false), (else_items, true)] {
        for one in items {
            if kind(one) == Some("Replacement")
                && let Some(r) = super::replace_counter::when_one(c, one, invert)
            {
                out.push(r?);
                continue;
            }
            if kind(one) != Some("Static") {
                return Err(format!("Ability::{}", kind(one).unwrap_or("?")));
            }
            out.push(gated(c, one, invert)?);
        }
    }
    Ok(out)
}
