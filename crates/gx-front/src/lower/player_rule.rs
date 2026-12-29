//! `gx-front::lower::player_rule`: the player-rule lowering family: statics
//! whose subject is a player rather than the battlefield (CR 402.2, 305.2,
//! 601.3e, 702.11c).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `PlayerRule::HandSize` `"Unlimited"` | `Rule::NoMaxHandSize` | 402.2 |
//! | `PlayerRule::UntapLimit`, a constant amount | `Rule::UntapLimit(n, f)` | 502.3 |
//! | `PlayerRule::DamageLifeFloor` a constant | `Rule::DamageFloor(n)` | 614.1, 120.3a |
//! | `PlayerRule::HandSize` `Adjust` a constant | `Rule::HandSizeBy(n)` | 402.2 |
//! | `PlayerRule::HandSize` `Set` a number | `Rule::HandSizeIs(v)` | 402.2, 613.11 |
//! | `PlayerRule::Decides` how creatures block | `Rule::DecidesBlocks` | 509.1a |
//! | `PlayerRule::Prohibit` `PlayLand` of any land from anywhere | `Rule::CantPlayLands` | 305.2, 101.2 |
//! | `PlayerRule::ActivationGrant` of loyalty abilities ([`loyalty`]) | `Rule::LoyaltyMay` | 606.3 |
//! | `PlayerRule::Prohibit` `Activate` ([`ban::activated`]) | `Rule::CantActivateSome` | 602.5, 605.1a, 606.1 |
//! | `PlayerRule::AdditionalLandPlays` `Exactly` a constant | `Rule::ExtraLands(n)` | 305.2 |
//! | `PlayerRule::SpellTiming` `"Flash"` over a spell filter | `Change::FlashFor(filter)` | 601.3e, 702.8a |
//! | `PlayerRule::GrantKeyword` `"Hexproof"` | `Rule::Hexproof` | 702.11c |
//! | `PlayerRule::GrantKeyword` `"Shroud"`, `Protection` from objects | `Rule::Shroud`, `Rule::PlayerProtection(filter)` | 702.18a, 702.16a |
//! | `PlayerRule::LifeTotalLocked` | `Change::NoLifeGain` and `Change::NoLifeLoss` | 119.7, 119.8 |
//! | `PlayerRule::PlayPermission` over a zone, with `Visibility` and `SpendManaAs` | the play permissions ([`permit`]) | 601.3, 305.1, 401.5 |
//! | `PlayerRule::Visibility` for `"Everyone"` of a hand or the top card of a library | `Change::PlayRevealed { hand, alone: false }` | 401.5, 402.3, 701.20 |
//! | `PlayerRule::RetainMana { colors }` | one `Change::RetainMana(colour)` per colour | 500.5, 106.4 |
//!
//! The subject is this static's controller ("you"), its opponents or every player ([`subject`]); any
//! other refuses `shape:player rule players`. A play permission and a boast discount are the
//! controller's alone. Refused by shape, one reason each: another
//! hand size (`shape:hand size`), another land-play count
//! (`shape:additional land plays`), an empty or unknown colour list for retained
//! mana (`shape:retain mana colours`), another timing (`shape:spell timing`),
//! another keyword for a player (`shape:player keyword`), and any other change
//! beside these (`shape:player rule change`). A static with none of these
//! changes returns `None`: today's path and today's refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod ban;
pub(super) mod named;
mod permit;
mod skip;
pub mod turn;
pub(super) use ban::activated;

use super::filter::{filter, player_set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::rule::{Loyalty, Rule};
use gx_ir::statics::{Scope, StaticAbility};

/// The key of a one-entry object, and its value.
fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k.as_str(), x)),
        _ => None,
    }
}

/// The player rules this family owns, by the name of a `PlayerRule` change.
const OWNED: [&str; 10] = [
    "ActivationGrant",
    "Decides",
    "UntapLimit",
    "DamageLifeFloor",
    "HandSize",
    "AdditionalLandPlays",
    "SpellTiming",
    "GrantKeyword",
    "RetainMana",
    "KeywordCost",
];

/// The arguments of a change that is one player rule this family lowers.
fn owned(c: &Value) -> Option<&Value> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    let a = args(c);
    if a.str() == Some("LifeTotalLocked") {
        return Some(a);
    }
    let (k, v) = only(a)?;
    (OWNED.contains(&k) || k == "Prohibit" && matches!(only(v)?.0, "PlayLand" | "Activate"))
        .then_some(a)
}

/// The number of additional land plays a `AdditionalLandPlays` names
/// (CR 305.2): `Exactly` a positive constant.
pub(crate) fn land_plays(rule: &Value) -> Result<u8, Refusal> {
    let Some(("Exactly", amount)) = only(rule) else {
        return Err(shape("additional land plays"));
    };
    if kind(amount) != Some("Constant") {
        return Err(shape("additional land plays"));
    }
    args(amount)
        .int()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n > 0)
        .ok_or_else(|| shape("additional land plays"))
}

/// The number an `Adjust` of the maximum hand size names (CR 402.2): a constant that is not zero.
fn hand_change(v: &Value) -> Result<i8, Refusal> {
    let by = match only(v) {
        Some(("Adjust", n)) if kind(n) == Some("Constant") => args(n).int(),
        _ => None,
    };
    by.and_then(|n| i8::try_from(n).ok())
        .filter(|n| *n != 0)
        .ok_or_else(|| shape("hand size"))
}

/// A constant that fits a byte.
fn small(v: &Value) -> Option<u8> {
    (kind(v) == Some("Constant"))
        .then_some(args(v))
        .and_then(Value::int)
        .and_then(|n| u8::try_from(n).ok())
}

/// "Can't untap more than N [permanents] during their untap steps" (CR 502.3).
fn untap_limit(v: &Value) -> Result<Rule, Refusal> {
    let bad = || shape("untap limit");
    super::statics::check_keys(v, &["amount", "permanents"]).map_err(|_| bad())?;
    let n = v.get("amount").and_then(small).ok_or_else(bad)?;
    filter(v.get("permanents").unwrap_or(&Value::Null)).map(|f| Rule::UntapLimit(n, f))
}

/// More freedom with the loyalty abilities of some permanents (CR 606.3): in time, or a second one each turn
/// with each permanent. Any other ability or freedom refuses.
fn loyalty(v: &Value) -> Result<Rule, Refusal> {
    let bad = || shape("activation grant");
    super::statics::check_keys(v, &["abilities", "grant"]).map_err(|_| bad())?;
    let all = v.get("abilities").filter(|a| kind(a) == Some("AllOf"));
    let [sort, of] = all.and_then(|a| args(a).arr()).ok_or_else(bad)? else {
        return Err(bad());
    };
    if kind(sort) != Some("OnStack")
        || args(sort).str() != Some("Loyalty")
        || kind(of) != Some("AbilityOf")
    {
        return Err(bad());
    }
    let grant = v.get("grant").ok_or_else(bad)?;
    let may = match only(grant) {
        _ if grant.str() == Some("InstantSpeed") => Loyalty::AnyTime,
        Some(("InstantSpeedDuring", p)) if kind(p) == Some("All") => Loyalty::AnyTime,
        Some(("AtLeastEachTurn", n)) if small(n) == Some(2) => Loyalty::Twice,
        _ => return Err(bad()),
    };
    filter(args(of)).map(|f| Rule::LoyaltyMay(may, f))
}

/// "You choose which creatures block and how" (CR 509.1a): every creature, or those of the opponents, who
/// are all the players that ever declare blockers against the player who chooses. Other choices refuse.
fn decides(v: &Value) -> Result<Rule, Refusal> {
    use gx_ir::filter::{CardType, Filter, Relation};
    let theirs = |f: &Value| {
        let two = [
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
        ];
        filter(f).is_ok_and(|f| matches!(f, Filter::AllOf(x) if x == two))
    };
    match (v.str(), only(v)) {
        (Some("WhichCreaturesBlock"), _) => Ok(Rule::DecidesBlocks),
        (_, Some(("HowCreaturesBlock", f))) if theirs(f) => Ok(Rule::DecidesBlocks),
        _ => Err(shape("player decides")),
    }
}

/// "Can't play lands" (CR 305.2, 101.2): any land, from anywhere. A ban on some lands or from one
/// zone refuses.
fn land_ban(v: &Value) -> Result<Rule, Refusal> {
    let bad = || shape("land ban");
    let Some(("PlayLand", x)) = only(v) else {
        return Err(bad());
    };
    super::statics::check_keys(x, &["filter", "from"]).map_err(|_| bad())?;
    let any = x
        .get("filter")
        .is_some_and(|f| f.str() == Some("Any") || kind(f) == Some("Any"));
    if !any || x.get("from").is_some_and(|z| !z.is_null()) {
        return Err(bad());
    }
    Ok(Rule::CantPlayLands)
}

/// The colours a `RetainMana` names, one change each (CR 500.5, 106.4): a
/// non-empty list of the five colours.
fn retained(v: &Value) -> Result<Vec<Change>, Refusal> {
    let list = v
        .get("colors")
        .and_then(Value::arr)
        .filter(|l| !l.is_empty())
        .ok_or_else(|| shape("retain mana colours"))?;
    list.iter()
        .map(|c| {
            c.str()
                .and_then(super::filter::colour)
                .map(Change::RetainMana)
                .ok_or_else(|| shape("retain mana colours"))
        })
        .collect()
}

/// The one `CostReduceGeneric` term of a keyword cost reduction: its amount
/// (CR 118.7a), alone or as the only member of a list.
fn reduce_generic(change: &Value) -> Option<u8> {
    let (name, reduce) = only(change)?;
    if name != "Reduce" {
        return None;
    }
    let term = match (kind(reduce), args(reduce).arr()) {
        (Some("List"), Some([one])) => one,
        (Some("Term"), _) => reduce,
        _ => return None,
    };
    let t = args(term);
    if kind(term) != Some("Term")
        || t.get("family").and_then(Value::str) != Some("CostReductionSymbol")
        || t.get("form").and_then(Value::str) != Some("CostReduceGeneric")
    {
        return None;
    }
    let [n] = t.get("operands")?.arr()? else {
        return None;
    };
    args(n)
        .int()
        .filter(|_| kind(n) == Some("Integer"))
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n > 0)
}

/// "Boast abilities you activate cost {N} less [for each permanent ...]"
/// (CR 702.142a, 601.2f, 118.7a): a `KeywordCost` of the boast keyword over
/// any cards, a generic reduction, with no first-each-turn limit, counted
/// once or for each permanent of a battlefield set. Any other keyword, change
/// or limit refuses `shape:keyword cost`.
pub(crate) fn boast_cost(v: &Value) -> Result<Change, Refusal> {
    let deny = || shape("keyword cost");
    super::statics::check_keys(v, &["cards", "change", "first_each_turn", "keyword", "per"])
        .map_err(|_| deny())?;
    if v.get("keyword").and_then(Value::str) != Some("Boast")
        || kind(v.get("cards").unwrap_or(&Value::Null)) != Some("Any")
        || !matches!(v.get("first_each_turn"), Some(Value::Bool(false)))
    {
        return Err(deny());
    }
    let generic = reduce_generic(v.get("change").unwrap_or(&Value::Null)).ok_or_else(deny)?;
    let each = match v.get("per").filter(|p| !p.is_null()) {
        None => None,
        Some(p) if kind(p) == Some("CountObjects") => match super::filter::set(args(p))? {
            gx_ir::filter::ObjSet::Zone {
                zone: gx_ir::filter::Zone::Battlefield,
                players: None,
                filter,
            } => Some(Box::new(filter)),
            _ => return Err(deny()),
        },
        Some(_) => return Err(deny()),
    };
    // Wrong lowering (scenario mutant): the count is dropped, one step only.
    let each = if crate::toggle::on("boast-reduction-not-counted") {
        None
    } else {
        each
    };
    Ok(Change::BoastCostLess { generic, each })
}

/// The changes one owned player rule lowers to (CR 402.2, 305.2, 601.3e,
/// 702.11c, 500.5).
fn change(c: &Value) -> Result<Vec<Change>, Refusal> {
    let rule = owned(c).ok_or_else(|| shape("player rule change"))?;
    if let Some(("RetainMana", v)) = only(rule) {
        return retained(v);
    }
    // CR 119.7, 119.8: "your life total can't change".
    if rule.str() == Some("LifeTotalLocked") {
        return Ok(vec![Change::NoLifeGain, Change::NoLifeLoss]);
    }
    if let Some(("KeywordCost", v)) = only(rule) {
        return Ok(vec![boast_cost(v)?]);
    }
    Ok(vec![match only(rule) {
        Some(("HandSize", s)) if s.str() == Some("Unlimited") => {
            Change::Rule(Box::new(Rule::NoMaxHandSize))
        }
        Some(("HandSize", s)) if matches!(only(s), Some(("Set", _))) => {
            let n = s.get("Set").unwrap_or(&Value::Null);
            Change::Rule(Box::new(Rule::HandSizeIs(crate::lower::filter::number(n)?)))
        }
        // CR 402.2: "is reduced by", "is increased by".
        Some(("HandSize", s)) => Change::Rule(Box::new(Rule::HandSizeBy(hand_change(s)?))),
        Some(("Prohibit", v)) => Change::Rule(Box::new(match only(v) {
            Some(("Activate", x)) => {
                let (which, of) = ban::activated(x)?;
                Rule::CantActivateSome(which, of)
            }
            _ => land_ban(v)?,
        })),
        // CR 614.1: "damage that would reduce your life total to less than N reduces it to N instead".
        Some(("ActivationGrant", v)) => Change::Rule(Box::new(loyalty(v)?)),
        Some(("DamageLifeFloor", n)) => Change::Rule(Box::new(Rule::DamageFloor(
            small(n).ok_or_else(|| shape("life floor"))?,
        ))),
        Some(("Decides", v)) => Change::Rule(Box::new(decides(v)?)),
        Some(("UntapLimit", v)) => Change::Rule(Box::new(untap_limit(v)?)),
        Some(("AdditionalLandPlays", v)) => {
            Change::Rule(Box::new(Rule::ExtraLands(land_plays(v)?)))
        }
        Some(("SpellTiming", v)) => {
            if v.get("timing").and_then(Value::str) != Some("Flash") {
                return Err(shape("spell timing"));
            }
            Change::FlashFor(Box::new(filter(v.get("spells").unwrap_or(&Value::Null))?))
        }
        Some(("GrantKeyword", k)) if k.str() == Some("Hexproof") => {
            Change::Rule(Box::new(Rule::Hexproof))
        }
        Some(("GrantKeyword", k)) => Change::Rule(Box::new(keyword(k)?)),
        _ => return Err(shape("player rule change")),
    }])
}

/// The rule of a keyword `k` that a player has beside hexproof: shroud (CR 702.18a), or protection from
/// the objects of a filter (CR 702.16a).
fn keyword(k: &Value) -> Result<Rule, Refusal> {
    if k.str() == Some("Shroud") {
        return Ok(Rule::Shroud);
    }
    let from = match k.obj() {
        Some([(p, v)]) if p == "Protection" => match v.obj() {
            Some([(o, f)]) if o == "Objects" && kind(f) == Some("Any") => f,
            _ => return Err(shape("player protection")),
        },
        _ => return Err(shape("player keyword")),
    };
    crate::lower::statics::check_keys(from, &["filter", "kind"])?;
    filter(from.get("filter").unwrap_or(&Value::Null)).map(Rule::PlayerProtection)
}

/// The players a rule applies to, of those the engine tells apart: you, your opponents or
/// every player (CR 109.5, 102.3).
fn subject(players: &Value) -> Option<PlayerSet> {
    player_set(players).ok().filter(|p| {
        matches!(
            p,
            PlayerSet::One(PlayerRef::You) | PlayerSet::Opponents(PlayerRef::You) | PlayerSet::All
        )
    })
}

/// The subject of a static's changes ([`subject`]).
fn who(affected: &Value) -> Result<PlayerSet, Refusal> {
    let set = affected.get("Players").and_then(subject);
    set.ok_or_else(|| shape("player rule players"))
}

/// The action the change `c` of players prohibits ("GainLife").
fn prohibited(c: &Value) -> Option<&Value> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    match only(args(c))? {
        ("Prohibit", action) => Some(action),
        _ => None,
    }
}

/// Whether every change of a static is an event that can't happen to players: "players can't gain
/// life", "can't draw cards", or no more than so many each turn, or "can't get counters" (CR 101.2,
/// 119.7, 121.2b, 121.3, 122.1), which
/// `lower::statics` lowers for any set of players.
pub(super) fn all_events_cant_happen(changes: &[Value]) -> bool {
    !changes.is_empty()
        && changes.iter().all(|c| {
            super::statics::draw_limit(args(c)).is_some()
                || prohibited(c).is_some_and(|a| {
                    matches!(a.str(), Some("GainLife" | "Draw"))
                        || super::rule::cant_happen(a, true).is_some()
                })
        })
}

/// A whole ability that is a rule the engine asks where the event would be: a ban on casting
/// ([`ban`], CR 601.3) or a step that is skipped ([`skip`], CR 614.10).
pub fn replacement(a: &Value) -> Option<Result<Ability, Refusal>> {
    ban::form(a)
        .or_else(|| skip::form(a))
        .map(|r| Ok(Ability::Replacement(r)))
}

/// The ability a `Static` ability's arguments `x` lower to when it is a
/// player rule, or `None` for today's path (`super::statics::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    if kind(x) != Some("Ordinary") {
        return None;
    }
    let changes = x.get("changes").and_then(Value::arr)?;
    // Ours only when some change is a player rule this family lowers: any
    // other static keeps today's refusal.
    if !changes
        .iter()
        .any(|c| owned(c).is_some() || permit::owned(c) || permit::revealed(c).is_some())
    {
        return None;
    }
    Some((|| {
        // A key this family does not read refuses, never drops (TC1-I363).
        super::statics::check_keys(x, &["kind", "affected", "changes"])?;
        if x.get("affected").is_none() {
            return Err(shape("player rule players"));
        }
        let affected = x.get("affected").unwrap_or(&Value::Null);
        // CR 401.5, 402.3: alone, "play with ... revealed" may speak of other players too.
        let shown: Vec<_> = changes.iter().filter_map(permit::revealed).collect();
        if shown.len() == changes.len() {
            return Ok(Ability::Static(StaticAbility {
                scope: Scope::Players(who(affected)?),
                changes: shown,
                cond: None,
            }));
        }
        let who = who(affected)?;
        let changes: Vec<_> = changes
            .iter()
            .filter(|c| permit::revealed(c).is_none())
            .collect();
        let (permits, others): (Vec<_>, Vec<_>) =
            changes.into_iter().partition(|c| permit::owned(c));
        // CR 401.5, 601.3: a look at the top card and a permission to play are the controller's; no
        // card gives one to each player or to the opponents, so nothing shows how it would be played.
        if !permits.is_empty() && who != PlayerSet::One(PlayerRef::You) {
            return Err(shape("player rule players"));
        }
        let mut changes = others
            .into_iter()
            .map(change)
            .collect::<Result<Vec<_>, _>>()?
            .concat();
        changes.extend(shown);
        changes.extend(permit::changes(permits.into_iter())?);
        Ok(Ability::Static(StaticAbility {
            scope: Scope::Players(who),
            changes,
            cond: None,
        }))
    })())
}
