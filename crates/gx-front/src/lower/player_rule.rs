//! `gx-front::lower::player_rule`: the player-rule lowering family: statics
//! whose subject is a player rather than the battlefield (CR 402.2, 305.2,
//! 601.3e, 702.11c).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `PlayerRule::HandSize` `"Unlimited"` | `Rule::NoMaxHandSize` | 402.2 |
//! | `PlayerRule::UntapLimit`, a constant amount | `Rule::UntapLimit(n, f)` | 502.3 |
//! | `PlayerRule::DamageLifeFloor` a constant | `Rule::DamageFloor(n)` | 614.1, 120.3a |
//! | `PlayerRule::DamageDoesNotCauseLifeLoss` | `Rule::DamageFloor(0)` | 120.3a |
//! | `PlayerRule::Unique` `"RadiationGainsLife"` | `Rule::RadiationGainsLife` | 122.1i |
//! | `PlayerRule::SurveilBonus` a constant | `Rule::SurveilMore(n)` | 701.25b |
//! | `PlayerRule::RevealDraws` | `Rule::RevealFirstDraw` | 121.2, 701.20a |
//! | `PlayerRule::MustAttack` with at least one creature | `Rule::AttacksWithOne` | 508.1d |
//! | `PlayerRule::KeywordAccess` of plot from the library ([`permit::plots`]) | `Rule::PlotsTop(Some(filter))` | 702.170a |
//! | `GrantAbility` of plot for its mana cost over the top card of your library ([`permit::top_has_plot`]) | `Rule::PlotsTop(None)` | 702.170a |
//! | `PlayerRule::AdditionalVote`, optional or not | `Rule::AdditionalVote(optional)` | 701.38d |
//! | `PlayerRule::HandSize` `Adjust` a constant | `Rule::HandSizeBy(n)` | 402.2 |
//! | `PlayerRule::HandSize` `Set` a number | `Rule::HandSizeIs(v)` | 402.2, 613.11 |
//! | `PlayerRule::Decides` how creatures block | `Rule::DecidesBlocks` | 509.1a |
//! | `PlayerRule::Prohibit` `PlayLand` of any land from anywhere | `Rule::CantPlayLands` | 305.2, 101.2 |
//! | `PlayerRule::ActivationGrant` of loyalty abilities ([`loyalty`]) | `Rule::LoyaltyMay` | 606.3 |
//! | `PlayerRule::Prohibit` `SearchLibraries`, `BecomeMonarch` | `Rule::CantSearch`, `Rule::CantBecomeMonarch` | 101.2, 701.23a, 726.4 |
//! | `PlayerRule::Prohibit` `LoseGame` for `NonpositiveLife` | `Rule::KeepsAtZeroLife` | 704.5a, 101.2 |
//! | `PlayerRule::ActivationGrant` of exhaust abilities as though not activated ([`loyalty`]) | `Rule::LoyaltyMay` | 702.177a |
//! | `PlayerRule::ActivationGrant` of any ability as though its permanent had haste ([`loyalty`]) | `Rule::LoyaltyMay` | 302.6, 609.4 |
//! | `PlayerRule::ActivationGrant` of equip abilities at instant speed ([`loyalty`]) | `Rule::LoyaltyMay` | 702.6a |
//! | `PlayerRule::CantBeCaused` of a sacrifice, a discard or an exile ([`caused`]) | `Rule::CantBeCaused` | 101.2, 614.17 |
//! | `PlayerRule::Prohibit` `Sacrifice`, of permanents their controller has | `Rule::CantHappen` over them | 701.21a, 614.17 |
//! | `PlayerRule::Prohibit` `BlockWith`, of creatures their controller has | `Rule::CantBlock` over them | 509.1a, 509.1b |
//! | `PlayerRule::Prohibit` `Activate` ([`ban::activated`]) | `Rule::CantActivateSome` | 602.5, 605.1a, 606.1 |
//! | `PlayerRule::AdditionalLandPlays` `Exactly` a constant | `Rule::ExtraLands(n)` | 305.2 |
//! | `PlayerRule::SpellTiming` `"Flash"` over a spell filter | `Change::FlashFor(filter)` | 601.3e, 702.8a |
//! | `PlayerRule::GrantKeyword` `"Hexproof"` | `Rule::Hexproof` | 702.11c |
//! | `PlayerRule::GrantKeyword` `"Shroud"`, `Protection` from objects or from its opponents | `Rule::Shroud`, `Rule::PlayerProtection(filter)` | 702.18a, 702.16a, 702.16k |
//! | `PlayerRule::LifeTotalLocked` | `Change::NoLifeGain` and `Change::NoLifeLoss` | 119.7, 119.8 |
//! | `PlayerRule::PlayPermission` over a zone, with `Visibility` and `SpendManaAs` | the play permissions ([`permit`]) | 601.3, 305.1, 401.5 |
//! | `PlayerRule::Visibility` for `"Everyone"` of a hand or the top card of a library | `Change::PlayRevealed { hand, alone: false }` | 401.5, 402.3, 701.20 |
//! | `PlayerRule::RetainMana { colors }` | one `Change::RetainMana(colour)` per colour | 500.5, 106.4 |
//! | `PlayerRule::AsManaEmpties`, the player loses that much life | `Rule::ManaCostsLife` | 106.4, 119.3 |
//! | `PlayerRule::UnspentManaBecomes` of a colour, or of none | `Rule::ManaBecomes(colour)` | 500.5, 106.4, 614.1a |
//! | `PlayerRule::SpellsHaveAbilities` of "can't be countered" ([`shield`]) | `Rule::CantBeCountered` over the spells they cast | 101.2, 701.6a |
//!
//! The subject is this static's controller ("you"), its opponents or every player ([`subject`]); any
//! other refuses `shape:player rule players`. A play permission and a boast discount are the
//! controller's alone. Refused by shape, one reason each: another
//! hand size (`shape:hand size`), another land-play count
//! (`shape:additional land plays`), an empty or unknown colour list for retained
//! mana (`shape:retain mana colours`), another timing (`shape:spell timing`),
//! another keyword for a player (`shape:player keyword`), and any other change
//! beside these (`shape:player rule change`), unless it lowers as a static of its own ([`apart`]). A static with none of these
//! changes returns `None`: today's path and today's refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

mod ban;
mod caused;
pub(super) mod looked;
pub(super) mod named;
pub(super) mod permit;
mod skip;
pub(super) mod top;
pub mod turn;
pub(super) use ban::activated;

use super::filter::{filter, player_set};
use super::mana::field;
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Relation};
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
const OWNED: [&str; 18] = [
    "ActivationGrant",
    "CantBeCaused",
    "Decides",
    "UntapLimit",
    "DamageLifeFloor",
    "HandSize",
    "AdditionalLandPlays",
    "SpellTiming",
    "GrantKeyword",
    "RetainMana",
    "KeywordCost",
    "UnspentManaBecomes",
    "AsManaEmpties",
    "SurveilBonus",
    "RevealDraws",
    "KeywordAccess",
    "AdditionalVote",
    "TargetableDespite",
];

/// "Damage doesn't cause you to lose life" (CR 120.3a).
const UNHURT: &str = "DamageDoesNotCauseLifeLoss";

/// The arguments of a change that is one player rule this family lowers.
fn owned(c: &Value) -> Option<&Value> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    let a = args(c);
    if matches!(a.str(), Some("LifeTotalLocked" | UNHURT)) {
        return Some(a);
    }
    let (k, v) = only(a)?;
    if k == "Unique" {
        return (v.str() == Some("RadiationGainsLife")).then_some(a);
    }
    let banned = |v| {
        zero_life(v)
            || deed(v).is_some()
            || only(v).is_some_and(|x| matches!(x.0, "PlayLand" | "Activate"))
    };
    // With no number it is every creature's own requirement, which others read (CR 508.1d).
    let some = || k == "MustAttack" && !super::null(v.get("count"));
    (OWNED.contains(&k) || k == "Prohibit" && banned(v) || some()).then_some(a)
}

/// The rule that a player can't do the one thing `v` names (CR 101.2): search a library, become the monarch.
fn deed(v: &Value) -> Option<Rule> {
    Some(match v.str()? {
        "SearchLibraries" => Rule::CantSearch,
        "BecomeMonarch" => Rule::CantBecomeMonarch,
        _ => return None,
    })
}

/// Whether `v` prohibits the loss of the game for having 0 or less life (CR 704.5a, 101.2).
fn zero_life(v: &Value) -> bool {
    matches!(only(v), Some(("LoseGame", x))
        if matches!(only(x), Some(("reason", r)) if r.str() == Some("NonpositiveLife")))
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
/// with each permanent; with every equip ability, in time (CR 702.6a); the use of every exhaust ability, as though
/// it were still there (CR 702.177a); one more use of power-up abilities (CR 702.193a); or every ability of theirs
/// as though they had haste (CR 302.6). Any other ability or freedom refuses.
fn loyalty(v: &Value) -> Result<Rule, Refusal> {
    let bad = || shape("activation grant");
    super::statics::check_keys(v, &["abilities", "grant"]).map_err(|_| bad())?;
    let grant = v.get("grant").ok_or_else(bad)?;
    // CR 302.6: "as though [those permanents] had haste", whatever ability of theirs.
    let hasty = v.get("abilities").filter(|a| kind(a) == Some("AbilityOf"));
    if let Some(of) = hasty.filter(|_| grant.str() == Some("AsThoughHaste")) {
        return filter(args(of)).map(|f| Rule::LoyaltyMay(Loyalty::AsThoughHaste, f));
    }
    if let Some(may) = of_every(v) {
        return Ok(Rule::LoyaltyMay(may, gx_ir::filter::Filter::Any));
    }
    let all = v.get("abilities").filter(|a| kind(a) == Some("AllOf"));
    let [sort, of] = all.and_then(|a| args(a).arr()).ok_or_else(bad)? else {
        return Err(bad());
    };
    if kind(of) != Some("AbilityOf") {
        return Err(bad());
    }
    let powers = of_keyword(sort, "PowerUp");
    if !powers && (kind(sort) != Some("OnStack") || args(sort).str() != Some("Loyalty")) {
        return Err(bad());
    }
    let may = match only(grant) {
        Some(("AdditionalLifetimeUses", n)) if powers && small(n) == Some(1) => {
            Loyalty::PowerUpAgain
        }
        _ if powers => return Err(bad()),
        _ if grant.str() == Some("InstantSpeed") => Loyalty::AnyTime,
        Some(("InstantSpeedDuring", p)) if kind(p) == Some("All") => Loyalty::AnyTime,
        Some(("AtLeastEachTurn", n)) if small(n) == Some(2) => Loyalty::Twice,
        _ => return Err(bad()),
    };
    filter(args(of)).map(|f| Rule::LoyaltyMay(may, f))
}

/// Whether `a` names the abilities of the keyword `word`.
fn of_keyword(a: &Value, word: &str) -> bool {
    kind(a) == Some("OnStack")
        && matches!(only(args(a)), Some(("Keyword", k)) if k.str() == Some(word))
}

/// The freedom that grant `v` gives with every ability of a keyword, whichever permanent has it: the rule is of the
/// player who activates.
fn of_every(v: &Value) -> Option<Loyalty> {
    let every = |word| v.get("abilities").is_some_and(|a| of_keyword(a, word));
    match v.get("grant")?.str() {
        Some("InstantSpeed") if every("Equip") => Some(Loyalty::EquipAnyTime),
        Some("AsThoughNotActivated") if every("Exhaust") => Some(Loyalty::ExhaustUnused),
        _ => None,
    }
}

/// The controller of the rule.
const YOU: PlayerSet = PlayerSet::One(PlayerRef::You);

/// The rule that lets its controller, or everybody, target permanents through hexproof (CR 609.4, 702.11b). Through
/// shroud, and for the spells and abilities of others, it refuses.
pub(super) fn despite(v: &Value) -> Result<Rule, Refusal> {
    let field = |k: &str| v.get(k).unwrap_or(&Value::Null);
    let by = field("sources");
    let yours = kind(by) == Some("ControlledBy") && player_set(args(by))? == YOU;
    let known = super::statics::check_keys(v, &["keyword", "sources"]).is_ok()
        && field("keyword").str() == Some("Hexproof");
    if known && yours {
        Ok(Rule::DespiteHexproof)
    } else if known && kind(by) == Some("Any") {
        Ok(Rule::DespiteHexproofByAll)
    } else {
        Err("RuleChange::TargetableDespite".to_owned())
    }
}

/// What stands on the stack, for a static `x` that says of the spells and abilities of all (`affected` is
/// `AnyZone(Any)`) that they can't be countered (CR 101.2, 701.6a): nothing else can be. `None` for any other static.
pub(super) fn whole_stack(x: &Value, affected: &Value) -> Option<Scope> {
    use gx_ir::filter::{ObjSet, Zone};
    let of = affected
        .get("Objects")
        .filter(|s| kind(s) == Some("AnyZone"))?;
    let [c] = x.get("changes")?.arr()? else {
        return None;
    };
    let counter = kind(c) == Some("Rule")
        && args(c).obj()?.len() == 1
        && args(c).get("Prohibit").and_then(Value::str) == Some("Counter");
    (counter && kind(args(of)) == Some("Any")).then_some(Scope::Objects(ObjSet::Zone {
        zone: Zone::Stack,
        players: None,
        filter: Filter::Any,
    }))
}

/// The permanents of a static `x` over `affected` that has some "with hexproof" be targets as though they had none
/// ([`despite`]): all that pass the other tests, for with no hexproof to pass over the rule changes nothing.
pub(super) fn past_hexproof(x: &Value, affected: &Value) -> Option<Result<Scope, Refusal>> {
    use gx_ir::filter::{ObjSet, Zone};
    let changes = x.get("changes")?.arr()?;
    if !matches!(changes, [c] if args(c).get("TargetableDespite").is_some()) {
        return None;
    }
    let set = affected
        .get("Objects")
        .filter(|s| kind(s) == Some("Zone"))?;
    let (of, tests) = (args(set), args(args(set).get("filter")?).arr()?);
    let is = |t: &&Value| kind(t) == Some("HasKeywordFamily") && args(t).str() == Some("Hexproof");
    let one = tests.iter().find(is)?;
    let there = of.get("kind")?.str() == Some("Permanent")
        && of.get("scope")?.get("Shared")?.str() == Some("Battlefield")
        && kind(of.get("filter")?) == Some("AllOf");
    if !there {
        return None;
    }
    crate::fields::consume(one, "CR 609.4: with no hexproof there is none to pass over");
    let rest = tests.iter().filter(|t| !is(t)).map(filter);
    Some(rest.collect::<Result<Vec<_>, _>>().map(|mut all| {
        let filter = match all.len() {
            1 => all.remove(0),
            _ => Filter::AllOf(all),
        };
        Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        })
    }))
}

/// Whether `c` is about power-up abilities of permanents you control: a rule of yours, whichever players it names, for
/// only the controller of a permanent activates its abilities (CR 602.2).
fn own_powers(c: &Change) -> bool {
    let yours = Filter::Controller(Relation::You);
    matches!(c, Change::Rule(r) if matches!(&**r, Rule::LoyaltyMay(Loyalty::PowerUpAgain, f)
        if *f == yours || matches!(f, Filter::AllOf(x) if x.contains(&yours))))
}

/// "You choose which creatures block and how" (CR 509.1a): every creature, or those of the opponents, who
/// are all the players that ever declare blockers against the player who chooses. Other choices refuse.
fn decides(v: &Value) -> Result<Rule, Refusal> {
    use gx_ir::filter::CardType;
    let theirs = |f: &Value| {
        let two = [
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
        ];
        let every = Filter::Type(CardType::Creature);
        filter(f).is_ok_and(|f| f == every || matches!(f, Filter::AllOf(x) if x == two))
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
pub(super) fn reduce_generic(change: &Value) -> Option<u8> {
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
    if rule.str() == Some(UNHURT) {
        return Ok(vec![Change::Rule(Box::new(Rule::DamageFloor(0)))]);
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
            _ if zero_life(v) => Rule::KeepsAtZeroLife,
            _ => match deed(v) {
                Some(rule) => rule,
                None => land_ban(v)?,
            },
        })),
        Some(("CantBeCaused", v)) => Change::Rule(Box::new(caused::rule(v)?)),
        // CR 614.1: "damage that would reduce your life total to less than N reduces it to N instead".
        Some(("ActivationGrant", v)) => Change::Rule(Box::new(loyalty(v)?)),
        Some(("DamageLifeFloor", n)) => Change::Rule(Box::new(Rule::DamageFloor(
            small(n)
                .filter(|n| *n > 0)
                .ok_or_else(|| shape("life floor"))?,
        ))),
        Some((
            "UnspentManaBecomes" | "AsManaEmpties" | "Unique" | "SurveilBonus" | "RevealDraws"
            | "MustAttack" | "AdditionalVote",
            _,
        )) => Change::Rule(Box::new(changed(rule)?)),
        // CR 702.11c: that a player can be a target is said of your own spells and abilities.
        Some(("TargetableDespite", v)) => match despite(v)? {
            Rule::DespiteHexproof => Change::Rule(Box::new(Rule::DespiteHexproof)),
            _ => return Err("RuleChange::TargetableDespite".to_owned()),
        },
        Some(("KeywordAccess", v)) => Change::Rule(Box::new(permit::plots(v)?)),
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

/// The rule `rule` that changes what happens to a player: what their unspent mana becomes, a colour or for
/// none colourless (CR 106.4), what radiation does (CR 122.1i), how much they see as they surveil (CR 701.25b), or whether
/// the first card they draw in a turn is revealed (CR 121.2), or that they attack with a creature (CR 508.1d).
fn changed(rule: &Value) -> Result<Rule, Refusal> {
    Ok(match only(rule) {
        Some(("AsManaEmpties", v)) => {
            burns(v).ok_or_else(|| shape("as unspent mana is lost"))?;
            Rule::ManaCostsLife
        }
        Some(("UnspentManaBecomes", Value::Null)) => Rule::ManaBecomes(None),
        Some(("UnspentManaBecomes", c)) => {
            let c = c.str().and_then(super::filter::colour);
            Rule::ManaBecomes(Some(c.ok_or_else(|| shape("unspent mana"))?))
        }
        Some(("SurveilBonus", n)) => {
            let n = small(n).filter(|n| (1..32).contains(n));
            Rule::SurveilMore(n.ok_or_else(|| shape("surveil bonus"))?)
        }
        Some(("RevealDraws", v)) => {
            let turns = field(v, "first_during");
            Rule::RevealFirstDraw {
                own_turn: match kind(turns) {
                    Some("All") => false,
                    _ if player_set(turns)? == PlayerSet::One(PlayerRef::You) => true,
                    _ => return Err(shape("whose turns a drawn card is revealed in")),
                },
                may: match field(v, "optional") {
                    Value::Bool(b) => *b,
                    _ => return Err(shape("revealed draws")),
                },
            }
        }
        Some(("MustAttack", v)) => must_attack(v)?,
        Some(("AdditionalVote", v)) => {
            crate::lower::statics::check_keys(v, &["optional"])?;
            match v.get("optional") {
                Some(Value::Bool(may)) => Rule::AdditionalVote(*may),
                _ => return Err(shape("additional vote")),
            }
        }
        _ => Rule::RadiationGainsLife,
    })
}

/// "Must attack [you or a planeswalker you control] with at least one creature each combat if able" (CR
/// 508.1d). Another number, some creatures alone or another defender refuse.
fn must_attack(v: &Value) -> Result<Rule, Refusal> {
    use gx_ir::filter::CardType;
    let bad = || shape("who must attack");
    super::statics::check_keys(v, &["attackers", "count", "defenders"]).map_err(|_| bad())?;
    let one = matches!(field(v, "count").arr(), Some([op, n])
        if op.str() == Some("GreaterOrEqual") && small(n) == Some(1));
    if !one || filter(field(v, "attackers"))? != Filter::Type(CardType::Creature) {
        return Err(bad());
    }
    let whom = field(v, "defenders");
    match only(whom) {
        _ if whom.str() == Some("Any") => Ok(Rule::AttacksWithOne { you: false }),
        Some(("PlayersAndPlaneswalkers", p)) if player_set(p)? == YOU => {
            Ok(Rule::AttacksWithOne { you: true })
        }
        _ => Err(bad()),
    }
}

/// Whether `v`, what is done as a player loses unspent mana, is that they lose that much life (CR 106.4, 119.3).
fn burns(v: &Value) -> Option<()> {
    let any = args(v.get("mana")?);
    let [x] = args(v.get("then")?).arr()? else {
        return None;
    };
    let [x] = args(x).get("instructions")?.arr()? else {
        return None;
    };
    let lost = args(x).get("operation")?;
    let (n, who) = (args(lost).get("amount")?, args(lost).get("players")?);
    let who = Some(who).filter(|w| kind(w) == Some("One")).map(args)?;
    (kind(v.get("mana")?) == Some("Vocabulary")
        && any.get("family")?.str() == Some("UnspentMana")
        && any.get("form")?.str() == Some("AnyUnspentMana")
        && kind(v.get("then")?) == Some("List")
        && kind(lost) == Some("LoseLife")
        && kind(n) == Some("Game")
        && args(n).str() == Some("ManaLostThisWay")
        && kind(who) == Some("Prior")
        && args(who).str() == Some("That"))
    .then_some(())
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
            // CR 702.16k: from each of the player's opponents.
            Some([(o, _)]) if o == "Players" => match super::mech::qualities(v) {
                Ok(f) if f == Filter::Controller(Relation::Opponent) => {
                    return Ok(Rule::PlayerProtection(f));
                }
                _ => return Err(shape("player protection")),
            },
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

/// [`subject`], or for a rule of a permanent the one player it names: the one it is attached to, the
/// controller of what it is attached to, or the one it chose (CR 303.4b, 607.2d).
fn bearer(players: &Value) -> Option<PlayerSet> {
    use gx_ir::filter::ObjRef;
    let named = |p: &PlayerSet| {
        matches!(
            p,
            PlayerSet::One(
                PlayerRef::EnchantedBy(ObjRef::Source)
                    | PlayerRef::ControllerOf(ObjRef::AttachedToSource)
                    | PlayerRef::Chosen
            )
        )
    };
    subject(players).or_else(|| player_set(players).ok().filter(named))
}

/// The subject of a static's changes ([`bearer`]).
fn who(affected: &Value) -> Result<PlayerSet, Refusal> {
    let set = affected.get("Players").and_then(bearer);
    set.ok_or_else(|| shape("player rule players"))
}

/// Whether `c` says who chooses how creatures block (CR 509.1a).
fn decides_how(c: &Value) -> bool {
    kind(c) == Some("PlayerRule") && args(c).get("Decides").is_some()
}

/// Who chooses how creatures block: the player who attacks, or one of [`who`] (CR 506.2, 509.1a).
fn decider(affected: &Value) -> Result<PlayerSet, Refusal> {
    let of = affected.get("Players").unwrap_or(&Value::Null);
    let attacks = kind(of) == Some("One") && kind(args(of)) == Some("AttackingPlayer");
    if attacks {
        player_set(of)
    } else {
        who(affected)
    }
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
    // CR 207.2: a reminder or a label beside the ability is no part of the rule.
    let (a, _) = super::grant::unwrap_presentation(a);
    ban::form(a)
        .or_else(|| skip::form(a))
        .map(|r| Ok(Ability::Replacement(r)))
}

/// Extracts a WUBRG colour bitmask from a colour `Filter` operand of `CantBeCounteredBySpells`.
fn colour_mask(v: &Value) -> Option<u8> {
    let bit = |c: &str| match c {
        "White" => Some(1u8 << 0),
        "Blue" => Some(1u8 << 1),
        "Black" => Some(1u8 << 2),
        "Red" => Some(1u8 << 3),
        "Green" => Some(1u8 << 4),
        _ => None,
    };
    let f = (kind(v) == Some("Filter")).then(|| args(v))?;
    match kind(f)? {
        "Color" => bit(args(f).str()?),
        "AnyOf" => {
            let xs = args(f).arr()?;
            if xs.is_empty() {
                return None;
            }
            let mut m = 0u8;
            for x in xs {
                if kind(x) != Some("Color") {
                    return None;
                }
                m |= bit(args(x).str()?)?;
            }
            Some(m)
        }
        _ => None,
    }
}

/// The spells of a change `c` that gives them "can't be countered" (or "can't be countered by
/// [colour] spells") and nothing else, whatever turn it is.
fn shield(c: &Value) -> Option<(&Value, Option<u8>)> {
    let ("SpellsHaveAbilities", x) = only(args(c)).filter(|_| kind(c) == Some("PlayerRule"))?
    else {
        return None;
    };
    let list = x.get("abilities").filter(|l| kind(l) == Some("List"))?;
    let [one] = args(list).arr()? else {
        return None;
    };
    let t = args(one);
    if kind(one) != Some("Term")
        || t.get("family").and_then(Value::str) != Some("SpellEffect")
        || !super::null(x.get("nth_each_turn"))
        || !super::null(x.get("from"))
    {
        return None;
    }
    let by_colours = match t.get("form").and_then(Value::str)? {
        "CantBeCountered" if super::null(t.get("operands").filter(|o| o.arr() != Some(&[]))) => {
            None
        }
        "CantBeCounteredBySpells" => {
            let [op] = t.get("operands").and_then(Value::arr)? else {
                return None;
            };
            Some(colour_mask(op)?)
        }
        _ => return None,
    };
    Some((x.get("spells")?, by_colours))
}

/// "[Spells you cast / control] can't be countered" (CR 101.2, 701.6a): the rule over the spells
/// on the stack. A copy was not cast (CR 707.10), while "spells you control" covers copies too.
fn shielded(x: &Value, spells: &Value, by_colours: Option<u8>) -> Result<Ability, Refusal> {
    use gx_ir::filter::{ObjSet, Zone};
    super::statics::check_keys(x, &["kind", "affected", "changes"])?;
    if who(x.get("affected").unwrap_or(&Value::Null))? != YOU {
        return Err(shape("player rule players"));
    }
    let mut all = vec![Filter::Controller(Relation::You)];
    if by_colours.is_none() {
        all.push(Filter::WasCast);
    }
    match filter(spells)? {
        Filter::Any => {}
        Filter::AllOf(more) => all.extend(more),
        f => all.push(f),
    }
    let rule = match by_colours {
        Some(m) => Rule::CantBeCounteredBySpells(m),
        None => Rule::CantBeCountered,
    };
    Ok(Ability::Static(StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Stack,
            players: None,
            filter: Filter::AllOf(all),
        }),
        changes: vec![Change::Rule(Box::new(rule))],
        cond: None,
    }))
}

/// Whether `c` lets the creatures of all attack one opponent alone, the next one on the side that was chosen, with
/// the planeswalkers they control (CR 508.1c, 802.3a).
fn nearest(c: &Value) -> bool {
    let set = match only(args(c)) {
        Some(("AttackOnly", v)) if kind(c) == Some("PlayerRule") => only(v),
        _ => None,
    };
    let Some(("PlayersAndPlaneswalkers", one)) = set else {
        return false;
    };
    let player = args(one);
    kind(one) == Some("One")
        && kind(player) == Some("InChosenDirection")
        && (args(player).get("among").and_then(|p| player_set(p).ok()))
            == Some(PlayerSet::Opponents(PlayerRef::You))
}

/// The rule [`nearest`] says, of every creature (CR 508.1c).
fn sent_nearest(x: &Value) -> Result<Ability, Refusal> {
    use gx_ir::filter::{CardType, ObjSet, Zone};
    super::statics::check_keys(x, &["kind", "affected", "changes"])?;
    if who(x.get("affected").unwrap_or(&Value::Null))? != PlayerSet::All {
        return Err(shape("player rule players"));
    }
    Ok(Ability::Static(StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
        changes: vec![Change::Rule(Box::new(Rule::AttackNearest))],
        cond: None,
    }))
}

/// What a change `c` says a player can't do with some of their permanents: sacrifice them, to pay for something
/// and otherwise, or block with them; and which.
fn kept_from(c: &Value) -> Option<(Rule, &Value)> {
    use gx_ir::rule::Happening;
    match only(prohibited(c)?)? {
        ("Sacrifice", s) => Some((Rule::CantHappen(Happening::Sacrificed), s)),
        ("BlockWith", f) => Some((Rule::CantBlock, f)),
        _ => None,
    }
}

/// "You can't sacrifice [permanents]", "your opponents can't block with [creatures]" (CR 101.2, 614.17, 509.1b):
/// nobody else could, for a player sacrifices and blocks with what they control (CR 701.21a, 509.1a), so it is the
/// rule over those permanents. A ban on paying some costs alone with them refuses.
fn over_their_own(x: &Value, (rule, of): (Rule, &Value)) -> Result<Ability, Refusal> {
    use gx_ir::filter::{ObjSet, Zone};
    super::statics::check_keys(x, &["kind", "affected", "changes"])?;
    let theirs = match who(x.get("affected").unwrap_or(&Value::Null))? {
        YOU => Some(Relation::You),
        PlayerSet::Opponents(PlayerRef::You) => Some(Relation::Opponent),
        PlayerSet::All => None,
        _ => return Err(shape("player rule players")),
    };
    let of = if rule == Rule::CantBlock {
        of
    } else {
        super::statics::check_keys(of, &["objects", "paying"])?;
        if !super::null(of.get("paying")) {
            return Err(shape("sacrifice ban on a cost"));
        }
        of.get("objects").unwrap_or(&Value::Null)
    };
    let mut all: Vec<_> = theirs.map(Filter::Controller).into_iter().collect();
    match filter(of)? {
        Filter::Any => {}
        Filter::AllOf(more) => all.extend(more),
        f => all.push(f),
    }
    Ok(Ability::Static(StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: if all.is_empty() {
                Filter::Any
            } else {
                Filter::AllOf(all)
            },
        }),
        changes: vec![Change::Rule(Box::new(rule))],
        cond: None,
    }))
}

/// Whether [`ability`] lowers the change `c`.
fn ours(c: &Value) -> bool {
    shield(c).is_some()
        || kept_from(c).is_some()
        || nearest(c)
        || owned(c).is_some()
        || permit::owned(c)
        || permit::revealed(c).is_some()
}

/// A static that says of players something this family lowers and something it does not (a ban on casting beside one
/// on activating, a lower cost beside a permission to cast), or that changes several costs, alone or under one
/// condition: one static of each, for the same players (CR 604.1, 611.3a). So does one that keeps planeswalkers with
/// loyalty 0 and gives them something. `None` for any other ability.
pub(super) fn apart(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    use super::anyof::with;
    let whole = (kind(a) == Some("Conditional")).then(|| args(a));
    let one = match whole.map(|c| c.get("then").and_then(Value::arr)) {
        None => a,
        Some(Some([one])) => one,
        Some(_) => return None,
    };
    let x = args(one);
    if kind(one) != Some("Static") || kind(x) != Some("Ordinary") {
        return None;
    }
    let of_objects = x.get("affected")?.get("Players").is_none();
    let changes = x.get("changes").and_then(Value::arr)?;
    let (own, others): (Vec<_>, Vec<_>) = changes.iter().cloned().partition(|c| match of_objects {
        true => super::rule::keeps_at_zero_loyalty(c),
        false => ours(c),
    });
    if of_objects && own.is_empty() {
        return None;
    }
    let costs = others.len() > 1 && others.iter().all(super::costred::changes_a_cost);
    if own.is_empty() && !costs || others.is_empty() {
        return None;
    }
    let lowered = |part: Vec<Value>| {
        let since = crate::fields::mark();
        let mut copy = with(one, "args", &with(x, "changes", &Value::Arr(part)));
        if let Some(c) = whole {
            copy = with(a, "args", &with(c, "then", &Value::Arr(vec![copy])));
        }
        let lowered = super::ability::ability(&copy)?;
        crate::fields::read_rewritten(since, a, &copy);
        Ok(lowered)
    };
    // Wrong lowering (scenario mutant): what comes second is lost.
    if crate::toggle::on("second-player-rule-lost") {
        return Some(lowered(others).map(|x| vec![x]));
    }
    // CR 604.1: a skipped step, a ban on casting and a change of a cost are each an ability of their own
    // ([`replacement`]).
    let alone = |c: &Value| {
        let one = with(
            one,
            "args",
            &with(x, "changes", &Value::Arr(vec![c.clone()])),
        );
        costs || whole.is_none() && replacement(&one).is_some_and(|r| r.is_ok())
    };
    let (apart, others): (Vec<_>, Vec<_>) = match others.len() {
        1 => (Vec::new(), others),
        _ => others.into_iter().partition(alone),
    };
    let parts = core::iter::once(others).chain(apart.into_iter().map(|c| vec![c]));
    let parts = parts.chain([own]).filter(|p| !p.is_empty());
    Some(parts.map(lowered).collect())
}

/// The ability a `Static` ability's arguments `x` lower to when it is a
/// player rule, or `None` for today's path (`super::statics::ability`).
pub fn ability(x: &Value) -> Option<Result<Ability, Refusal>> {
    if kind(x) != Some("Ordinary") {
        return None;
    }
    let changes = x.get("changes").and_then(Value::arr)?;
    if let Some(r) = permit::top_has_plot(x) {
        return Some(r);
    }
    if let Some(warp) = permit::warp_in_hand(x, changes) {
        return Some(warp);
    }
    // Ours only when some change is a player rule this family lowers: any
    // other static keeps today's refusal.
    if !changes.iter().any(ours) {
        return None;
    }
    if let [one] = changes
        && let Some((spells, by_colours)) = shield(one)
    {
        return Some(shielded(x, spells, by_colours));
    }
    if let [one] = changes
        && let Some(ban) = kept_from(one)
    {
        return Some(over_their_own(x, ban));
    }
    if matches!(changes, [one] if nearest(one)) {
        return Some(sent_nearest(x));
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
        if let Some(first) = permit::first_each(affected, changes) {
            return first;
        }
        let who = match changes.iter().all(decides_how) {
            true => decider(affected)?,
            false => who(affected)?,
        };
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
        // CR 702.11c: your opponents alone have a hexproof that keeps you off, so the rule is yours.
        let despite = |c: &Change| matches!(c, Change::Rule(r) if **r == Rule::DespiteHexproof);
        if changes.iter().any(despite)
            && (changes.len() > 1 || who != PlayerSet::Opponents(PlayerRef::You))
        {
            return Err(shape("player rule players"));
        }
        let who = if changes.iter().all(|c| own_powers(c) || despite(c)) {
            YOU
        } else {
            who
        };
        Ok(Ability::Static(StaticAbility {
            scope: Scope::Players(who),
            changes,
            cond: None,
        }))
    })())
}
