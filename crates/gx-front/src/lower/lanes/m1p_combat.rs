//! `gx-front::lower::lanes::m1p_combat`: the M1P-10 lane's lowering. Seam stub
//! (M1P-0a): the lane fills [`KINDS`] and [`HOOKS`] here and keeps its
//! lowering in this one file (a new `src` file needs a row in the shared
//! `cache::LOWER_SOURCES`); no shared lowering file changes.
//!
//! `Keyword { action: AdditionalPhase { phases: Combat }, actor:
//! One(AbilityController) }` (an additional combat phase after this phase)
//! lowers to [`Effect::AddCombatAfterThis`] (CR 500.8, 506.1).
//! Any other actor refuses `shape:additional phase actor`; any other phase
//! list keeps its `AddedPhases::<name>` refusal.
//!
//! A trigger on one or more creatures of yours attacking (CR 508.3d, 603.2c:
//! one batch for the declaration) is the release's `Batch { count: null,
//! event: Attack { attackers, by: null, defenders: Any }, per: Whole,
//! including: null }`; it lowers to [`TriggerEvent::AttacksWith`] by any
//! player with the attackers' own filter and a minimum of one, so it fires
//! once when the first passing attacker is declared, never once per creature.
//! The same trigger on attacking a player is the same
//! batch with `per: Defender` and `defenders: Players(All | OpponentsOf(you))`
//! (CR 508.3b, 603.2c); it lowers to [`TriggerEvent::AttacksPlayer`] with the
//! count as `min`, once for each player attacked ([`TriggerEvent::AttacksEachDefender`]
//! when opponents' attackers are not all yours, or planeswalkers are defenders
//! too: grouped by the player who defends them). A set `by` other than "you"
//! or an `including` keeps the `BatchPer::Defender` refusal.
//! A batch whose `by` is set is `m1_z14`'s; a count, another `per`, an
//! `including` or another defender set keeps today's refusal.

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::{filter, player_set};
use crate::lower::lanes::Answer;
use crate::lower::{Refusal, args, kind};
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Relation};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "KeywordAction::AdditionalPhase",
    "KeywordAction::BecomeBlocked",
    "ObjectRef::BlockPair",
    "BlockRole::Attacker",
    "BlockRole::Blocker",
    "BlockRole::Other",
    "AddedPhases::Combat",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    obj_ref: Some(obj_ref),
    effect: Some(effect),
    trigger_event: Some(trigger_event),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn batch_min(count: &Value) -> Option<u8> {
    if count.is_null() {
        return Some(1);
    }
    match count.arr()? {
        [cmp, n] if cmp.str() == Some("GreaterOrEqual") && kind(n) == Some("Constant") => {
            u8::try_from(args(n).int()?).ok().filter(|&n| n >= 1)
        }
        _ => None,
    }
}

/// Uncounted `Batch { per: "Defender" }` attacking you [or a planeswalker you control] (CR 508.3b).
pub(super) fn single_defender_batch(b: &Value) -> Option<bool> {
    if at(b, "per").str() != Some("Defender")
        || !at(b, "count").is_null()
        || !at(b, "including").is_null()
    {
        return None;
    }
    let a = at(b, "event").get("Attack")?;
    let by = at(a, "by");
    let extra = a.obj().is_some_and(|kv| {
        kv.iter()
            .any(|(k, x)| !matches!(k.as_str(), "attackers" | "by" | "defenders") && !x.is_null())
    });
    let by_ok = by.is_null()
        || (matches!(kind(by), Some("OpponentsOf" | "OthersThan"))
            && kind(args(by)) == Some("AbilityController"));
    if extra || !by_ok {
        return None;
    }
    match at(a, "defenders").obj()? {
        [(k, set)] if matches!(k.as_str(), "Players" | "PlayersAndPlaneswalkers") => {
            (player_set(set).ok() == Some(PlayerSet::One(PlayerRef::You)))
                .then_some(k == "PlayersAndPlaneswalkers")
        }
        _ => None,
    }
}

/// A block pair (CR 509.3a, 509.3d): "blocks a creature" and "becomes blocked
/// by a creature"; the other half must be any creature, else it refuses.
fn block_pair(p: &Value) -> Answer<TriggerEvent> {
    let ev = at(p, "event").str()?;
    if !matches!(ev, "Blocks" | "BecomesBlockedBy" | "Exploits") {
        return None;
    }
    let creature = Filter::Type(gx_ir::filter::CardType::Creature);
    Some(filter(at(p, "others")).and_then(|others| {
        let plain = others == Filter::Any || others == creature;
        let reads = quality(&others) || ev == "Exploits" && sacrificed(&others);
        if !plain && !reads {
            return Err("shape:block pair other".into());
        }
        let objects = filter(at(p, "objects"))?;
        // CR 509.3b: "blocks a creature" is once for each creature blocked, unlike "blocks".
        let inner = match ev {
            "Blocks" if plain => TriggerEvent::BlocksAttacker(objects),
            "Blocks" => TriggerEvent::Blocks(objects),
            // CR 702.110b: the creature with exploit, and the one sacrificed.
            "Exploits" => TriggerEvent::Exploits(objects),
            _ => TriggerEvent::BecomesBlockedBy(objects),
        };
        // CR 509.3a, 509.3d: "a white creature", the other creature's test.
        Ok(if plain {
            inner
        } else {
            TriggerEvent::PairOther(Box::new(inner), others)
        })
    }))
}

/// Whether `f` is a quality of the exploited creature (CR 702.110b): those of [`quality`], and
/// whether it was a token (CR 608.2h: read as it last was).
fn sacrificed(f: &Filter) -> bool {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().all(sacrificed),
        Filter::Not(x) => sacrificed(x),
        Filter::Token => true,
        _ => quality(f),
    }
}

/// Whether `f` is a quality of one creature read from its own characteristics
/// (type, colour, keyword, a power or toughness against a number, whether it
/// is equipped), the filter of a block pair's other creature (CR 509.3a):
/// nothing that names an object of the event, a target or a choice.
fn quality(f: &Filter) -> bool {
    use gx_ir::value::Value as N;
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().all(quality),
        Filter::Not(x) => quality(x),
        Filter::Type(_)
        | Filter::Subtype(_)
        | Filter::Supertype(_)
        | Filter::Colour(_)
        | Filter::Colourless
        | Filter::Multicoloured
        | Filter::Keyword(_)
        | Filter::Equipped => true,
        Filter::Compare(_, _, N::Fixed(_)) => true,
        _ => false,
    }
}

/// "That creature" of a block pair's body (CR 509.3a, 509.3d, 603.2): the
/// pair's blocker, attacker or the other one of the two. The trigger's
/// subject is the creature the body names but the row's own is not, so the
/// row's own is the source (a creature the filter names more widely refuses).
fn obj_ref(v: &Value) -> Answer<ObjRef> {
    if kind(v) != Some("BlockPair") {
        return None;
    }
    let (blocks, own) = crate::lower::evsubj::pair()?;
    let is_own = match args(v).str()? {
        "Blocker" => blocks,
        "Attacker" => !blocks,
        "Other" => false,
        _ => return None,
    };
    Some(match (is_own, own) {
        (false, _) => Ok(ObjRef::EventSubject),
        (true, true) => Ok(ObjRef::Source),
        (true, false) => Err("shape:block pair role".into()),
    })
}

/// The `Blocks` event of `ev` read as the attacker's: a body that names the
/// attacker blocked ("that creature") needs the row whose subject it is (CR
/// 509.3a, 603.2); any other event, or a body that does not, is unchanged.
pub(crate) fn pair_subject(ev: TriggerEvent, body: Option<&Value>) -> TriggerEvent {
    match ev {
        TriggerEvent::Blocks(o) if body.is_some_and(names_attacker) => {
            TriggerEvent::BlocksAttacker(o)
        }
        TriggerEvent::PairOther(inner, other) => {
            TriggerEvent::PairOther(Box::new(pair_subject(*inner, body)), other)
        }
        _ => ev,
    }
}

/// Whether `v` names a block pair's attacker, or its other creature.
fn names_attacker(v: &Value) -> bool {
    if kind(v) == Some("BlockPair") {
        return matches!(args(v).str(), Some("Attacker" | "Other"));
    }
    v.arr().is_some_and(|xs| xs.iter().any(names_attacker))
        || v.obj().is_some_and(|kv| kv.iter().any(|(_, x)| names_attacker(x)))
}

/// Whole `by: null` `Attack` batch on `Any`, or uncounted single-defender batch on you.
fn trigger_event(v: &Value) -> Answer<TriggerEvent> {
    if let Some(p) = v.get("Pair") {
        return block_pair(p);
    }
    let b = v.get("Batch")?;
    let a = at(b, "event").get("Attack")?;
    if let Some(walkers) = single_defender_batch(b) {
        return Some(filter(at(a, "attackers")).map(|attackers| {
            TriggerEvent::Batch(Box::new(TriggerEvent::AttacksDefender { attackers, walkers }))
        }));
    }
    let min = batch_min(at(b, "count"))?;
    if let Some(r) = attacks_player(b, a, min) {
        return Some(r);
    }
    if !at(a, "by").is_null()
        || at(b, "per").str() != Some("Whole")
        || at(a, "defenders").str() != Some("Any")
    {
        return None;
    }
    if !at(b, "including").is_null() {
        return this_and_others_attack(b, a, min);
    }
    Some(one_or_more_attack(a, min))
}

/// "Whenever one or more [attackers] attack a player" (CR 508.3b, 603.2c): the
/// release's `Batch { per: Defender, event: Attack { by: null, defenders:
/// Players(All | OpponentsOf(you)) } }`, once for each player attacked; with
/// `PlayersAndPlaneswalkers` a planeswalker's controller is attacked too. A set
/// `by` other than the controller or an `including` is not this.
fn attacks_player(b: &Value, a: &Value, min: u8) -> Option<Result<TriggerEvent, Refusal>> {
    if at(b, "per").str() != Some("Defender") || !at(b, "including").is_null() || !plain_attack(a) {
        return None;
    }
    // "You attack a player": the attackers are the controller's (CR 508.3e).
    let mine = match at(a, "by") {
        by if by.is_null() => false,
        // "A creature attacks enchanted player": any player's creatures.
        by if kind(by) == Some("All") && enchanted_defender(a) => false,
        by if kind(by) == Some("One") && kind(args(by)) == Some("AbilityController") => true,
        _ => return None,
    };
    let [(k, set)] = at(a, "defenders").obj()? else {
        return None;
    };
    if !matches!(k.as_str(), "Players" | "PlayersAndPlaneswalkers") {
        return None;
    }
    let walkers = k == "PlayersAndPlaneswalkers";
    let set = player_set(set).ok()?;
    // CR 508.3b, 303.4, 701.3a: "whenever enchanted player is attacked".
    if set == PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source)) {
        if walkers || mine {
            return None;
        }
        return Some(filter(at(a, "attackers")).map(|attackers| {
            TriggerEvent::AttacksEnchantedPlayer { attackers, min }
        }));
    }
    let mut attackers = match filter(at(a, "attackers")) {
        Ok(f) => f,
        Err(e) => return Some(Err(e)),
    };
    if mine && !yours(&attackers) {
        attackers = Filter::AllOf(vec![attackers, Filter::Controller(Relation::You)]);
    }
    // "One of your opponents" says nothing more only when the attackers are
    // yours: another player's creatures may attack you, which is no trigger.
    let opponents = match set {
        PlayerSet::All => false,
        PlayerSet::Opponents(PlayerRef::You) => true,
        _ => return None,
    };
    Some(Ok(if walkers || (opponents && !yours(&attackers)) {
        TriggerEvent::AttacksEachDefender { attackers, min, opponents, walkers }
    } else {
        TriggerEvent::AttacksPlayer { attackers, min }
    }))
}

/// Whether the attack `a` names the player its source is enchanting as its
/// one defender (`Players(One(EnchantedBy(Source)))`).
fn enchanted_defender(a: &Value) -> bool {
    match at(a, "defenders").obj() {
        Some([(k, set)]) if k == "Players" => {
            player_set(set).ok() == Some(PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source)))
        }
        _ => false,
    }
}

/// Whether `f` takes only creatures the ability's controller controls.
fn yours(f: &Filter) -> bool {
    match f {
        Filter::Controller(r) => *r == Relation::You,
        Filter::AllOf(xs) => xs.iter().any(yours),
        _ => false,
    }
}

/// An `Attack` with no member besides the three it names.
fn plain_attack(a: &Value) -> bool {
    !a.obj().is_some_and(|kv| {
            kv.iter().any(|(k, x)| {
                !matches!(k.as_str(), "attackers" | "by" | "defenders") && !x.is_null()
            })
        })
}

/// Whether `b` is the per-player attack batch [`attacks_player`] lowers.
pub(super) fn per_player(b: &Value) -> bool {
    let Some(a) = at(b, "event").get("Attack") else {
        return false;
    };
    batch_min(at(b, "count")).is_some_and(|min| attacks_player(b, a, min).is_some())
}

fn scan_defender_batches(v: &Value, total: &mut usize, ok: &mut usize) {
    if let Value::Obj(kv) = v {
        if let Some(b) = v.get("Batch") && at(b, "per").str() == Some("Defender") {
            *total += 1;
            *ok += usize::from(single_defender_batch(b).is_some() || per_player(b));
        }
        kv.iter().for_each(|(_, x)| scan_defender_batches(x, total, ok));
    } else if let Value::Arr(xs) = v {
        xs.iter().for_each(|x| scan_defender_batches(x, total, ok));
    }
}

fn exempt(a: &Value, k: &str) -> bool {
    let (mut total, mut ok) = (0, 0);
    if k == "BatchPer::Defender" {
        scan_defender_batches(a, &mut total, &mut ok);
    }
    total > 0 && total == ok
}

/// "Whenever one or more [attackers] attack" (CR 508.3d, 603.2c): the
/// declaration in which at least `min` creatures passing `attackers` attack.
fn one_or_more_attack(a: &Value, min: u8) -> Result<TriggerEvent, Refusal> {
    // Scoped wrong lowering (CR 508.3d): one trigger per attacking creature.
    if min == 1 && crate::toggle::on("attack-batch-per-attacker") {
        return Ok(TriggerEvent::Attacks(filter(at(a, "attackers"))?));
    }
    Ok(TriggerEvent::AttacksWith {
        players: PlayerSet::All,
        attackers: filter(at(a, "attackers"))?,
        min,
    })
}

/// The batch "`including`" the source (CR 508.3a, 603.2c): a set that takes the
/// source by its own member, so the count holds it once, and a least number of
/// declared attackers from that set. Any other set, or another object included,
/// is not this.
fn this_and_others_attack(b: &Value, a: &Value, min: u8) -> Option<Result<TriggerEvent, Refusal>> {
    let source = |v: &Value| kind(v) == Some("Source");
    let set = at(a, "attackers");
    let holds = kind(set) == Some("AnyOf")
        && args(set).arr().is_some_and(|xs| {
            xs.iter()
                .any(|x| kind(x) == Some("SameObject") && source(args(x)))
        });
    if !source(at(b, "including")) || !holds || min < 2 || !plain_attack(a) {
        return None;
    }
    Some(filter(set).map(|attackers| TriggerEvent::AttacksTogether { attackers, min }))
}

/// "After this phase, there is an additional combat phase" (CR 500.8): the
/// combat phase of `Keyword(AdditionalPhase)` by the ability's controller;
/// `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if let Some(x) = a.get("action").and_then(|x| x.get("BecomeBlocked")).filter(|_| k == "Keyword") {
        return Some(become_blocked(x));
    }
    let phases = a.get("action")?.get("AdditionalPhase")?.get("phases")?;
    if k != "Keyword" || phases.str() != Some("Combat") {
        return None;
    }
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Some(Err("shape:additional phase actor".into()));
    }
    Some(Ok(Effect::AddCombatAfterThis))
}

/// "Target unblocked attacking creature becomes blocked" (CR 509.1h, 509.3c):
/// `Keyword(BecomeBlocked { object: Target(i) })` lowers to
/// [`Effect::BecomeBlocked`]; any other object refuses.
fn become_blocked(x: &Value) -> Result<Effect, Refusal> {
    let object = x.get("object").unwrap_or(&Value::Null);
    match crate::lower::filter::obj_ref(object) {
        Ok(o @ ObjRef::Target(_)) => Ok(Effect::BecomeBlocked(o)),
        _ => Err("shape:become blocked object".into()),
    }
}
