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
//! 119.1); a `then` of two or more statics is one static per item, each
//! carrying that same condition, through [`conditional_list`] (one printed
//! sentence with several static effects under one condition, CR 611.3a);
//! an "unless" on that static's own attack and block restrictions is
//! [`StaticCond::NoOtherPower`] (CR 508.1c, 509.1b), and a `Compare` of the
//! controller's life against their `StartingLife` plus a constant is
//! [`StaticCond::LifeOverStart`] (CR 119.1, 103.4); a `PlayerIsActive` of the
//! ability's controller is [`StaticCond::DuringYourTurn`] (CR 102.1, 500.1). Any `otherwise` branch and
//! every condition this module does not read keep their refusals.
//! Everything else refuses by its kind name:
//! another static kind (`StaticKind::*`), another change (`Change::*`), a pump
//! amount that is not a constant (`Expr::*`), any other object reference
//! (`ObjectRef::*`, `ObjectSet::*`), and any unread key on the static
//! object whose value is not null, empty, `false`, or `0`
//! (`shape:static with an unread key: <key>`). Whether the engine can run what lowers
//! is decided by `gx-compile::statics`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{card_type, set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, ObjSet, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::Value as Num;
use std::cell::RefCell;

mod gate;

/// The parser kinds this module has a case for (joined to `LOWERED`).
/// `ObjectRef::AttachedTo` is lowered globally in `lower::filter` (and
/// listed in `LOWERED`), as is `ObjectRef::AttachedToCurrentOrLastKnown`.
/// `Expr::StartingLife` is read only as the `Add` base of a `Compare` test
/// ([`starting_bonus`]); it is never a number expression in the IR (CR
/// 119.1, 103.4).
pub const KINDS: [&str; 14] = [
    "Ability::Static",
    "Ability::Conditional",
    "StaticKind::Ordinary",
    "EffectSubjects::Objects",
    "Change::Pump",
    "Change::GrantKeyword",
    "Change::GrantAbility",
    "Change::SetController",
    "Condition::ObjectMatches",
    "Condition::Controls",
    "Condition::PlayerIsActive",
    "Condition::Compare",
    "Condition::Not",
    "Expr::StartingLife",
];

std::thread_local! {
    /// The card types of the face being lowered (CR 205.2), set by
    /// [`with_self_types`]: a count that excludes its own source ("another
    /// artifact you control") lowers only when the source is not of the
    /// counted type, so dropping the exclusion changes nothing.
    static SELF_TYPES: RefCell<Vec<CardType>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` with `types` as the card types of the face it lowers; the previous
/// types come back afterwards. [`super::lower`] sets them for every face.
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
/// `Players` a prohibition of a game end names (CR 101.2, 104.3a, 104.2b).
pub(super) fn scope(affected: &Value) -> Result<Scope, Refusal> {
    let Some([(k, objs)]) = affected.obj() else {
        return Err(format!("EffectSubjects::{}", tag(affected)));
    };
    if k == "Players" {
        let players = super::filter::player_set(objs)?;
        return match players {
            PlayerSet::One(PlayerRef::You) | PlayerSet::Opponents(PlayerRef::You) => {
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

/// A pump amount: a constant (CR 613.4c); a count or a product of one lowers
/// through [`counted_pump`] when it is a counted pump's, else refuses by its
/// expression kind.
fn amount(v: &Value) -> Result<Amount, Refusal> {
    match kind(v) {
        Some("Constant") => args(v)
            .int()
            .and_then(|n| i16::try_from(n).ok())
            .map(Amount::Fixed)
            .ok_or_else(|| shape("pump amount")),
        other => Err(format!("Expr::{}", other.unwrap_or("?"))),
    }
}

/// A pump whose two sides are the very same count (CR 613.4c, 107.1a): "gets
/// +1/+1 for each ..." lowers to a counted pump, `Change::PumpExpr` of that
/// count on both sides. `None` for any other pair, which keeps its own
/// refusal: a static part carries no multiplier past the count itself, so only
/// a bare `CountObjects` or a count times the constant 1 lowers.
fn counted_pump(power: &Value, toughness: &Value) -> Option<Result<Change, Refusal>> {
    if power != toughness {
        return None;
    }
    let set = count_of(power)?;
    Some(Ok(Change::PumpExpr {
        power: Num::Count(Box::new(set.clone())),
        toughness: Num::Count(Box::new(set)),
    }))
}

/// The set a counted pump's side counts, when it is a bare count or a count
/// times the constant 1.
fn count_of(v: &Value) -> Option<ObjSet> {
    counting(super::filter::number(v).ok()?)
}

/// The set bare number `n` counts, or `None` for any other number.
fn counting(n: Num) -> Option<ObjSet> {
    match n {
        Num::Count(set) => Some(*set),
        Num::Expr(e) => match *e {
            Expr::Mul(a, b) => match (a, b) {
                (Num::Fixed(1), one) | (one, Num::Fixed(1)) => match one {
                    Num::Count(set) => Some(*set),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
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
fn change(c: &Value) -> Result<Change, Refusal> {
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
            // A pump of one count on both sides is the same count per object
            // (CR 613.4c).
            if let Some(c) = counted_pump(p, t) {
                return c;
            }
            Ok(Change::Pump {
                power: amount(p)?,
                toughness: amount(t)?,
            })
        }
        // CR 702.16a: protection from colours; another quality refuses in the compile.
        Some("GrantKeyword") if kind(super::ability::keyword_node(a)) == Some("Protection") => {
            super::mech::protection(args(super::ability::keyword_node(a))).map(Change::GrantKeyword)
        }
        Some("GrantKeyword") => {
            let n = kind(super::ability::keyword_node(a)).unwrap_or("?");
            let k = Keyword::of(n).ok_or_else(|| format!("Keyword::{n}"))?;
            grantable(k).map(Change::GrantKeyword)
        }
        Some("GrantAbility") => {
            super::lanes::m1_l22::granted_exalted(a).unwrap_or_else(|| super::grant::change(a))
        }
        // Layer 2 (CR 613.1b): the static's controller controls the object.
        Some("SetController") => match kind(a) {
            Some("AbilityController") => Ok(Change::Control),
            other => Err(format!("PlayerRef::{}", other.unwrap_or("?"))),
        },
        // A rule of a seat: only "can't lose" and "can't win" the game have a
        // home here (CR 101.2, 104.3a, 104.2b); every other rule keeps its
        // `Change::PlayerRule` refusal.
        Some("PlayerRule") if is_prohibit(a) => prohibit(a),
        other => super::cda::change(c)
            .or_else(|| super::rule::change(c))
            .unwrap_or_else(|| Err(format!("Change::{}", other.unwrap_or("?")))),
    }
}

/// Whether a `PlayerRule` change's one variant is `Prohibit`.
fn is_prohibit(a: &Value) -> bool {
    matches!(a.obj(), Some([(k, _)]) if k == "Prohibit")
}

/// The prohibition a `PlayerRule::Prohibit` names: `LoseGame` with no reason
/// is "can't lose the game" (`win: false`) and `WinGame` is "can't win the
/// game" (`win: true`); any other action refuses by its name (CR 101.2,
/// 104.3a, 104.2b).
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
        // No card in the four decks fills the reason; a loss for a reason is
        // a narrower rule and keeps its own refusal.
        let body = action.get("LoseGame").unwrap_or(&Value::Null);
        if !is_inert(body.get("reason").unwrap_or(&Value::Null)) {
            return Err(shape("prohibition reason"));
        }
        return Ok(Change::ProhibitGameEnd { win: false });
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
pub(super) fn check_keys(x: &Value, read: &[&str]) -> Result<(), Refusal> {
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
    let scope = scope(x.get("affected").unwrap_or(&Value::Null))?;
    let changes = x
        .get("changes")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .map(change)
        .collect::<Result<Vec<_>, _>>()?;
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
fn cond_keys(x: &Value, read: &[&str]) -> Result<(), Refusal> {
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

/// The arguments of one `Ability::Conditional` (CR 611.3a): its `then` holds
/// exactly one `Static`, which carries the condition it names. A `then` of two
/// or more is the card path's [`conditional_list`]; what reaches here is one
/// item, or an empty list, which keeps `shape:conditional list`.
pub fn conditional(x: &Value) -> Result<Ability, Refusal> {
    cond_keys(x, &["condition", "then", "otherwise"])?;
    if !is_inert(x.get("otherwise").unwrap_or(&Value::Null)) {
        return Err(shape("conditional otherwise"));
    }
    let then = x.get("then").and_then(Value::arr).unwrap_or(&[]);
    let [one] = then else {
        return Err(shape("conditional list"));
    };
    if kind(one) != Some("Static") {
        return Err(format!("Ability::{}", kind(one).unwrap_or("?")));
    }
    let Ability::Static(mut s) = super::ability::ability(one)? else {
        return Err(shape("conditional then"));
    };
    s.cond = Some(cond(x.get("condition").unwrap_or(&Value::Null), &s)?);
    Ok(Ability::Static(s))
}

/// The abilities one printed ability `a` lowers to when it is a `Conditional`
/// whose `then` holds two or more statics (CR 611.3a): one static per item,
/// each carrying the one condition the `Conditional` names, in `then` order.
/// One printed sentence with several static effects under one condition says
/// exactly what that many statics with that condition say. `None` for today's
/// path: not a `Conditional`, or a `then` of fewer than two items (one item is
/// [`conditional`]'s, and an empty list stays its `shape:conditional list`).
/// Any item that is not a `Static`, and the condition on each item, refuse as
/// [`conditional`] refuses them.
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
    if then.len() < 2 {
        return None;
    }
    Some(split_list(x, then))
}

/// One static per item of a `Conditional`'s `then` list, each with the
/// `Conditional`'s condition computed for its own static (CR 611.3a: the
/// condition reads the static, so it is never shared from another item).
fn split_list(x: &Value, then: &[Value]) -> Result<Vec<Ability>, Refusal> {
    cond_keys(x, &["condition", "then", "otherwise"])?;
    if !is_inert(x.get("otherwise").unwrap_or(&Value::Null)) {
        return Err(shape("conditional otherwise"));
    }
    let mut out = Vec::with_capacity(then.len());
    for one in then {
        if kind(one) != Some("Static") {
            return Err(format!("Ability::{}", kind(one).unwrap_or("?")));
        }
        let Ability::Static(mut s) = super::ability::ability(one)? else {
            return Err(shape("conditional then"));
        };
        s.cond = Some(cond(x.get("condition").unwrap_or(&Value::Null), &s)?);
        out.push(Ability::Static(s));
    }
    Ok(out)
}

/// The one condition `c` lowers to, or its `Condition::` kind refusal; a kind
/// this module reads but in a shape it does not keeps that kind's refusal, or
/// the shape the shape rules name.
fn cond(c: &Value, s: &StaticAbility) -> Result<StaticCond, Refusal> {
    let refuse = || format!("Condition::{}", kind(c).unwrap_or("?"));
    let a = args(c);
    // "As long as you control ...", a count of one card type or a commander
    // you own.
    if let Some(v) = super::flow::controls(c) {
        if kind(c) == Some("Controls") {
            cond_keys(a, &["player", "filter", "minimum"])?;
        }
        return controls(&v);
    }
    match kind(c) {
        // "As long as this is untapped" (CR 110.5) or "as long as this is
        // attacking" (CR 506.4, 611.3a): a source-state condition the engine
        // reads at each declaration.
        Some("ObjectMatches") => {
            cond_keys(a, &["object", "filter"])?;
            let f = a.get("filter").unwrap_or(&Value::Null);
            let source = kind(a.get("object").unwrap_or(&Value::Null)) == Some("Source");
            if source && kind(f) == Some("Not") && kind(args(f)) == Some("Tapped") {
                Ok(StaticCond::SourceUntapped)
            } else if source && kind(f) == Some("Attacking") {
                Ok(StaticCond::SourceAttacking)
            } else {
                Err(refuse())
            }
        }
        // "During your turn" (CR 102.1, 500.1, 611.3a): the static's controller
        // is the active player. Another player's turn is no lowering here.
        Some("PlayerIsActive") if kind(a) == Some("AbilityController") => {
            Ok(StaticCond::DuringYourTurn)
        }
        // The `Not` around that count is the "unless" lift of the static's own
        // attack and block restrictions (CR 508.1c, 509.1b).
        Some("Not") => {
            let n = other_power(a).ok_or_else(refuse)?;
            unless(s)?;
            Ok(StaticCond::NoOtherPower(n))
        }
        // A number comparison: a controller's count of one card type
        // (CR 611.3a) or their life total (CR 119.1).
        Some("Compare") => compare(c),
        _ => Err(refuse()),
    }
}

/// The count or commander condition a "controls" reading `v` names, or its
/// kind refusal (CR 611.3a, 903.3; the name is the parser's until schema 238).
fn controls(v: &super::flow::Controls<'_>) -> Result<StaticCond, Refusal> {
    let refuse = || "Condition::Controls".to_owned();
    if kind(v.player) != Some("AbilityController") {
        return Err(refuse());
    }
    let n = u8::try_from(v.minimum).map_err(|_| refuse())?;
    let f = v.filter;
    if n == 1 && commander_you_own(f) {
        return Ok(StaticCond::ControlsCommander);
    }
    // CR 611.3a, 109.4: any other filter is counted whole (`gate`).
    counted_type(f).map_or_else(
        |_| gate::controls_where(f, n),
        |t| Ok(StaticCond::ControlsAtLeast(t, n)),
    )
}

/// Whether `f` is "a commander you own" (CR 903.3): `State/Commander` and
/// `OwnedBy` the ability's controller, in either order.
fn commander_you_own(f: &Value) -> bool {
    let xs = (kind(f) == Some("AllOf"))
        .then(|| args(f).arr())
        .flatten()
        .unwrap_or(&[]);
    xs.len() == 2
        && xs
            .iter()
            .any(|x| kind(x) == Some("State") && args(x).str() == Some("Commander"))
        && xs.iter().any(owned_by_controller)
}

/// Whether `x` is `OwnedBy` the ability's controller.
fn owned_by_controller(x: &Value) -> bool {
    kind(x) == Some("OwnedBy") && kind(args(args(x))) == Some("AbilityController")
}

/// The one card type a `Controls` count names: a bare `CardType`, or an
/// `AllOf` of one, optionally excluding the source. The exclusion is dropped
/// only when the source is not of that type (CR 611.3a).
fn counted_type(f: &Value) -> Result<CardType, Refusal> {
    let refuse = || "Condition::Controls".to_owned();
    let (node, other) = match kind(f) {
        Some("CardType") => (f, false),
        Some("AllOf") => {
            let mut node = None;
            let mut other = false;
            for x in args(f).arr().unwrap_or(&[]) {
                match kind(x) {
                    Some("CardType") if node.is_none() => node = Some(x),
                    Some("Not") if !other && same_object_source(args(x)) => other = true,
                    _ => return Err(refuse()),
                }
            }
            (node.ok_or_else(refuse)?, other)
        }
        _ => return Err(refuse()),
    };
    let t = card_type(args(node).str().unwrap_or("?")).map_err(|_| refuse())?;
    if other && SELF_TYPES.with(|types| types.borrow().contains(&t)) {
        return Err(refuse());
    }
    Ok(t)
}

/// Whether `x` is `SameObject` its source.
fn same_object_source(x: &Value) -> bool {
    kind(x) == Some("SameObject") && kind(args(x)) == Some("Source")
}

/// The `Compare` conditions this module reads (CR 611.3a, 119.1), or the
/// shape a counted set without its controller clause keeps.
fn compare(c: &Value) -> Result<StaticCond, Refusal> {
    let a = args(c);
    let refuse = || "Condition::Compare".to_owned();
    cond_keys(a, &["left", "test"])?;
    let t = a.get("test").unwrap_or(&Value::Null);
    if kind(t) != Some("Compare") {
        return Err(refuse());
    }
    let left = a.get("left").unwrap_or(&Value::Null);
    if let Some(n) = at_least(args(t)) {
        return match kind(left) {
            Some("CountObjects") => {
                gate::yard_at_least(left, n).unwrap_or_else(|| counted_control(left, n))
            }
            Some("PlayerNumber") => life_at_least(args(left), n),
            _ => Err(refuse()),
        };
    }
    // A threshold over the seat's recorded start (CR 119.1, 103.4): the bonus
    // is a constant, and only the controller's own life total reads it.
    let Some(k) = starting_bonus(args(t)) else {
        return Err(refuse());
    };
    if kind(left) != Some("PlayerNumber") || !controller_life(args(left)) {
        return Err(refuse());
    }
    Ok(StaticCond::LifeOverStart(k))
}

/// The constant `n` a `Compare` test asserts at least, or `None` for any other
/// comparison or value.
fn at_least(t: &Value) -> Option<u8> {
    if !keys_are(t, &["comparison", "value"])
        || t.get("comparison").and_then(Value::str) != Some("GreaterOrEqual")
    {
        return None;
    }
    let v = t.get("value")?;
    (kind(v) == Some("Constant"))
        .then(|| v.get("args")?.int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
}

/// The least `k` a `Compare` test asks of the seat's life over its starting
/// life, or `None` for any other value (CR 119.1, 103.4): "at least `k` more
/// life than your starting life total" is the one constant over the recorded
/// start, "greater than or equal to your starting life total" is 0, and a
/// strict "greater than" asks one more (life totals are integers). A start for
/// another player, a difference or a second term is no condition this
/// lowering reads.
fn starting_bonus(t: &Value) -> Option<u8> {
    let strict = match t.get("comparison").and_then(Value::str) {
        Some("GreaterOrEqual") => 0,
        Some("Greater") if !crate::toggle::on("strict-start-life-reads-at-least") => 1,
        Some("Greater") => 0,
        _ => return None,
    };
    if !keys_are(t, &["comparison", "value"]) {
        return None;
    }
    let v = t.get("value")?;
    let (base, k) = if kind(v) == Some("StartingLife") {
        (v, 0)
    } else {
        let [base, bonus] = (kind(v) == Some("Add")).then(|| args(v).arr()).flatten()? else {
            return None;
        };
        if kind(bonus) != Some("Constant") {
            return None;
        }
        (base, bonus.get("args")?.int().filter(|k| *k != 0)?)
    };
    if kind(base) != Some("StartingLife") || kind(args(base)) != Some("AbilityController") {
        return None;
    }
    u8::try_from(k + strict).ok()
}

/// A battlefield set of one card type its controller controls, as a
/// `CountObjects` left side (CR 611.3a): the controller clause is what makes
/// it the controller's count, so without it the shape refuses.
fn counted_control(v: &Value, n: u8) -> Result<StaticCond, Refusal> {
    let refuse = || shape("static count");
    let set = args(v);
    let a = args(set);
    let scope = a.get("scope").unwrap_or(&Value::Null);
    if kind(set) != Some("Zone")
        || scope.get("Shared").and_then(Value::str) != Some("Battlefield")
        || a.get("kind").and_then(Value::str) != Some("Permanent")
    {
        return Err(refuse());
    }
    let f = a.get("filter").unwrap_or(&Value::Null);
    if kind(f) != Some("AllOf") {
        return Err(refuse());
    }
    let (mut node, mut controlled) = (None, false);
    for x in args(f).arr().unwrap_or(&[]) {
        match kind(x) {
            Some("CardType") if node.is_none() => node = Some(x),
            Some("ControlledBy")
                if !controlled && kind(args(args(x))) == Some("AbilityController") =>
            {
                controlled = true;
            }
            _ => return Err(refuse()),
        }
    }
    match (node, controlled) {
        (Some(node), true) => card_type(args(node).str().unwrap_or("?"))
            .map(|t| StaticCond::ControlsAtLeast(t, n))
            .map_err(|_| refuse()),
        _ => Err(refuse()),
    }
}

/// Whether `a` is `PlayerNumber` `Life` for the ability's controller
/// (CR 119.1).
fn controller_life(a: &Value) -> bool {
    keys_are(a, &["number", "player"])
        && a.get("number").and_then(Value::str) == Some("Life")
        && kind(a.get("player").unwrap_or(&Value::Null)) == Some("AbilityController")
}

/// "You have at least `n` life" (CR 119.1).
fn life_at_least(a: &Value, n: u8) -> Result<StaticCond, Refusal> {
    if !controller_life(a) {
        return Err("Condition::Compare".to_owned());
    }
    Ok(StaticCond::LifeAtLeast(n))
}

/// The power `n` of "you control another creature with power `n` or greater",
/// when `c` is that "controls" reading (CR 508.1c, 509.1b).
fn other_power(c: &Value) -> Option<u8> {
    let v = super::flow::controls(c)?;
    let unread =
        kind(c) == Some("Controls") && !keys_are(args(c), &["player", "filter", "minimum"]);
    if unread || kind(v.player) != Some("AbilityController") || v.minimum != 1 {
        return None;
    }
    let mut creature = false;
    let mut other = false;
    let mut n = None;
    for x in args(v.filter).arr()? {
        match kind(x) {
            Some("CardType") if !creature => creature = args(x).str()? == "Creature",
            Some("Not") if !other && same_object_source(args(x)) => other = true,
            Some("Property") if n.is_none() => n = Some(power_at_least(args(x))?),
            _ => return None,
        }
    }
    (creature && other).then_some(n?)
}

/// The power `n` a `Property` `Power` test asserts at least, or `None`.
fn power_at_least(a: &Value) -> Option<u8> {
    if !keys_are(a, &["property", "test"]) || a.get("property")?.str()? != "Power" {
        return None;
    }
    let t = a.get("test")?;
    (kind(t) == Some("Compare"))
        .then(|| at_least(args(t)))
        .flatten()
}

/// The "unless" holds only for a static whose every change is its own attack
/// or block restriction (CR 508.1c, 509.1b): the restriction always applies,
/// and combat lifts it at declaration.
fn unless(s: &StaticAbility) -> Result<(), Refusal> {
    let restricted = |c: &Change| match c {
        Change::Rule(r) => matches!(**r, Rule::CantAttack | Rule::CantBlock),
        _ => false,
    };
    if s.scope != Scope::This || s.changes.is_empty() || !s.changes.iter().all(restricted) {
        return Err(shape("unless static"));
    }
    Ok(())
}
