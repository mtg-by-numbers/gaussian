//! `gx-front::lower::rule`: the rule lowering family: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1).
//!
//! [`change`] lowers a `Change::Rule` whose `RuleChange` is a `Prohibit` of
//! `Attack`, `Block` or `BeBlocked` with no further condition: "can't
//! attack" (CR 508.1c), "can't block" (CR 509.1b). A `BeBlocked` with a
//! filter is "can't be blocked by ..." (CR 509.1b): it lowers to
//! [`Rule::BlockedBy`], the one rule a `chars` bit cannot hold, with the
//! filter lowered by [`super::filter::filter`]. A `Block` with a filter is
//! its mirror, "can't block ..." (and "can block only ...", the `Not` of
//! it): [`Rule::CantBlockMatching`], the filter the attacker's. The affected set is the
//! static's or the effect's own. Refused by shape, each counted: an attack
//! prohibition with a filter (`shape:rule attack where`), and a "can't
//! block" or "can't be blocked" filter the lowering cannot take
//! (`shape:rule block except`, `shape:blocked except`).
//!
//! A `RuleChange::CombatCost` lowers to the one [`Rule::DeclareCost`] (CR 508.1g, 508.1h, 509.1d) when its
//! payer is the declaring player: what it is about ([`declared`]: an attack on anyone, on the source's
//! controller or on their planeswalkers, a block, or being blocked), and what is paid ([`declare_cost`]).
//! Everything else refuses by shape: another payer (`shape:combat payer`), another cost (`shape:combat cost`), another action
//! (`shape:combat action`), another player (`shape:combat players`) and an unread key
//! (`shape:combat key`).
//!
//! A `Prohibit` of a `CombatCost`'s own kinds refuses by shape (`shape:rule attack
//! where`) and another `RuleChange` refuses by name.
//!
//! A `RuleChange::RequireCombat` with `action: {"Attack":"Any"}` and
//! `amount: {"AtLeast":{"kind":"Constant","args":1}}` lowers to
//! [`Rule::MustAttack`] ("attacks each combat if able", CR 508.1d); one with
//! `action: {"Attack":{"Players": One(ControllerOf(AttachedTo(Source)))}}` and
//! `amount: {"AtLeast":{"kind":"Constant","args":1}}` lowers to
//! [`Rule::MustAttackHostController`] ("attacks enchanted permanent's
//! controller each combat if able", CR 508.1d); one with
//! `action: {"BeBlocked": <Any | CardType(Creature)>}` and
//! `amount: {"AtLeast":{"kind":"Constant","args":1}}` lowers to
//! [`Rule::MustBeBlocked`] ("must be blocked if able", CR 509.1c); one with
//! `action: {"BeBlocked": <Any | CardType(Creature)>}` and `amount: "Each"`
//! lowers to [`Rule::MustBeBlockedByAll`] ("all creatures able to block it do
//! so", CR 509.1c); and one with `action: {"BeBlocked": <filter>}` and
//! `amount: "Each"` lowers to [`Rule::MustBeBlockedByAllMatching`] ("all
//! creatures matching the filter able to block it do so", CR 509.1c) when
//! [`super::filter::filter`] lowers `<filter>`. Every other `RequireCombat`
//! shape (per-blocker requirements, other attack targets, other amounts,
//! unlowered blocker filters or unread keys) keeps its
//! `RuleChange::RequireCombat` refusal.
//!
//! A `RuleChange::UntapStep` with `behavior: "Skip"` and
//! `players: One(ControllerOf(Affected))` lowers to [`Rule::CantUntap`]
//! ("does not untap during its controller's untap step", CR 502.3). Every
//! other behavior or player set refuses by shape (`shape:untap step
//! behavior`, `shape:untap step who`), and any other key refuses
//! `RuleChange::UntapStep`.
//!
//! A `RuleChange::AttackException` of `{"defenders": "Any", "ignore":
//! "Defender"}` lowers to [`Rule::IgnoreDefender`] (CR 702.3b: "may attack as
//! though it did not have defender"); a `RuleChange::CombatDamage` of
//! `"UseToughness"` lowers to [`Rule::ToughnessDamage`] (CR 510.1c), of
//! `"NoAssignment"` to [`Rule::NoCombatDamage`] (CR 510.1a). Any other shape
//! of either keeps its `RuleChange` refusal; `AsUnblocked` and the other
//! `AttackCheck`s stay refused.
//!
//! A `RuleChange::GoadedBy` of the ability's controller, a static's or an effect's, lowers to
//! [`Rule::Goad`] (CR 701.15b); any other goader keeps the `RuleChange::GoadedBy` refusal.
//!
//! A `Prohibit` of `Activate` with the unrestricted filter lowers to
//! [`Rule::CantActivate`] ("its activated abilities can't be activated", CR
//! 602.5); one "unless they're mana abilities" lowers to [`Rule::CantActivateSome`], any other filter refuses.
//!
//! Refused by kind name: `ObjectAction::Counter` (no
//! counterspell is built) and the other `RuleChange`s.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::change::Change;
use gx_ir::cost::Cost;
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Measure;
use gx_ir::keyword::Keyword;
use gx_ir::players::Quality;
use gx_ir::rule::{AsThough, Attachment, AttackBar, Attacked, Declared, Happening, Rule};
use gx_ir::statics::{Scope, StaticAbility};

/// Whether `v` is the unrestricted filter: `"Any"` or `{"kind": "Any"}`.
fn any(v: &Value) -> bool {
    v.str() == Some("Any") || kind(v) == Some("Any")
}

/// Whether `r` is one of the blocker combat checks (`gx-compile::rule::Kind::Blocker`).
pub(in crate::lower) const fn is_blocker_check(r: &Rule) -> bool {
    match r {
        Rule::BlockedBy(_)
        | Rule::MaxBlockers(_)
        | Rule::CantBlockMatching(_)
        | Rule::MinBlockers(_)
        | Rule::BlockedOnlyByAll
        | Rule::BlockExtra(_)
        | Rule::BlockExtraEach(_)
        | Rule::Company { .. }
        | Rule::BlocksDespite(_)
        | Rule::AssignAsUnblocked { .. } => true,
        // `gx-compile::rule::kind` places every rule, and refuses one that nothing reads.
        _ => false,
    }
}

/// The rule of an action `a` that is an event which can't happen to an object, or with `player` to a player
/// (CR 614.17, 122.1); `None` for any other action. A kind of counter the subject never has refuses.
pub(super) fn cant_happen(a: &Value, player: bool) -> Option<Result<Rule, Refusal>> {
    if let Some([(k, v)]) = a.obj() {
        let kind = || match v {
            Value::Null => Ok(None),
            v if !player => super::counter::object_kind(v).map(Some),
            v => match super::counter::kind(v)? {
                k if k.on_player() => Ok(Some(k)),
                _ => Err(shape("object counter on player")),
            },
        };
        return (k == "ReceiveCounters")
            .then(|| kind().map(|k| Rule::CantHappen(Happening::ReceiveCounters(k))));
    }
    let on = match a.str().filter(|_| !player)? {
        "Untap" => Happening::Untap,
        "TurnFaceUp" => Happening::TurnFaceUp,
        "PhaseIn" => Happening::PhaseIn,
        "BecomeSuspected" => Happening::BecomeSuspected,
        // CR 701.21a, 614.17b: for a cost and by an effect alike.
        "Sacrifice" => Happening::Sacrificed,
        _ => return None,
    };
    Some(Ok(Rule::CantHappen(on)))
}

/// The rule a `Prohibit` of action `a` lowers to (CR 508.1c, 509.1b).
fn prohibit(a: &Value) -> Result<Rule, Refusal> {
    // CR 701.19c: said of one permanent or of a set.
    if a.str() == Some("Regenerate") {
        return Ok(Rule::CantBeRegenerated);
    }
    if let Some(r) = cant_happen(a, false) {
        return r;
    }
    let Some([(k, v)]) = a.obj() else {
        return match a.str() {
            // CR 101.2, 701.6a: "can't be countered", said of other spells than the source.
            Some("Counter") => Ok(Rule::CantBeCountered),
            // CR 702.122d.
            Some("Crew") => Ok(Rule::CantCrew),
            // CR 702.196b.
            Some("BeBeamedUp") => Ok(Rule::CantBeamUp),
            // CR 508.1c: "can't be attacked" is a cap of 0 attackers on the permanent.
            Some("BeAttacked") => Ok(Rule::MaxAttackersOnSelf(0)),
            Some(s) => Err(format!("ObjectAction::{s}")),
            None => Err(shape("rule prohibit")),
        };
    };
    match (k.as_str(), any(v)) {
        ("Attack", true) => Ok(Rule::CantAttack),
        ("Block", true) => Ok(Rule::CantBlock),
        ("BeBlocked", true) => Ok(Rule::CantBeBlocked),
        // CR 602.5, 605.1a, 606.1: no activated ability of the object, mana and
        // loyalty abilities included (the unrestricted filter alone).
        // Mutant: the ban lowers to a harmless rule, the abilities stay usable.
        ("Activate", true) if crate::toggle::on("activate-ban-ignored") => Ok(Rule::MayExert),
        ("Activate", true) => Ok(Rule::CantActivate),
        // CR 602.5, 605.1a: "unless they're mana abilities"; the objects are the static's subject.
        ("Activate", false) => match super::player_rule::activated(v)? {
            (which, Filter::Any) => Ok(Rule::CantActivateSome(which, Filter::Any)),
            _ => Err("ObjectAction::Activate".to_owned()),
        },
        // CR 508.1c, 802.3a: where the creatures may attack.
        ("Attack", false) => attack_where(v),
        // CR 509.1b: "can't block creatures with flying", "can block only
        // creatures with flying" (`Not` of them): the filter is the attacker's.
        ("Block", false) => super::filter::filter(v)
            .map(|f| match f {
                Filter::Not(x) if crate::toggle::on("cant-block-only-inverted") => *x,
                f => f,
            })
            .map(Rule::CantBlockMatching)
            .map_err(|_| shape("rule block except")),
        // CR 509.1b: the filter is a blocker filter, "can't be blocked by ...".
        ("BeBlocked", false) => blocked_by_player(v)
            .unwrap_or_else(|| super::filter::filter(v))
            .map(Rule::BlockedBy)
            .map_err(|_| shape("blocked except")),
        // CR 115.1, 101.2: the filter is of the spell or ability that would target.
        ("BeTargeted", _) => super::filter::filter(v).map(Rule::CantBeTargeted),
        ("BeAttachedBy", _) => kept_off(v).map(Rule::CantBeAttached),
        _ => Err(format!("ObjectAction::{k}")),
    }
}

/// "Creatures the monarch controls" as blockers (CR 509.1b, 726.1): what the player who controls them is;
/// `None` for any other set.
fn blocked_by_player(v: &Value) -> Option<Result<Filter, Refusal>> {
    let [creatures, whose] = args(v).arr().filter(|_| kind(v) == Some("AllOf"))? else {
        return None;
    };
    let of = args(whose);
    let monarch = kind(whose) == Some("ControlledBy")
        && kind(of) == Some("One")
        && kind(args(of)) == Some("Holder")
        && args(args(of)).str() == Some("Monarch");
    (monarch && unrestricted_creatures(creatures))
        .then(|| Ok(Filter::Player(Box::new(Quality::Monarch))))
}

/// "Can't be blocked as long as defending player ...", or with `unless` unless they are so (CR 509.1b): the
/// body `v` of a `BlockedByDefender`. The defending player of a creature is who controls its blockers.
fn blocked_by_defender(v: &Value) -> Result<Rule, Refusal> {
    super::statics::check_keys(v, &["players", "unless"])?;
    let bad = || shape("blocked by defender");
    let players = v.get("players").filter(|p| kind(p) == Some("Matching"));
    let body = args(players.ok_or_else(bad)?);
    let (Some(binding), Some(asked)) = (body.get("binding"), body.get("condition")) else {
        return Err(bad());
    };
    let is = player_is(binding, asked).map_err(|_| bad())?;
    Ok(Rule::BlockedBy(match v.get("unless") {
        Some(Value::Bool(true)) => Filter::Not(Box::new(is)),
        _ => is,
    }))
}

/// The attachments a `BeAttachedBy` prohibition `v` names (CR 301.5, 303.4c): Equipment, or Auras other
/// than the source ("other Auras"). One that keeps the attachments already there refuses: whether it was
/// there first is not known.
fn kept_off(v: &Value) -> Result<Attachment, Refusal> {
    let refuse = || "ObjectAction::BeAttachedBy".to_owned();
    super::statics::check_keys(v, &["attachments", "keep_existing"]).map_err(|_| refuse())?;
    if v.get("keep_existing") != Some(&Value::Bool(false)) {
        return Err(refuse());
    }
    let what = super::filter::filter(v.get("attachments").unwrap_or(&Value::Null))?;
    let named = |s: &str| Filter::Subtype(s.to_owned());
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    match what {
        f if f == named("Equipment") => Ok(Attachment::Equipment),
        Filter::AllOf(fs) if fs == [named("Aura"), other] => Ok(Attachment::Aura),
        _ => Err(refuse()),
    }
}

/// Whether `set` is the players the source has attacked this turn.
fn attacked_already(set: &Value) -> bool {
    fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
        v.get(k).unwrap_or(&Value::Null)
    }
    let is = |v: &Value, k: &str| kind(v) == Some(k);
    let (m, did) = (args(set), at(args(set), "condition"));
    let (did, who) = (args(did), at(m, "binding").int());
    let by = at(at(did, "event"), "AttackedBy");
    is(set, "Matching")
        && is(at(m, "condition"), "PlayerDid")
        && who.is_some()
        && is(at(did, "player"), "Bound")
        && args(at(did, "player")).int() == who
        && at(did, "window").str() == Some("ThisTurn")
        && is(by, "SameObject")
        && is(args(by), "Source")
}

/// The rule an `Attack` prohibition `v` with a defender set lowers to (CR
/// 508.1c, 802.3a): "can't attack you" is `Players(One(AbilityController))`,
/// and with your planeswalkers `PlayersAndPlaneswalkers` of the same set, so
/// the walkers form never lowers as the seat alone; "can't attack unless
/// defending player ..." is `DefendingPlayers` of a condition on that player
/// ([`defender_is`]). Any other set refuses (`shape:rule attack who`).
fn attack_where(v: &Value) -> Result<Rule, Refusal> {
    match single(v) {
        // CR 508.6: "a player it has already attacked this turn".
        Some(("Players", set)) if attacked_already(set) => {
            let by = Filter::Player(Box::new(Quality::AttackedBySource));
            Ok(Rule::CantAttackIf(by))
        }
        Some(("Players", set)) => barred_owner(set).map(|owner| Rule::CantAttackYou {
            what: Attacked::Player,
            owner,
        }),
        Some(("PlayersAndPlaneswalkers", set)) => {
            barred_owner(set).map(|owner| Rule::CantAttackYou {
                what: match crate::toggle::on("attack-walkers-as-players") {
                    true => Attacked::Player,
                    false => Attacked::PlayerOrPlaneswalkers,
                },
                owner,
            })
        }
        // CR 508.1b, 508.1c: "permanents you control", which creatures can attack: planeswalkers and battles.
        Some(("Objects", set))
            if super::filter::set(set).ok().as_ref() == Some(&your_permanents()) =>
        {
            Ok(Rule::CantAttackYou {
                what: Attacked::Permanents,
                owner: false,
            })
        }
        Some(("DefendingPlayers", m)) => defender_is(m).map(Rule::CantAttackUnless),
        // Some of your permanents only: "Dragons you control", planeswalkers or battles.
        Some(("Objects", f)) => match super::filter::filter(f) {
            Ok(Filter::AllOf(v)) if v.contains(&Filter::Controller(Relation::You)) => {
                Ok(Rule::CantAttackYou {
                    what: Attacked::Matching(Filter::AllOf(v)),
                    owner: false,
                })
            }
            _ => Err(shape("rule attack who")),
        },
        _ => Err(shape("rule attack who")),
    }
}

/// "Permanents you control" (CR 109.2).
fn your_permanents() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Controller(Relation::You)]),
    }
}

/// What `Matching(binding 0, Not(condition))` asks of the defending player: "unless defending player
/// controls a [permanent]" is the filter of the permanent, any other a [`Filter::Player`], as of a
/// target player. What neither reads refuses (`shape:rule attack unless`).
fn defender_is(m: &Value) -> Result<Filter, Refusal> {
    let bad = || shape("rule attack unless");
    let body = args(m);
    let binding = body.get("binding").ok_or_else(bad)?;
    let cond = body.get("condition").ok_or_else(bad)?;
    if kind(m) != Some("Matching")
        || binding.int() != Some(0)
        || body.obj().is_some_and(|p| p.len() != 2)
        || kind(cond) != Some("Not")
    {
        return Err(bad());
    }
    let asked = args(cond);
    if let Some(f) = defender_controls(asked) {
        return f;
    }
    // "Controls an enchantment or an enchanted permanent" is one permanent that is either.
    if kind(asked) == Some("AnyOf") {
        let each = args(asked).arr().ok_or_else(bad)?.iter();
        let one = |c| match super::players::quality::matching(binding, c) {
            Ok(Quality::AtLeast(Measure::Count(f), 1)) => Ok(f),
            _ => Err(bad()),
        };
        let each = each.map(one);
        let some = Measure::Count(Filter::AnyOf(each.collect::<Result<_, _>>()?));
        return Ok(Filter::Player(Box::new(Quality::AtLeast(some, 1))));
    }
    player_is(binding, asked).map_err(|_| bad())
}

/// The [`Filter::Player`] of the condition `asked` of the player bound by `binding`.
fn player_is(binding: &Value, asked: &Value) -> Result<Filter, Refusal> {
    super::players::quality::matching(binding, asked).map(|q| Filter::Player(Box::new(q)))
}

/// "Can't block unless ..." of the attacking player (CR 506.2, 509.1b): the condition `c` read with
/// that player bound.
fn blocks_only_if(c: &Value) -> Result<Rule, Refusal> {
    let copy = super::players::quality::with_attacker_bound(c);
    let since = crate::fields::mark();
    let f = player_is(&Value::Int(0), &copy).map_err(|_| shape("rule block only if"))?;
    crate::fields::read_rewritten(since, c, &copy);
    Ok(Rule::CantBlockUnless(f))
}

/// The permanent filter of a count of permanents on the bound player's battlefield of at least one;
/// `None` for any other condition.
fn defender_controls(cond: &Value) -> Option<Result<Filter, Refusal>> {
    let cmp = args(cond);
    let (left, test) = (cmp.get("left")?, cmp.get("test")?);
    let at_least_one = kind(test) == Some("Compare")
        && args(test).get("comparison").and_then(Value::str) == Some("GreaterOrEqual")
        && args(test)
            .get("value")
            .is_some_and(|x| kind(x) == Some("Constant") && args(x).int() == Some(1));
    let set = args(left);
    let held = args(set);
    let scope = held.get("scope").and_then(single);
    let bound = matches!(scope, Some(("Players", p))
    if p.get("zone").and_then(Value::str) == Some("Battlefield")
        && p.get("players").is_some_and(|x| {
            kind(x) == Some("One")
                && kind(args(x)) == Some("Bound")
                && args(args(x)).int() == Some(0)
        }));
    if kind(cond) != Some("Compare")
        || kind(left) != Some("CountObjects")
        || kind(set) != Some("Zone")
        || kind(held) != Some("Permanent")
        || !at_least_one
        || !bound
    {
        return None;
    }
    if crate::toggle::on("attack-unless-filter-dropped") {
        return Some(Ok(Filter::Any));
    }
    let f = super::filter::filter(held.get("filter")?);
    Some(f.map_err(|_| shape("rule attack unless")))
}

/// The keys a `CombatCost` reads; any other key refuses (`shape:combat key`).
const COST_KEYS: [&str; 3] = ["action", "cost", "payer"];

/// Refuses a `CombatCost` key this family does not read (TC1-I363: no silent
/// drops), unless its value is inert.
fn keys(v: &Value) -> Result<(), Refusal> {
    for (k, x) in v.obj().unwrap_or(&[]) {
        if !COST_KEYS.contains(&k.as_str()) && !super::statics::is_inert(x) {
            return Err(shape("combat key"));
        }
    }
    Ok(())
}

/// What a `CombatCost` has the player pay (CR 508.1h, 509.1d). "Each counter on that creature" is of the creature
/// that is declared, a binding of its own.
fn declare_cost(v: &Value) -> Result<Cost, Refusal> {
    use super::each_object::{bound_ref, fresh_binding, with, with_affected_as};
    let k = fresh_binding()?;
    with(k, ObjRef::Bound(k), || {
        with_affected_as(v, &bound_ref(k), super::pay::cost)
    })
    .ok()
    // A cost of nothing isn't a cost this family reads.
    .filter(|c| !c.parts.is_empty())
    .ok_or_else(|| shape("combat cost"))
}

/// The player set of an attack a tax covers: the source's controller, alone.
fn you(set: &Value) -> Result<(), Refusal> {
    match super::filter::player_set(set)? {
        PlayerSet::One(PlayerRef::You) => Ok(()),
        _ => Err(shape("combat players")),
    }
}

/// Whether the player `set` an attack is barred from is the source's owner (`true`) or its
/// controller (`false`); any other set refuses (CR 108.3, 508.1c).
fn barred_owner(set: &Value) -> Result<bool, Refusal> {
    match super::filter::player_set(set) {
        Ok(PlayerSet::One(PlayerRef::You)) => Ok(false),
        Ok(PlayerSet::One(PlayerRef::OwnerOf(gx_ir::filter::ObjRef::Source))) => Ok(true),
        _ => Err(shape("rule attack who")),
    }
}

/// The one key of a one-entry object, and its value.
fn single(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => {
            crate::fields::read(x);
            Some((k.as_str(), x))
        }
        _ => None,
    }
}

/// The rule a `CombatCost` body `v` lowers to (CR 508.1g-508.1h, 509.1d).
fn combat_cost(v: &Value) -> Result<Rule, Refusal> {
    keys(v)?;
    if kind(v.get("payer").unwrap_or(&Value::Null)) != Some("DeclaringPlayer") {
        return Err(shape("combat payer"));
    }
    Ok(Rule::DeclareCost {
        act: declared(v.get("action").unwrap_or(&Value::Null))?,
        cost: declare_cost(v.get("cost").unwrap_or(&Value::Null))?,
    })
}

/// What a `CombatCost` with this `action` is paid for.
fn declared(action: &Value) -> Result<Declared, Refusal> {
    let bad = || shape("combat action");
    let (a, body) = single(action).ok_or_else(bad)?;
    Ok(match a {
        "Attack" if any(body) => Declared::Attack(None),
        "Attack" => Declared::Attack(Some(match single(body) {
            // CR 508.1h: the player alone, or also their planeswalkers.
            Some(("Players", set)) => you(set).map(|()| Attacked::Player)?,
            Some(("PlayersAndPlaneswalkers", set)) => {
                you(set).map(|()| Attacked::PlayerOrPlaneswalkers)?
            }
            Some(("Objects", f)) => match super::filter::filter(f)? {
                Filter::AllOf(v) if v == YOUR_WALKERS => Attacked::Planeswalkers,
                _ => return Err(bad()),
            },
            _ => return Err(bad()),
        })),
        "Block" => Declared::Block(super::filter::filter(body)?),
        "BeBlocked" if any(body) => Declared::BeBlocked,
        _ => return Err(bad()),
    })
}

/// "Planeswalkers you control".
const YOUR_WALKERS: [Filter; 2] = [
    Filter::Type(CardType::Planeswalker),
    Filter::Controller(Relation::You),
];

/// The keys a `RequireCombat` reads; any other non-inert key refuses.
const REQUIRE_KEYS: [&str; 2] = ["action", "amount"];

/// Whether `body` is the unrestricted creature blocker filter (`Any` or
/// `CardType(Creature)`).
fn unrestricted_creatures(body: &Value) -> bool {
    any(body) || (tagged(body, "CardType") && args(body).str() == Some("Creature"))
}

/// Whether `body` is `Players(One(ControllerOf(AttachedTo(Source))))` with no
/// extra keys (CR 508.1d).
fn host_controller(body: &Value) -> bool {
    let Some(("Players", players)) = single(body) else {
        return false;
    };
    let who = args(players);
    let host = args(who);
    let src = args(host);
    tagged(players, "One")
        && tagged(who, "ControllerOf")
        && tagged(host, "AttachedTo")
        && kind(src) == Some("Source")
        && src.obj().is_some_and(|p| p.len() == 1)
}

/// Attack branch of `RuleChange::RequireCombat` (CR 508.1d).
fn require_attack(body: &Value) -> Result<Rule, Refusal> {
    if any(body) {
        return Ok(if crate::toggle::on("must-attack-as-cant") {
            Rule::CantAttack
        } else {
            Rule::MustAttack
        });
    }
    if host_controller(body) {
        return Ok(if crate::toggle::on("must-attack-as-cant") {
            Rule::CantAttack
        } else if crate::toggle::on("must-attack-host-as-any") {
            Rule::MustAttack
        } else {
            Rule::MustAttackHostController
        });
    }
    if let Some(("Players", players)) = single(body)
        && let Ok(PlayerSet::One(p)) = super::filter::player_set(players)
        && matches!(
            p,
            PlayerRef::You | PlayerRef::Target(_) | PlayerRef::Bound(_) | PlayerRef::EventSubject
        )
    {
        return Ok(if crate::toggle::on("must-attack-as-cant") {
            Rule::CantAttack
        } else {
            Rule::MustAttackPlayer(p)
        });
    }
    // "An opponent with the most life among your opponents": which of several is the attacker's choice.
    if let Some(("Players", players)) = single(body)
        && let Ok((gx_ir::effect::Players::Opponents, is @ Filter::Player(_))) =
            super::players::quality::target(players)
    {
        return Ok(Rule::MustAttackOneOf(is));
    }
    Err("RuleChange::RequireCombat".into())
}

/// Block branch of `RuleChange::RequireCombat` (CR 509.1c): "blocks each
/// combat / this turn / this combat if able" (`Any`), or "blocks <object>
/// this turn / this combat if able" (`SameObject` of source, target, or the
/// triggering event's subject).
fn require_block(body: &Value) -> Result<Rule, Refusal> {
    if any(body) {
        return Ok(Rule::MustBlock);
    }
    if tagged(body, "SameObject") {
        let obj = args(body);
        if kind(obj) == Some("EventSubject") && obj.obj().is_some_and(|p| p.len() == 1) {
            return Ok(Rule::MustBlockObject(ObjRef::EventSubject));
        }
        if let Ok(r @ (ObjRef::Source | ObjRef::Target(_))) = super::filter::obj_ref(obj) {
            return Ok(Rule::MustBlockObject(r));
        }
    }
    Err("RuleChange::RequireCombat".into())
}

/// BeBlocked branch of `RuleChange::RequireCombat` (CR 509.1c).
fn require_be_blocked(body: &Value, amount: &Value, at_least_one: bool) -> Result<Rule, Refusal> {
    if at_least_one && unrestricted_creatures(body) {
        return Ok(Rule::MustBeBlocked);
    }
    // "Must be blocked by two or more creatures if able".
    let two = matches!(
        single(amount),
        Some(("AtLeast", expr)) if tagged(expr, "Constant") && args(expr).int() == Some(2)
    );
    if two && unrestricted_creatures(body) {
        return Ok(Rule::MustBeBlockedByTwo);
    }
    if !at_least_one && amount.str() != Some("Each") {
        return Err("RuleChange::RequireCombat".into());
    }
    if unrestricted_creatures(body) {
        return Ok(Rule::MustBeBlockedByAll);
    }
    let f = super::filter::filter(body).map_err(|_| "RuleChange::RequireCombat".to_owned())?;
    Ok(if at_least_one {
        Rule::MustBeBlockedBy(f)
    } else if crate::toggle::on("filtered-lure-drops-filter") {
        Rule::MustBeBlockedByAll
    } else {
        Rule::MustBeBlockedByAllMatching(f)
    })
}

/// The rule a `RequireCombat` body `v` lowers to (CR 508.1d, 509.1c):
/// `Attack: Any` with `AtLeast(Constant 1)` becomes [`Rule::MustAttack`];
/// `Attack: Players(One(ControllerOf(AttachedTo(Source))))` with
/// `AtLeast(Constant 1)` becomes [`Rule::MustAttackHostController`];
/// `BeBlocked: Any | CardType(Creature)` with `AtLeast(Constant 1)` becomes
/// [`Rule::MustBeBlocked`]; `BeBlocked: Any | CardType(Creature)` with `Each`
/// becomes [`Rule::MustBeBlockedByAll`]; `BeBlocked: <filter>` with `Each`
/// becomes [`Rule::MustBeBlockedByAllMatching`], with `AtLeast(Constant 1)`
/// [`Rule::MustBeBlockedBy`]; `BeBlocked: Any` with `AtLeast(Constant 2)`
/// becomes [`Rule::MustBeBlockedByTwo`]; every other shape keeps its
/// `RuleChange::RequireCombat` refusal.
fn require_combat(v: &Value) -> Result<Rule, Refusal> {
    let Some(pairs) = v.obj() else {
        return Err("RuleChange::RequireCombat".into());
    };
    for (k, x) in pairs {
        if !REQUIRE_KEYS.contains(&k.as_str()) && !super::statics::is_inert(x) {
            return Err("RuleChange::RequireCombat".into());
        }
    }
    let action = v.get("action").unwrap_or(&Value::Null);
    let amount = v.get("amount").unwrap_or(&Value::Null);
    let at_least_one = matches!(
        single(amount),
        Some(("AtLeast", expr)) if tagged(expr, "Constant") && args(expr).int() == Some(1)
    );
    match single(action) {
        Some(("Attack", body)) if at_least_one => require_attack(body),
        Some(("Block", body)) if at_least_one => require_block(body),
        Some(("BeBlocked", body)) => require_be_blocked(body, amount, at_least_one),
        _ => Err("RuleChange::RequireCombat".into()),
    }
}

/// The keys an `UntapStep` reads; any other non-inert key refuses.
const UNTAP_KEYS: [&str; 2] = ["behavior", "players"];

/// Whether `v` is exactly `{kind: name, args: ...}` with no other key.
fn tagged(v: &Value, name: &str) -> bool {
    kind(v) == Some(name) && v.obj().is_some_and(|p| p.len() == 2)
}

/// The rule an `UntapStep` body `v` lowers to (CR 502.3): the one shape
/// "Skip / One(ControllerOf(Affected))" is [`Rule::CantUntap`], and the same "Optional" is
/// [`Rule::MayStayTapped`]; any other
/// behavior or player set refuses by shape, and any other key by kind name.
fn untap_step(v: &Value) -> Result<Rule, Refusal> {
    let Some(pairs) = v.obj() else {
        return Err("RuleChange::UntapStep".into());
    };
    for (k, x) in pairs {
        if !UNTAP_KEYS.contains(&k.as_str()) && !super::statics::is_inert(x) {
            return Err("RuleChange::UntapStep".into());
        }
    }
    let players = v.get("players").unwrap_or(&Value::Null);
    // CR 502.3: "untap during each other player's untap step", every player but the controller.
    if v.get("behavior").and_then(Value::str) == Some("Additional") {
        let others =
            tagged(players, "OthersThan") && kind(args(players)) == Some("AbilityController");
        return if others {
            Ok(Rule::UntapEachOtherStep)
        } else {
            Err(shape("untap step who"))
        };
    }
    let rule = match v.get("behavior").and_then(Value::str) {
        Some("Skip") => Rule::CantUntap,
        Some("Optional") => Rule::MayStayTapped,
        _ => return Err(shape("untap step behavior")),
    };
    let who = args(players);
    let affected = args(who);
    let exact = tagged(players, "One")
        && tagged(who, "ControllerOf")
        && kind(affected) == Some("Affected")
        && affected.obj().is_some_and(|p| p.len() == 1);
    if !exact {
        return Err(shape("untap step who"));
    }
    Ok(rule)
}

/// The keys a `CombatGroup` reads; any other non-inert key refuses.
const GROUP_KEYS: [&str; 5] = [
    "amount",
    "comparison",
    "others_only",
    "participants",
    "role",
];

/// The change a `CombatGroup` body `v` lowers to (CR 509.1b, 702.111a): a
/// blocked attacker with unrestricted creature participants (`Any` or
/// `CardType(Creature)`) and a constant amount `n` lowers `LessOrEqual` (`n >= 1`)
/// to [`Rule::MaxBlockers`] ("at most 0" is "can't be blocked", a different
/// rule) and `GreaterOrEqual` (`n >= 2`) to [`Rule::MinBlockers`] ("at least
/// 1" is no restriction). The blockers counted are every blocker: a count of
/// only the others (`others_only`) is another group and refuses. Every other
/// role, comparison, amount or participant set refuses by shape
/// (`shape:combat group`), as does an unread key.
///
/// The role of an attacker or a blocker is [`Rule::Company`] ([`company`]).
fn combat_group(v: &Value) -> Result<Rule, Refusal> {
    let Some(pairs) = v.obj() else {
        return Err(shape("combat group"));
    };
    for (k, x) in pairs {
        if !GROUP_KEYS.contains(&k.as_str()) && !super::statics::is_inert(x) {
            return Err(shape("combat group"));
        }
    }
    let field = |k| v.get(k).unwrap_or(&Value::Null);
    let amount = field("amount");
    if let Some(role @ ("Attacker" | "Blocker")) = field("role").str() {
        return company(v, role == "Blocker").ok_or_else(|| shape("combat group"))?;
    }
    let common = field("role").str() == Some("BlockedAttacker")
        && matches!(field("others_only"), Value::Null | Value::Bool(false))
        && unrestricted_creatures(field("participants"))
        && kind(amount) == Some("Constant");
    let Some(n) = common.then(|| args(amount).int()).flatten() else {
        return Err(shape("combat group"));
    };
    match field("comparison").str() {
        Some("LessOrEqual") if n >= 1 => u8::try_from(n)
            .map(Rule::MaxBlockers)
            .map_err(|_| shape("combat group")),
        Some("GreaterOrEqual") if n >= 2 => u8::try_from(n)
            .map(Rule::MinBlockers)
            .map_err(|_| shape("combat group")),
        _ => Err(shape("combat group")),
    }
}

/// "Can't attack alone", "can only attack alone", "no more than two creatures can block": how many
/// others must be declared with an attacker or blocker, and how many may be (CR 506.5, 508.1c,
/// 509.1b). The group counts the creature itself unless it is of the others only. A limit is on every
/// creature declared, and only one of no other or of one other is built. `None` for any other shape.
fn company(v: &Value, blocks: bool) -> Option<Result<Rule, Refusal>> {
    let amount = v.get("amount").filter(|a| kind(a) == Some("Constant"))?;
    let n = u8::try_from(args(amount).int()?).ok()?;
    let own = match v.get("others_only")? {
        Value::Bool(others) => u8::from(!others),
        _ => return None,
    };
    let any = unrestricted_creatures(v.get("participants")?);
    let (least, most) = match v.get("comparison")?.str()? {
        "Greater" => (n.checked_add(1)?.checked_sub(own)?, None),
        "GreaterOrEqual" => (n.checked_sub(own)?, None),
        // Its own attack alone: one creature in all.
        "Equal" if own == 1 && n == 1 => (0, Some(0)),
        "LessOrEqual" => (0, Some(n.checked_sub(own)?)),
        _ => return None,
    };
    if most.is_some_and(|m| m > 1 || !any) || (least == 0 && most.is_none()) {
        return None;
    }
    let others = if any {
        Ok(Filter::Any)
    } else {
        // The creature the rule is of is its static's source (`gx-compile` refuses any other).
        let me = Value::Obj(vec![("kind".to_owned(), Value::Str("Source".to_owned()))]);
        let of = super::each_object::with_affected_as;
        of(v.get("participants")?, &me, super::filter::filter)
    };
    Some(others.map(|others| Rule::Company {
        blocks,
        least,
        most,
        others,
    }))
}

/// "Can block creatures with landwalk as though they didn't have it" (CR 509.1b, 609.4): the rule the
/// body `v` of a `BlocksDespite` (the attackers have not the ability) or, with `own`, of a
/// `BlocksAsThoughHas` (the blocker has it) lowers to. The two differ for a blocker that has shadow
/// itself (CR 702.28b). Flying refuses: "as though it had reach" also meets "can't be blocked except by
/// creatures with flying or reach", which this rule does not say.
fn blocks_despite(v: &Value, own: bool) -> Result<Rule, Refusal> {
    super::statics::check_keys(v, &["attackers", "evasion"])?;
    let evasion = v.get("evasion").and_then(Value::str);
    let what = match evasion.filter(|_| v.get("attackers").is_some_and(any)) {
        Some("Landwalk") if !own => AsThough::NoWalk(None),
        Some("Shadow") if own => AsThough::HasShadow,
        Some("Shadow") => AsThough::NoShadow,
        _ if own => return Err("RuleChange::BlocksAsThoughHas".into()),
        _ => return Err("RuleChange::BlocksDespite".into()),
    };
    Ok(Rule::BlocksDespite(what))
}

/// The filter of the permanents on the battlefield that `set` is; `None` for another set.
fn every_permanent(set: &Value) -> Option<&Value> {
    let zone = args(set);
    let field = matches!(zone.get("scope").and_then(single), Some(("Shared", z)) if z.str() == Some("Battlefield"));
    let permanents = zone.get("kind").and_then(Value::str) == Some("Permanent");
    zone.get("filter")
        .filter(|_| kind(set) == Some("Zone") && field && permanents)
}

/// The static `x` that lets its own permanent be attached only to what passes a filter (CR 301.5): as an
/// Aura's enchant ability says it (CR 702.5a). `None` for another static.
pub(super) fn attached_only_to(x: &Value) -> Option<Result<Keyword, Refusal>> {
    let [c] = x.get("changes")?.arr()? else {
        return None;
    };
    let (_, to) =
        single(args(c)).filter(|(k, _)| kind(c) == Some("Rule") && *k == "AttachOnlyTo")?;
    let own = x
        .get("affected")
        .is_some_and(|a| matches!(super::statics::scope(a), Ok(Scope::This)));
    Some(match own {
        true => super::filter::filter(to).map(|f| Keyword::EnchantWhere(Box::new(f))),
        false => Err("RuleChange::AttachOnlyTo".into()),
    })
}

/// "Creatures with swampwalk can be blocked as though they didn't have swampwalk" (CR 509.1b, 609.4,
/// 702.14c): the static `x` as the rule it gives every creature that blocks. That the attackers have
/// the ability needs no reading: the rule passes over it and nothing else. `None` for another static.
pub(super) fn blocked_as_though(x: &Value) -> Option<Result<StaticAbility, Refusal>> {
    let [c] = x.get("changes")?.arr()? else {
        return None;
    };
    let (_, term) = single(args(c))
        .filter(|(k, _)| kind(c) == Some("Rule") && *k == "BlockedAsThoughLacking")?;
    let read = || {
        let (_, set) = single(x.get("affected")?).filter(|(k, _)| *k == "Objects")?;
        let all = every_permanent(set).filter(|f| kind(f) == Some("AllOf"))?;
        let [creature, with] = args(all).arr()? else {
            return None;
        };
        let every = !any(creature)
            && unrestricted_creatures(creature)
            && kind(with) == Some("HasKeyword")
            && kind(args(with)) == Some("Landwalk");
        let had = every.then(|| super::mech::landwalk(args(args(with))).ok())??;
        let t = args(term);
        let lacks = kind(term) == Some("Term")
            && t.get("family").and_then(Value::str) == Some("CheckHasable")
            && t.get("form").and_then(Value::str) == Some("Landwalk");
        let [lands] = t.get("operands").filter(|_| lacks)?.arr()? else {
            return None;
        };
        let lands = every_permanent(args(lands)).filter(|_| kind(lands) == Some("Objects"))?;
        let Keyword::Landwalk(walk) = had else {
            return None;
        };
        (super::mech::landwalk(lands).ok()? == had).then_some(walk)
    };
    Some(match read() {
        Some(walk) => Ok(StaticAbility {
            scope: Scope::Objects(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Creature),
            }),
            changes: vec![Change::Rule(Box::new(Rule::BlocksDespite(
                AsThough::NoWalk(Some(walk)),
            )))],
            cond: None,
        }),
        None => Err("RuleChange::BlockedAsThoughLacking".into()),
    })
}

/// The rule an `AttackException` body `v` lowers to (CR 302.6, 508.1a, 609.4, 702.3b): what does not keep the
/// creatures from attacking, and whom they can attack so. "Although it has defender, at any defender" is
/// [`Rule::IgnoreDefender`]. Another defender set, another ignored thing or an unread key refuses by name.
fn attack_exception(v: &Value) -> Result<Rule, Refusal> {
    let refuse = || Refusal::from("RuleChange::AttackException");
    super::statics::check_keys(v, &["defenders", "ignore"])?;
    let despite = match v.get("ignore").and_then(Value::str) {
        Some("Defender") => AttackBar::Defender,
        Some("SummoningSickness") => AttackBar::Sickness,
        _ => return Err(refuse()),
    };
    let whom = v.get("defenders").ok_or_else(refuse)?;
    if any(whom) {
        return Ok(match despite {
            AttackBar::Defender => Rule::IgnoreDefender,
            AttackBar::Sickness => Rule::AttackDespite {
                despite,
                whom: Filter::Any,
                walkers: true,
            },
        });
    }
    let (who, walkers) = match single(whom) {
        Some(("Players", p)) => (p, false),
        Some(("PlayersAndPlaneswalkers", p)) => (p, true),
        _ => return Err(refuse()),
    };
    // CR 609.4: "players who attacked you during their last turn".
    if kind(who) == Some("Matching") {
        let part = |k| args(who).get(k).unwrap_or(&Value::Null);
        let binding = part("binding");
        let first = Value::Int(0);
        let binding = if binding.is_null() { &first } else { binding };
        let which = super::players::quality::matching(binding, part("condition"))?;
        return Ok(Rule::AttackDespite {
            despite,
            whom: Filter::Player(Box::new(which)),
            walkers,
        });
    }
    match super::filter::player_set(who)? {
        PlayerSet::Opponents(PlayerRef::You) => Ok(Rule::AttackDespite {
            despite,
            whom: Filter::Player(Box::new(Quality::Not(PlayerRef::You))),
            walkers,
        }),
        _ => Err(refuse()),
    }
}

/// The rule a `TapPowerBonus` body `v` lowers to (CR 702.122a): "crews Vehicles as
/// though its power were 2 greater" is [`Rule::CrewBonus`], "saddles Mounts" so is
/// [`Rule::SaddleBonus`] (CR 702.171a). Another amount refuses by shape.
fn tap_power_bonus(v: &Value) -> Result<Rule, Refusal> {
    let two = kind(v.get("bonus").unwrap_or(&Value::Null)) == Some("Constant")
        && args(v.get("bonus").unwrap_or(&Value::Null)).int() == Some(2);
    let cost = v.get("cost").and_then(Value::str);
    match cost.filter(|_| two && v.obj().is_some_and(|p| p.len() == 2)) {
        Some("Crew") => Ok(Rule::CrewBonus(2)),
        Some("Saddle") => Ok(Rule::SaddleBonus(2)),
        _ => Err(shape("tap power bonus")),
    }
}

/// How many creatures a creature can block (CR 509.1a): the rule a `BlockCapacity` body `v`
/// lowers to. `Additional` of a constant is that many creatures more than one, `Unlimited` is
/// any number. A number that is counted ("for each Equipment attached to it") is read as blockers are declared.
fn block_capacity(v: &Value) -> Result<Rule, Refusal> {
    if v.str() == Some("Unlimited") {
        return Ok(Rule::BlockExtra(u8::MAX));
    }
    let refuse = || shape("block capacity");
    let [(k, n)] = v.obj().ok_or_else(refuse)? else {
        return Err(refuse());
    };
    if k != "Additional" {
        return Err(refuse());
    }
    if kind(n) != Some("Constant") {
        return super::filter::number(n)
            .map(Rule::BlockExtraEach)
            .map_err(|_| refuse());
    }
    match args(n).int().map(u8::try_from) {
        Some(Ok(n @ 1..=254)) => Ok(Rule::BlockExtra(n)),
        _ => Err(refuse()),
    }
}

/// The unique rule of planeswalkers that stay with loyalty 0 (CR 704.5i).
const ZERO_LOYALTY: &str = "SurvivesZeroLoyalty";

/// Whether the change `c` says that planeswalkers stay with loyalty 0: a rule asked of each as it would leave,
/// apart from what else a static gives them.
pub(super) fn keeps_at_zero_loyalty(c: &Value) -> bool {
    kind(c) == Some("Rule") && args(c).get("Unique").and_then(Value::str) == Some(ZERO_LOYALTY)
}

/// The rule of a change that one card alone has.
fn unique(v: &Value) -> Result<Rule, Refusal> {
    match v.str() {
        // CR 704.5i.
        Some(ZERO_LOYALTY) => Ok(Rule::KeepsAtZeroLoyalty),
        // CR 510.1a: read with its condition ([`super::statics::conditional`]).
        Some("AssignsAsThoughPowerPositive") => Ok(Rule::PositivePower),
        // CR 509.1b, 509.1c.
        Some("BlockedOnlyByAll") => Ok(Rule::BlockedOnlyByAll),
        Some("BlockedByExactlyOne") => Ok(Rule::MustBeBlockedByExactlyOne),
        _ => Err("RuleChange::Unique".into()),
    }
}

/// The rule of a change that is a name and nothing more.
fn named(v: &Value) -> Result<Rule, Refusal> {
    match v.str() {
        // CR 704.5j.
        Some("LegendRuleExempt") => Ok(Rule::NoLegendRule),
        // CR 514.2, 120.6.
        Some("DamageStaysMarked") => Ok(Rule::DamageStays),
        // CR 509.1a, 609.4.
        Some("BlockWhileTapped") => Ok(Rule::BlocksDespite(AsThough::Untapped)),
        _ => Err(shape("rule change")),
    }
}

/// The change a static's `Change` `c` of kind `Rule` lowers to, or `None` for any other kind (`super::statics`, `super::effects`).
pub fn change(c: &Value) -> Option<Result<Change, Refusal>> {
    if kind(c) != Some("Rule") {
        return None;
    }
    let r = match single(args(c)) {
        Some(("Prohibit", v)) => prohibit(v),
        Some(("CombatCost", v)) => combat_cost(v),
        Some(("RequireCombat", v)) => require_combat(v),
        // CR 701.15b: "is goaded" by the controller of the static or of the effect. Another goader refuses.
        Some(("GoadedBy", v))
            if kind(v) == Some("AbilityController") && v.obj().is_some_and(|p| p.len() == 1) =>
        {
            // Wrong lowering (scenario mutant, CR 701.15b): no matter who goaded it.
            let only_attack = crate::toggle::on("goaded-by-is-must-attack");
            Ok(if only_attack {
                Rule::MustAttack
            } else {
                Rule::Goad
            })
        }
        Some(("TapCostUsesToughness", v)) => match v.str() {
            Some("Crew") => Ok(Rule::CrewsByToughness),
            Some("Saddle") => Ok(Rule::SaddlesByToughness),
            Some("Station") => Ok(Rule::StationsByToughness),
            _ => Err("RuleChange::TapCostUsesToughness".into()),
        },
        Some(("BlocksDespite", v)) => blocks_despite(v, false),
        Some(("BlocksAsThoughHas", v)) => blocks_despite(v, true),
        Some(("BlocksOnlyIf", c)) => blocks_only_if(c),
        Some(("GoadedBy", _)) => Err("RuleChange::GoadedBy".into()),
        Some(("CombatGroup", v)) => combat_group(v),
        Some(("BlockCapacity", v)) => block_capacity(v),
        Some(("BlockedByDefender", v)) => blocked_by_defender(v),
        Some(("UntapStep", v)) => untap_step(v),
        Some(("AttackException", v)) => attack_exception(v),
        // CR 510.1c: the creature assigns combat damage by its toughness.
        Some(("CombatDamage", v)) if v.str() == Some("UseToughness") => Ok(Rule::ToughnessDamage),
        // CR 510.1a: the creature assigns none.
        Some(("CombatDamage", v)) if v.str() == Some("NoAssignment") => Ok(Rule::NoCombatDamage),
        // CR 510.1c, 609.4: the creature assigns combat damage as though it weren't blocked.
        Some(("CombatDamage", v)) if v.get("AsUnblocked").is_some() => {
            match v.get("AsUnblocked").and_then(|a| a.get("optional")) {
                Some(Value::Bool(may)) => Ok(Rule::AssignAsUnblocked { may: *may }),
                _ => Err(shape("combat damage as unblocked")),
            }
        }
        Some(("TapPowerBonus", v)) => tap_power_bonus(v),
        // CR 508.1c, 802.3a: "can't attack if defending player controls ...".
        Some(("CantAttackDefenderIf", c)) => {
            super::statics::defender_controls_one(c).map(Rule::CantAttackIf)
        }
        Some(("TargetableDespite", v)) => super::player_rule::despite(v),
        Some(("Unique", v)) => unique(v),
        Some((k, _)) => Err(format!("RuleChange::{k}")),
        None => named(args(c)),
    };
    Some(r.map(|r| Change::Rule(Box::new(r))))
}
