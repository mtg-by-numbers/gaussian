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
use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, ObjRef, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};
use gx_ir::value::Value as Num;
use std::cell::RefCell;

mod cond;
mod gate;
pub(in crate::lower) use cond::over_start;
pub(super) mod lose;
mod object;
mod tree;
pub(super) mod yard;

/// The parser kinds this module has a case for (joined to `LOWERED`).
/// `ObjectRef::AttachedTo` is lowered globally in `lower::filter` (and
/// listed in `LOWERED`), as is `ObjectRef::AttachedToCurrentOrLastKnown`.
/// `Expr::StartingLife` is read only as the `Add` base of a `Compare` test
/// ([`starting_bonus`]); it is never a number expression in the IR (CR
/// 119.1, 103.4).
pub const KINDS: [&str; 44] = [
    // "As long as it's attacking alone" (CR 506.6), `object::matches`.
    "ObjectState::AttackingAlone",
    "Ability::Static",
    "Ability::Conditional",
    "StaticKind::Ordinary",
    "EffectSubjects::Objects",
    "Change::Pump",
    "Change::GrantKeyword",
    "Change::GrantAbility",
    "Change::LosesAbility",
    "Change::SetController",
    "Condition::ObjectMatches",
    "Condition::PlayerIsActive",
    "Condition::Compare",
    "Condition::Not",
    "Expr::StartingLife",
    "Operand::Term[CheckHasable/Flying]",
    "Operand::Term[CheckHasable/Reach]",
    "Operand::Term[CheckHasable/FirstStrike]",
    "Operand::Term[CheckHasable/DoubleStrike]",
    "Operand::Term[CheckHasable/Deathtouch]",
    "Operand::Term[CheckHasable/Lifelink]",
    "Operand::Term[CheckHasable/Trample]",
    "Operand::Term[CheckHasable/Vigilance]",
    "Operand::Term[CheckHasable/Haste]",
    "Operand::Term[CheckHasable/Menace]",
    "Operand::Term[CheckHasable/Defender]",
    "Operand::Term[CheckHasable/Indestructible]",
    "Operand::Term[CheckHasable/Infect]",
    "Operand::Term[CheckHasable/Wither]",
    "Operand::Term[CheckHasable/Fear]",
    "Operand::Term[CheckHasable/Intimidate]",
    "Operand::Term[CheckHasable/Shadow]",
    "Operand::Term[CheckHasable/Horsemanship]",
    "Operand::Term[CheckHasable/Skulk]",
    "Operand::Term[CheckHasable/Decayed]",
    "Operand::Term[CheckHasable/Flash]",
    "Operand::Term[CheckHasable/AnyHexproof]",
    "Operand::Term[CheckHasable/Shroud]",
    "Operand::Term[CheckHasable/Exalted]",
    "Operand::Term[CheckHasable/Flanking]",
    "Operand::Term[CheckHasable/Phasing]",
    "Operand::Term[CheckHasable/AnyProtection]",
    "Operand::Term[CheckHasable/AnyWard]",
    "Operand::Term[CheckHasable/AnyLandwalk]",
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

/// A pump whose sides read one count with signed integer multipliers in
/// `-8..=7` (CR 613.4c, 107.1a), including `0` on one side ("gets -1/+0 for
/// each ..."): lowers to `Change::PumpExpr`. The count is a set of objects or
/// the counters of one kind on the static's own source (CR 122.1, 604.3).
/// `None` for any other pair, which keeps its own refusal.
fn counted_pump(power: &Value, toughness: &Value) -> Option<Result<Change, Refusal>> {
    let (sp, p_set) = scaled_count(power)?;
    let (st, t_set) = scaled_count(toughness)?;
    let set = match (p_set, t_set) {
        (Some(a), Some(b)) if a == b => a,
        (Some(a), None) | (None, Some(a)) => a,
        _ => return None,
    };
    let side = |k: i8, s: Num| match k {
        0 => Num::Fixed(0),
        1 => s,
        k => Num::Expr(Box::new(Expr::Mul(Num::Fixed(i32::from(k)), s))),
    };
    Some(Ok(Change::PumpExpr {
        power: side(sp, set.clone()),
        toughness: side(st, set),
    }))
}

/// Whether `n` is a count a static pump reads: a set of objects, the counters
/// of one kind on the source (CR 122.1; a count of every kind, or of another
/// object, keeps its refusal), or the controller's own this-turn tally (CR
/// 613.4c, 121.2: "for each card you've drawn this turn"; the compile admits
/// the tallies the turn always keeps).
fn countable(n: &Num) -> bool {
    match n {
        Num::Count(_) => true,
        Num::Expr(e) => matches!(
            **e,
            // CR 305.6, 105.2: the basic land types or colours among a set.
            Expr::Distinct(_, DistinctProp::BasicLandTypes | DistinctProp::Colours)
                | Expr::CountersOn(Some(_), ObjRef::Source)
                | Expr::CommanderCasts(PlayerRef::You)
                | Expr::TurnHistory(PlayerSet::One(PlayerRef::You), _)
        ),
        _ => false,
    }
}

/// `(multiplier, Some(count))` when `v` is a count ([`countable`]) or a signed
/// constant (`-8..=7`) times one, or `(0, None)` for constant `0` or `0 * count`.
fn scaled_count(v: &Value) -> Option<(i8, Option<Num>)> {
    let n = super::filter::number(v).ok()?;
    if countable(&n) {
        return Some((1, Some(n)));
    }
    match n {
        Num::Fixed(0) => Some((0, None)),
        Num::Expr(e) => match *e {
            Expr::Mul(Num::Fixed(k), c) | Expr::Mul(c, Num::Fixed(k))
                if (-8..=7).contains(&k) && countable(&c) =>
            {
                if k == 0 {
                    Some((0, None))
                } else {
                    Some((k as i8, Some(c)))
                }
            }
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
        // CR 702.14a, 613.1f: granted landwalk (basic and non-basic variants).
        Some("GrantKeyword") if kind(super::ability::keyword_node(a)) == Some("Landwalk") => {
            super::mech::landwalk(args(super::ability::keyword_node(a))).map(Change::GrantKeyword)
        }
        // CR 702.21a, 613.1f: granted ward, a mana or life cost.
        Some("GrantKeyword") if kind(super::ability::keyword_node(a)) == Some("Ward") => {
            super::ability::ward::ward(a)
                .unwrap_or_else(|| Err("Keyword::Ward".into()))
                .map(Change::GrantKeyword)
        }
        Some("GrantKeyword") => {
            let n = kind(super::ability::keyword_node(a)).unwrap_or("?");
            let k = Keyword::of(n).ok_or_else(|| format!("Keyword::{n}"))?;
            grantable(k).map(Change::GrantKeyword)
        }
        Some("GrantAbility") => {
            super::lanes::m1_l22::granted_exalted(a).unwrap_or_else(|| super::grant::change(a))
        }
        // Layer 6 (CR 613.1f): loses a keyword.
        Some("LosesAbility") => lose::change(a),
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
/// game" (`win: true`); `GainLife` and `Draw` are "can't gain life" and
/// "can't draw cards"; any other action refuses by its name (CR 101.2,
/// 104.3a, 104.2b, 119.7, 121.3).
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
    // CR 101.2, 119.7, 121.3: the gain or the draw does not happen.
    match action.str() {
        Some("GainLife") => return Ok(Change::NoLifeGain),
        Some("Draw") => return Ok(Change::NoDraws),
        _ => {}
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
    let all_players = super::player_rule::all_bare_gain_or_draw(
        x.get("changes").and_then(Value::arr).unwrap_or(&[]),
    );
    let scope = scope_with(x.get("affected").unwrap_or(&Value::Null), all_players)?;
    let changes = x
        .get("changes")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .map(|c| super::grant::expand(c, change))
        .collect::<Result<Vec<_>, _>>()?
        .concat();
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

/// Whether `c` is `PlayerState { player: AbilityController, state: MaxSpeed }`.
pub(super) fn is_max_speed(c: &Value) -> bool {
    kind(c) == Some("PlayerState") && super::lanes::m1_l17::is_max_speed_you(args(c))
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

/// The arguments of one `Ability::Conditional` (CR 611.3a, 702.178a): its
/// `then` holds one `Static` (or, for max speed, one `Activated` or
/// `Triggered` ability), which carries the condition it names. A `then` of two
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
    if is_max_speed(c)
        && let Some(r) = max_speed_non_static(one)
    {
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
    let Ability::Static(mut s) = super::ability::ability(one)? else {
        return Err(shape("conditional then"));
    };
    s.cond = Some(cond(c, &s)?);
    Ok(Ability::Static(s))
}

/// The extra-trigger ability `one` with the condition `c` on it (CR 603.2d).
fn again_when(c: &Value, one: &Value) -> Result<Ability, Refusal> {
    let Ability::TriggersAgain(mut t) = super::again::ability(args(one))? else {
        return Err(shape("conditional then"));
    };
    let none = StaticAbility {
        scope: Scope::This,
        changes: Vec::new(),
        cond: None,
    };
    t.condition = Some(cond(c, &none)?);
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
            let Ability::Static(mut s) = super::ability::ability(one)? else {
                return Err(shape("conditional then"));
            };
            let g = cond(c, &s)?;
            s.cond = Some(if invert { negate(g) } else { g });
            out.push(Ability::Static(s));
        }
    }
    Ok(out)
}
