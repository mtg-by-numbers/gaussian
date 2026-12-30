//! `gx-front::lower::lanes::m1p_combat`: the M1P-10 lane's lowering.
//!
//! `Keyword { action: AdditionalPhase { phases: Combat }, actor:
//! One(AbilityController) }` (an additional combat phase after this phase)
//! lowers to [`Effect::AddCombat`] (CR 500.8, 506.1); with `phases: CombatAndMain`
//! ("after this main phase, an additional combat phase followed by an additional main phase") too.
//! The release writes this kind only for "there is an additional combat phase",
//! which adds it in any player's turn; `phases: Beginning` is a beginning phase added the same way
//! ([`Effect::AddPart`]). "You get" one (CR 500.10a), and a number of them, is the other
//! kind, `Operation::AddPhases` ([`added`]).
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
//! A batch whose `by` is set is `ability::event`'s; a count, another `per`, an
//! `including` or another defender set keeps today's refusal.

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::{filter, player_set};
use crate::lower::lanes::Answer;
use crate::lower::{Refusal, args, kind};
use gx_ir::ability::{TriggerEvent, WholeAttack};
use gx_ir::effect::{AddedPart, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Relation};

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    obj_ref: Some(obj_ref),
    effect: Some(effect),
    trigger_event: Some(trigger_event),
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
pub(crate) fn single_defender_batch(b: &Value) -> Option<bool> {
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
    // CR 508.3e: "a player attacks you" is any player's attack.
    let by_ok = by.is_null()
        || kind(by) == Some("All")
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
        || v.obj()
            .is_some_and(|kv| kv.iter().any(|(_, x)| names_attacker(x)))
}

/// Whole `by: null` `Attack` batch on `Any`, or uncounted single-defender batch on you.
fn trigger_event(v: &Value) -> Answer<TriggerEvent> {
    if let Some(p) = v.get("Pair") {
        return block_pair(p);
    }
    if let Some(w) = v.get("AttacksWith") {
        return Some(with_others(w));
    }
    if let Some(f) = v.get("AllAttack") {
        let test = WholeAttack::All;
        return Some(filter(f).map(|attackers| TriggerEvent::AttacksWhole { attackers, test }));
    }
    let b = v.get("Batch")?;
    let a = at(b, "event").get("Attack")?;
    if let Some(e) = exactly(b, a) {
        return Some(e);
    }
    if let Some(walkers) = single_defender_batch(b) {
        return Some(filter(at(a, "attackers")).map(|attackers| {
            TriggerEvent::Batch(Box::new(TriggerEvent::AttacksDefender {
                attackers,
                walkers,
            }))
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
    // "You attack a player", "an opponent attacks": whose creatures count (CR 508.3e); with
    // `All`, or nobody named, any player's do.
    let by = match at(a, "by") {
        by if by.is_null() || kind(by) == Some("All") => None,
        by => match player_set(by).ok()? {
            PlayerSet::One(PlayerRef::You) => Some(Relation::You),
            PlayerSet::Opponents(PlayerRef::You) => Some(Relation::Opponent),
            _ => return None,
        },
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
        if walkers {
            return None;
        }
        return Some(
            filter(at(a, "attackers")).map(|f| TriggerEvent::AttacksEnchantedPlayer {
                attackers: attack_of(f, by),
                min,
            }),
        );
    }
    let attackers = match filter(at(a, "attackers")) {
        Ok(f) => attack_of(f, by),
        Err(e) => return Some(Err(e)),
    };
    // "One of your opponents" says nothing more only when the attackers are
    // yours: another player's creatures may attack you, which is no trigger.
    let opponents = set == PlayerSet::Opponents(PlayerRef::You);
    // CR 508.3a: "attacks you with two or more creatures"; one or more is `AttacksDefender`.
    let you = set == PlayerSet::One(PlayerRef::You) && min >= 2;
    if !(set == PlayerSet::All || opponents || you) {
        return None;
    }
    Some(Ok(if walkers || you || (opponents && !yours(&attackers)) {
        TriggerEvent::AttacksEachDefender {
            attackers,
            min,
            players: set,
            walkers,
        }
    } else {
        TriggerEvent::AttacksPlayer { attackers, min }
    }))
}

/// The attackers `f`, of the player `by` when the event names one (CR 508.1a, 508.3e).
fn attack_of(f: Filter, by: Option<Relation>) -> Filter {
    match by {
        Some(Relation::You) if yours(&f) => f,
        Some(r) => Filter::AllOf(vec![f, Filter::Controller(r)]),
        None => f,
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
        kv.iter()
            .any(|(k, x)| !matches!(k.as_str(), "attackers" | "by" | "defenders") && !x.is_null())
    })
}

/// Whether `b` is the per-player attack batch [`attacks_player`] lowers.
pub(crate) fn per_player(b: &Value) -> bool {
    let Some(a) = at(b, "event").get("Attack") else {
        return false;
    };
    batch_min(at(b, "count")).is_some_and(|min| attacks_player(b, a, min).is_some())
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

/// "Whenever this and another creature attack" (CR 508.3a): the source's own attack with at least so many
/// others beside it, whomever each attacks. The declaration is one player's, who controls the source.
fn with_others(w: &Value) -> Result<TriggerEvent, Refusal> {
    super::super::statics::check_keys(w, &["by", "count", "object", "others"])
        .map_err(|_| "shape:attacks with others")?;
    // "Attack different players" is no test this event makes.
    if matches!(at(w, "different_defenders"), Value::Bool(true)) {
        return Err("shape:attacks different defenders".into());
    }
    let by = at(w, "by");
    let you = by.is_null() || player_set(by)? == PlayerSet::One(PlayerRef::You);
    let source = crate::lower::filter::obj_ref(at(w, "object")) == Ok(ObjRef::Source);
    let min = batch_min(at(w, "count")).filter(|_| you && source);
    let min = min.ok_or("shape:attacks with others")?;
    Ok(others_attack(filter(at(w, "others"))?, min))
}

/// The source attacks, and at least `min` others that pass `others` do.
fn others_attack(others: Filter, min: u8) -> TriggerEvent {
    let source = Filter::SameObject(ObjRef::Source);
    // Wrong lowering (CR 508.3a): the source is one of the others.
    let attackers = if crate::toggle::on("attacks-with-itself") {
        others
    } else {
        Filter::AllOf(vec![Filter::Not(Box::new(source.clone())), others])
    };
    TriggerEvent::AttacksTogether {
        this: source,
        attackers,
        min,
    }
}

/// "Whenever you attack with exactly N creatures" (CR 508.3a, 603.2c); `None` for any other count.
fn exactly(b: &Value, a: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    let [cmp, n] = at(b, "count").arr()? else {
        return None;
    };
    let n = (args(n).int().filter(|_| kind(n) == Some("Constant")))?;
    let n = u8::try_from(n).ok().filter(|&n| n >= 1)?;
    (cmp.str() == Some("Equal")
        && at(b, "per").str() == Some("Whole")
        && at(b, "including").is_null()
        && at(a, "defenders").str() == Some("Any")
        && plain_attack(a)
        && player_set(at(a, "by")) == Ok(PlayerSet::One(PlayerRef::You)))
    .then_some(())?;
    Some(filter(at(a, "attackers")).map(|f| TriggerEvent::AttacksWhole {
        attackers: attack_of(f, Some(Relation::You)),
        test: WholeAttack::Exactly(n),
    }))
}

/// The batch "`including`" the source (CR 508.3a, 603.2c): a set that takes the
/// source by its own member, so the count holds it once, and a least number of
/// declared attackers from that set. Any other set, or another object included,
/// is not this.
fn this_and_others_attack(b: &Value, a: &Value, min: u8) -> Option<Result<TriggerEvent, Refusal>> {
    // CR 301.5, 303.4: "this creature", or the creature this is attached to.
    let this = match crate::lower::filter::obj_ref(at(b, "including")) {
        Ok(o @ (ObjRef::Source | ObjRef::AttachedToSource)) => o,
        _ => return None,
    };
    let set = at(a, "attackers");
    let holds = kind(set) == Some("AnyOf")
        && args(set).arr().is_some_and(|xs| {
            xs.iter()
                .any(|x| kind(x) == Some("SameObject") && args(x) == at(b, "including"))
        });
    if !plain_attack(a) {
        return None;
    }
    // CR 508.3a: "this creature and at least two Zombies", whatever this creature is itself.
    if !holds && this == ObjRef::Source && !at(b, "count").is_null() {
        return Some(filter(set).map(|f| others_attack(f, min)));
    }
    if !holds || min < 2 {
        return None;
    }
    Some(filter(set).map(|attackers| TriggerEvent::AttacksTogether {
        this: Filter::SameObject(this),
        attackers: any_creature(attackers),
        min,
    }))
}

/// The set `f` of attackers, any creature when one of its kinds is that: only creatures attack
/// (CR 508.1a), so the creature named beside it is one of them.
fn any_creature(f: Filter) -> Filter {
    let creature = Filter::Type(gx_ir::filter::CardType::Creature);
    match f {
        Filter::AnyOf(v) if v.contains(&creature) => creature,
        f => f,
    }
}

/// "After this phase, there is an additional combat phase" (CR 500.8): the
/// combat phase of `Keyword(AdditionalPhase)` by the ability's controller, alone or with a main
/// phase after it, or a beginning phase; and [`added`]. `None` for every other operation.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k == "AddPhases" {
        return added(a);
    }
    let phases = a.get("action")?.get("AdditionalPhase")?.get("phases")?;
    let add = match phases.str() {
        _ if k != "Keyword" => return None,
        Some("Combat") => Effect::AddCombat { then_main: false },
        Some("CombatAndMain") => Effect::AddCombat { then_main: true },
        // No "you get": it is added to whoever's turn it is.
        Some("Beginning") => Effect::AddPart {
            what: AddedPart::Beginning,
            after_step: false,
            whose: PlayerRef::ActivePlayer,
        },
        _ => return None,
    };
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Some(Err("shape:additional phase actor".into()));
    }
    Some(Ok(add))
}

/// `AddPhases`: a player gets a number of upkeep steps or combat phases after the phase or step the
/// turn is in (CR 500.8 to 500.10a). "After this main phase" adds nothing in another phase. A place
/// that is not where the turn is, and something done as the added part begins, refuse by the
/// operation's name.
fn added(a: &Value) -> Answer<Effect> {
    let (main, after_step) = match at(a, "anchor").str()? {
        "AfterCurrentPhase" => (false, false),
        "AfterCurrentMainPhase" => (true, false),
        "AfterCurrentStep" => (false, true),
        _ => return None,
    };
    let what = match at(a, "phases").str()? {
        "Upkeep" => AddedPart::Upkeep,
        "Combat" => AddedPart::Combat,
        "End" => AddedPart::End,
        _ => return None,
    };
    let who = Some(at(a, "actor")).filter(|w| kind(w) == Some("One"))?;
    if !matches!(at(a, "at_start"), Value::Null) {
        return None;
    }
    Some(added_part(at(a, "count"), args(who), (what, after_step, main)))
}

fn added_part(
    n: &Value,
    who: &Value,
    (what, after_step, main): (AddedPart, bool, bool),
) -> Result<Effect, crate::lower::Refusal> {
    let whose = crate::lower::filter::player_ref(who)?;
    let one = Effect::AddPart {
        what,
        after_step,
        whose,
    };
    let all = match crate::lower::filter::number(n)? {
        gx_ir::value::Value::Fixed(1) => one,
        n => Effect::Repeat(n, vec![one]),
    };
    Ok(if main {
        Effect::If {
            cond: gx_ir::flow::Cond::During(
                gx_ir::casting::Period::Main,
                gx_ir::casting::Turns::Any,
            ),
            then: vec![all],
            otherwise: Vec::new(),
        }
    } else {
        all
    })
}
