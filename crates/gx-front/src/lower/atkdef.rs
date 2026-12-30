//! `gx-front::lower::atkdef`: the attack-event lowering family: a creature
//! attacks a defending player or a planeswalker (CR 508.3a, 603.2).
//!
//! A trigger on a creature attacking you, or you or a planeswalker you
//! control, lowers to [`TriggerEvent::AttacksDefender`]; one attacking an
//! opponent, or a player when only you control it, to the plain
//! [`TriggerEvent::Attacks`] of a creature that attacks one; one attacking a player alone, to
//! [`TriggerEvent::AttacksAlone`]. They read the
//! `Attack` event spec's `attackers` filter, `by` null (no test on the
//! attacking player) and `defenders` the ability's own controller, alone or
//! with the planeswalkers that player controls. Every other shape refuses:
//! another `by` (`shape:attack by`), another defender set
//! (`shape:attack defenders`) and an unread key (`shape:attack key`).
//!
//! The body of such a trigger is lowered through [`super::evsubj`], so that
//! "its controller" — `PlayerRef::ControllerOf(EventSubject)`, of the one
//! attacking creature the event names — lowers to
//! `PlayerRef::ControllerOf(ObjRef::EventSubject)` and resolves the creature's
//! controller at resolution time, or its last-known controller if it departed
//! (CR 508.3a, 608.2h).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{filter, player_set};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use core::cell::Cell;
use gx_ir::ability::{Alone, TriggerEvent};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Relation};
use gx_ir::flow::Cond;

/// The keys an `Attack` event reads; any other non-inert key refuses
/// (`shape:attack key`).
const KEYS: [&str; 3] = ["attackers", "by", "defenders"];

/// [`IN_BODY`]: no batched attack trigger.
const NONE: u8 = 0;
/// [`IN_BODY`]: a batched attack-defender trigger.
const DEFENDER: u8 = 1;
/// [`IN_BODY`]: a batch of attackers no creature blocks (CR 509.1h, 603.2c).
const UNBLOCKED: u8 = 2;
/// [`IN_BODY`]: a trigger on what its controller does in an opponent's turn ([`in_opponents_turn`]).
const THEIR_TURN: u8 = 3;

std::thread_local! {
    /// Whether the ability being lowered is a batched attack-defender trigger
    /// (CR 508.3a, 603.2c): read only by `ControllerOf(EventSubject)`.
    static IN_BODY: Cell<u8> = const { Cell::new(NONE) };
    /// Whether the next body is one of [`THEIR_TURN`].
    static THEIRS: Cell<bool> = const { Cell::new(false) };
}

/// Restores the previous [`IN_BODY`] flag when dropped, so an early `?` return
/// cannot leave it set for the next ability.
struct InBodyGuard(u8);

impl Drop for InBodyGuard {
    fn drop(&mut self) {
        IN_BODY.with(|c| c.set(self.0));
    }
}

/// Runs `f`, the lowering of a batched attack-defender trigger's body, with
/// `ControllerOf(EventSubject)` lowered as [`PlayerRef::ActivePlayer`]
/// ([`reads_event_subject`]). Single-creature `AttacksDefender` triggers go
/// through [`super::evsubj`] instead so controller is read at resolution time
/// (CR 608.2h).
pub fn body<T>(event: &TriggerEvent, f: impl FnOnce() -> T) -> T {
    let on = match event {
        TriggerEvent::Batch(inner) => match **inner {
            TriggerEvent::AttacksDefender { .. } => DEFENDER,
            TriggerEvent::AttacksUnblocked(_) => UNBLOCKED,
            _ => NONE,
        },
        // The wrong lowering of `unblocked` keeps the body of the batch.
        TriggerEvent::AttacksUnblocked(_) if crate::toggle::on("unblocked-batch-per-attacker") => {
            UNBLOCKED
        }
        _ if THEIRS.take() => THEIR_TURN,
        _ => NONE,
    };
    let _guard = InBodyGuard(IN_BODY.with(|c| c.replace(on)));
    f()
}

/// Whether the body being lowered is a batched attack-defender trigger's, so
/// `ControllerOf(EventSubject)` is the attacking player
/// ([`PlayerRef::ActivePlayer`]).
pub fn reads_event_subject() -> bool {
    matches!(IN_BODY.with(Cell::get), DEFENDER | UNBLOCKED)
}

/// Runs `f`, which lowers the body of a trigger on the event `ev`. Where the event is your own
/// first cast in the turn of an opponent, the only player beside you is the one whose turn it is, so "that player" is
/// the active player (CR 102.1, 608.2c), though the release writes the word for the player of the event, who is you.
pub fn in_opponents_turn<T>(ev: &Value, f: impl FnOnce() -> T) -> T {
    let theirs = ev.get("Filtered").is_some_and(|x| {
        super::period::of_opponents(field(x, "condition")) && by_you(field(x, "event"))
    });
    // Wrong lowering (scenario mutant): that player is you.
    THEIRS.set(theirs && !crate::toggle::on("their-turn-names-you"));
    let out = f();
    THEIRS.set(false);
    out
}

/// Whether the event `ev`, or the one it counts, is something the ability's controller does.
fn by_you(ev: &Value) -> bool {
    let Some([(k, x)]) = ev.obj() else {
        return false;
    };
    let who = field(x, "players");
    k == "NthEachTurn" && by_you(field(x, "event"))
        || kind(who) == Some("One") && kind(args(who)) == Some("AbilityController")
}

/// Whether "that player" is the one whose turn it is ([`in_opponents_turn`]).
pub fn reads_turn_player() -> bool {
    IN_BODY.with(Cell::get) == THEIR_TURN
}

/// Whether the body being lowered is a batch of unblocked attackers' (CR 509.1h,
/// 603.2c): the batch names no player, so "that player", the attackers' one
/// controller, is the active player (CR 508.1).
pub fn reads_attacking_player() -> bool {
    IN_BODY.with(Cell::get) == UNBLOCKED
}
/// The event an `EventSpec` `v` of kind `Attack` lowers to, or `None` for
/// today's `EventSpec::Attack` refusal (`super::ability::trigger_event`).
pub fn event(v: &Value) -> Option<Result<TriggerEvent, Refusal>> {
    if let Some(a) = v.get("AttackUnblocked") {
        return Some(unblocked(a));
    }
    Some(attack(v.get("Attack")?))
}

/// A batch of creatures that attack the controller and are left unblocked (CR
/// 508.1b, 509.1h, 603.2c): one trigger for the declaration of blockers when at
/// least one attacker of `defenders` is left unblocked. A count above one, a planeswalker
/// defender set or a defender other than the controller refuses.
fn unblocked(a: &Value) -> Result<TriggerEvent, Refusal> {
    for (k, x) in a.obj().unwrap_or(&[]) {
        if !["attackers", "count", "defenders"].contains(&k.as_str())
            && !super::statics::is_inert(x)
        {
            return Err(shape("attack unblocked key"));
        }
    }
    let one = match field(a, "count").arr() {
        Some([cmp, n]) => {
            cmp.str() == Some("GreaterOrEqual")
                && kind(n) == Some("Constant")
                && args(n).int() == Some(1)
        }
        _ => false,
    };
    if !one {
        return Err(shape("attack unblocked count"));
    }
    let Some([(k, set)]) = field(a, "defenders").obj() else {
        return Err(shape("attack unblocked defenders"));
    };
    if k != "Players" || player_set(set)? != PlayerSet::One(PlayerRef::You) {
        return Err(shape("attack unblocked defenders"));
    }
    // CR 508.1b: a creature attacks one player, so attacking you is that seat.
    let attacking = if crate::toggle::on("unblocked-batch-any-defender") {
        Filter::Any
    } else {
        Filter::AttackingPlayer(Relation::You)
    };
    let each = TriggerEvent::AttacksUnblocked(Filter::AllOf(vec![
        filter(field(a, "attackers"))?,
        attacking,
    ]));
    // Wrong lowering (scenario mutant): one trigger for each unblocked attacker.
    Ok(if crate::toggle::on("unblocked-batch-per-attacker") {
        each
    } else {
        TriggerEvent::Batch(Box::new(each))
    })
}

/// The source's own attack at "a player with the most life" (CR 702.105a,
/// 508.1): `Attacks(this)`; the caller adds dethrone's leading test of the
/// defender when the attack is declared (`flow::Cond::DefenderHasMostLife`).
/// `None` for any other event, including that player set around any other
/// attackers or a test on the attacking player.
pub fn most_life(v: &Value) -> Option<TriggerEvent> {
    let a = v.get("Attack")?;
    let ok = super::null(a.get("by"))
        && matches!(field(a, "defenders").obj(), Some([(k, s)]) if k == "Players" && super::mostlife::is_most_life(s))
        && filter(field(a, "attackers")).ok()?
            == gx_ir::filter::Filter::SameObject(gx_ir::filter::ObjRef::Source);
    ok.then_some(TriggerEvent::Attacks(gx_ir::filter::Filter::SameObject(
        gx_ir::filter::ObjRef::Source,
    )))
}

/// The source's own attack at a player matching a count condition (CR 508.3a,
/// 508.1b, 506.2, 603.2): `Attacks(this)` with [`Cond::DefenderCount`] tested
/// when the attack is declared. `None` for any other attackers, a non-null
/// `by`, a planeswalker defender set, or an unread key.
pub fn defender_count(v: &Value) -> Option<(TriggerEvent, Cond)> {
    let a = v.get("Attack")?;
    if a.obj()
        .unwrap_or(&[])
        .iter()
        .any(|(k, x)| !KEYS.contains(&k.as_str()) && !super::statics::is_inert(x))
    {
        return None;
    }
    if !super::null(a.get("by")) {
        return None;
    }
    let Some([(k, s)]) = field(a, "defenders").obj() else {
        return None;
    };
    if k != "Players" || kind(s) != Some("Matching") {
        return None;
    }
    let src = gx_ir::filter::Filter::SameObject(gx_ir::filter::ObjRef::Source);
    if filter(field(a, "attackers")).ok()? != src {
        return None;
    }
    let sa = args(s);
    let (f, op, n) =
        super::players::who::bound_player_count(field(sa, "binding"), field(sa, "condition"))
            .ok()??;
    Some((TriggerEvent::Attacks(src), Cond::DefenderCount(f, op, n)))
}

/// An attack event of the source at a player satisfying a declaration-time
/// condition: [`most_life`] or [`defender_count`].
pub fn defender_cond(v: &Value) -> Option<(TriggerEvent, Cond)> {
    most_life(v)
        .map(|e| (e, Cond::DefenderHasMostLife))
        .or_else(|| defender_count(v))
}

/// One `Attack` event (CR 508.3a): `attackers`, `by: null` and defenders
/// "you" or "you or a planeswalker you control".
fn attack(a: &Value) -> Result<TriggerEvent, Refusal> {
    for (k, x) in a.obj().unwrap_or(&[]) {
        if !KEYS.contains(&k.as_str()) && !super::statics::is_inert(x) {
            return Err(shape("attack key"));
        }
    }
    // CR 508.3a, 303.4, 701.3a: "a creature attacks enchanted player", any
    // player's creature at the player the source Aura is attached to.
    if let Some([(k, set)]) = field(a, "defenders").obj()
        && k == "Players"
        && player_set(set)
            .is_ok_and(|p| p == PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source)))
    {
        if !(super::null(a.get("by")) || kind(field(a, "by")) == Some("All")) {
            return Err(shape("attack by"));
        }
        return Ok(TriggerEvent::AttacksEnchanted {
            attackers: filter(field(a, "attackers"))?,
        });
    }
    // CR 508.3c: "you attack with [a creature]" is that creature of yours attacking.
    if !super::null(a.get("by")) {
        return attacks_with_a(a);
    }
    // CR 508.1b, 603.2: "attacks a player alone", any player.
    if let Some([(k, set)]) = field(a, "defenders").obj()
        && k == "PlayersAttackedAlone"
    {
        if player_set(set)? != PlayerSet::All {
            return Err(shape("attack defenders"));
        }
        let attacker = filter(field(a, "attackers"))?;
        return Ok(TriggerEvent::AttacksAlone(attacker, Alone::Player));
    }
    // CR 508.3a, 603.2d: "a creature attacking", whomever it attacks.
    if field(a, "defenders").str() == Some("Any") {
        return Ok(TriggerEvent::Attacks(filter(field(a, "attackers"))?));
    }
    let walkers = match field(a, "defenders").obj() {
        Some([(k, set)]) if k == "Players" || k == "PlayersAndPlaneswalkers" => {
            let walkers = k == "PlayersAndPlaneswalkers";
            match player_set(set)? {
                PlayerSet::One(PlayerRef::You) => walkers,
                p => return attacks_other(filter(field(a, "attackers"))?, p, walkers),
            }
        }
        _ => return Err(shape("attack defenders")),
    };
    Ok(TriggerEvent::AttacksDefender {
        attackers: filter(field(a, "attackers"))?,
        walkers,
    })
}

/// "Whenever [a player] attacks with [a creature]" (CR 508.3c): a creature of that player attacks, once
/// for each (CR 603.2c). With one of either of two kinds or both ("this creature and/or your commander") it is
/// one event for the declaration. A named defender refuses, as does any player but you and your opponents.
fn attacks_with_a(a: &Value) -> Result<TriggerEvent, Refusal> {
    let attackers = field(a, "attackers");
    let by = player_set(field(a, "by"));
    if field(a, "defenders").str() != Some("Any") {
        return Err(shape("attack by"));
    }
    // Wrong lowering (scenario mutant): one event for each such creature.
    let each = crate::toggle::on("attack-with-either-is-heard-of-each");
    if kind(attackers) == Some("AnyOf") && !each {
        return Ok(TriggerEvent::AttacksWith {
            players: by?,
            attackers: filter(attackers)?,
            min: 1,
        });
    }
    let whose = match by {
        Ok(PlayerSet::One(PlayerRef::You)) => Relation::You,
        Ok(PlayerSet::Opponents(PlayerRef::You)) => Relation::Opponent,
        _ => return Err(shape("attack by")),
    };
    Ok(TriggerEvent::Attacks(super::filter::and(
        filter(attackers)?,
        Filter::Controller(whose),
    )))
}

/// "Attacks one of your opponents", or a planeswalker one controls when `walkers` (CR 508.3a,
/// 508.1b): the plain attack of a creature that attacks one as it is declared. "Attacks a
/// player" is the same for a creature `players`' own controller controls, which attacks only
/// opponents (CR 506.2, 802.2); for any other creature it refuses.
fn attacks_other(
    attackers: Filter,
    players: PlayerSet,
    walkers: bool,
) -> Result<TriggerEvent, Refusal> {
    let yours = |f: &Filter| {
        matches!(
            f,
            Filter::SameObject(ObjRef::Source) | Filter::Controller(Relation::You)
        )
    };
    let mine = yours(&attackers) || matches!(&attackers, Filter::AllOf(v) if v.iter().any(yours));
    match players {
        PlayerSet::Opponents(PlayerRef::You) => {}
        PlayerSet::All if mine && !walkers => {}
        // Creatures whoever controls them, as the one this is attached to: any player, no planeswalker.
        PlayerSet::All if !walkers => {
            let each = [Relation::You, Relation::Opponent].map(Filter::AttackingPlayer);
            return Ok(TriggerEvent::Attacks(Filter::AllOf(vec![
                attackers,
                Filter::AnyOf(each.to_vec()),
            ])));
        }
        _ => return Err(shape("attack defenders")),
    }
    // Wrong lowering (scenario mutant): an attack on anyone is heard.
    if crate::toggle::on("attacks-an-opponent-hears-every-attack") {
        return Ok(TriggerEvent::Attacks(attackers));
    }
    let at = if walkers {
        Filter::AttackingPlayerOrWalker(Relation::Opponent)
    } else {
        Filter::AttackingPlayer(Relation::Opponent)
    };
    Ok(TriggerEvent::Attacks(Filter::AllOf(vec![attackers, at])))
}

/// The member `k` of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}
