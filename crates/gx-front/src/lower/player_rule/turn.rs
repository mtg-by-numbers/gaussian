//! `gx-front::lower::player_rule::turn`: a player rule that lasts for
//! the turn (CR 611.2a, 305.2, 514.2).
//!
//! A resolving ability that gives its controller a rule until end of turn —
//! "you may play an additional land this turn" — is one
//! `CreateContinuousEffect` over the controller (`Players`) with one
//! `PlayerRule` change, `duration` `EndOfTurn` and source the ability's
//! itself. A rule of a player applies to whatever concerns it when it is
//! checked (CR 611.2c locks only the set of an effect that changes
//! characteristics), so both evaluations name one answer. It lowers to
//! [`Effect::TurnRule`], which the readers of the rule see after the
//! battlefield walk (`gx-core` `marks::link::TURN_RULE`).
//!
//! The shared lowering refuses this shape twice (`EffectEvaluation::LiveObjects`
//! and `EffectSubjects::Players`), so this module answers before either. It
//! answers only for a rule it lowers: additional land plays, hexproof for the
//! controller (CR 702.11c), spells cast as though they had flash this turn
//! (CR 601.3e, `Rule::FlashSpells`, the spell filter kept). Every other rule or
//! duration is an ability the player has for that time ([`seat_ability`]) or refuses.
//!
//! Hexproof also lowers with `UntilNextTurn` of the controller (CR 611.2a,
//! 500.1) to [`Effect::TurnRuleUntilYourNextTurn`]; a land-play rule with that
//! duration keeps the refusal, and so does another player's turn.
//!
//! A permission to play cards that the effect names is [`permits`]'.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{ban, subject};
use crate::json::Value;
use crate::lower::filter::player_set;
use crate::lower::lanes::m1_thisway::with;
use crate::lower::{Refusal, args, kind};
use gx_ir::ability::{Ability, Repl};
use gx_ir::change::Change;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Effect, SeatAbility};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::library::{Library, PlayUntil};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility};

/// Whether `affected` is the ability's controller alone (CR 109.5).
fn controller(affected: &Value) -> bool {
    matches!(affected.obj(), Some([(k, p)])
        if k == "Players" && subject(p) == Some(PlayerSet::One(PlayerRef::You)))
}

/// The one rule the change names: `AdditionalLandPlays` (its count),
/// `GrantKeyword` of hexproof or `SpellTiming` flash (its spell filter).
fn named(c: &Value) -> Option<(&str, &Value)> {
    if kind(c) != Some("PlayerRule") {
        return None;
    }
    match args(c).obj()? {
        [(k, v)]
            if k == "AdditionalLandPlays"
                || (k == "GrantKeyword" && v.str() == Some("Hexproof")) =>
        {
            Some((k.as_str(), v))
        }
        [(k, v)] if k == "SpellTiming" && v.get("timing").and_then(Value::str) == Some("Flash") => {
            v.get("spells").map(|f| (k.as_str(), f))
        }
        _ => None,
    }
}

/// How long an ability given to a player lasts (CR 611.2a).
fn lasts(d: &Value) -> Option<Duration> {
    use crate::lower::effects::{next_turn_of, while_you_control_source, your_next_turn};
    Some(match d.str() {
        Some("EndOfTurn") => Duration::EndOfTurn,
        Some("EndOfCombat") => Duration::EndOfCombat,
        Some("Indefinite") => Duration::Indefinite,
        None if your_next_turn(d) => Duration::UntilYourNextTurn,
        None if d.get("UntilEndOfNextTurn").and_then(kind) == Some("AbilityController") => {
            Duration::EndOfYourNextTurn
        }
        None if while_you_control_source(d) => Duration::WhileYouControlSource,
        None if d.get("ExtraTurn").is_some() => Duration::DuringExtraTurn,
        None => Duration::DuringNextTurnOf(next_turn_of(d)?),
        _ => return None,
    })
}

/// Whether each change is an event that can't happen to the players: those a permanent prints for any of them,
/// a loss of life, or that they lose or win the game (CR 101.2, 104.3a, 104.2b, 119.8).
fn cant_happen(list: &[Value]) -> bool {
    let end = |c: &Value| {
        super::prohibited(c).is_some_and(|a| {
            matches!(a.str(), Some("LoseLife" | "WinGame"))
                || matches!(super::only(a), Some(("LoseGame", _))) && !super::zero_life(a)
        })
    };
    let one = |c: &Value| end(c) || super::all_events_cant_happen(core::slice::from_ref(c));
    !list.is_empty() && list.iter().all(one)
}

/// The ability an effect over players gives one of them (CR 611.2a, 611.2c), by the reader of the
/// printed one: a ban on casting or on an event that can't happen to them ("can't gain life"), a rule
/// about the player (maximum hand size, land plays) or a
/// change of what spells cost, a permission to play cards. `None` for any other duration or player, which keeps its refusal.
fn seat_ability(a: &Value) -> Option<Result<Effect, Refusal>> {
    let until = lasts(a.get("duration")?)?;
    let affected = a.get("affected")?;
    let changes = a.get("changes")?;
    let list = changes.arr()?;
    // A turn's permission to cast from the controller's graveyard is a rule of the turn, which that
    // reader makes; the cards that it reads keep their program.
    if until == Duration::EndOfTurn
        && let [one] = list
        && kind(one) == Some("PlayerRule")
        && let Some(("PlayPermission", p)) = super::only(args(one))
        && affected.get("Players").and_then(subject) == Some(PlayerSet::One(PlayerRef::You))
        && let Some(rule @ Ok(_)) = graveyard_set(a, p)
    {
        return Some(rule);
    }
    // A resolving effect marks each card in exile that it lets be played (CR 611.2c, 607.2a); the reader
    // of the marks takes it.
    if list.iter().any(super::permit::over_exile) {
        return None;
    }
    let players = affected.get("Players")?;
    // An effect about one player gives that player the ability; one about the opponents or about
    // everyone gives it to the controller (CR 109.5).
    let (seat, who, affected) = match (subject(players), player_set(players)) {
        (Some(who), _) => (PlayerRef::You, who, affected.clone()),
        (None, Ok(PlayerSet::One(p))) => (p, PlayerSet::One(PlayerRef::You), you()),
        _ => return None,
    };
    let ban = match list {
        [one] => ban::change(who, one),
        _ => None,
    };
    let ability = match ban {
        Some(r) => Ability::Replacement(r),
        None => {
            let x = Value::Obj(vec![
                ("kind".into(), Value::Str("Ordinary".into())),
                ("affected".into(), affected),
                ("changes".into(), changes.clone()),
            ]);
            // CR 101.2, 119.7: what can't happen to a player, by the reader of the printed ban.
            let event = || cant_happen(list).then(|| crate::lower::statics::ability(&x));
            let read = super::ability(&x)
                .or_else(|| crate::lower::costred::ability(&x))
                .or_else(event)?;
            match read {
                Ok(a) => a,
                Err(e) => return Some(Err(e)),
            }
        }
    };
    let keys = [
        "kind",
        "affected",
        "changes",
        "duration",
        "evaluation",
        "source",
    ];
    if let Err(e) = crate::lower::statics::check_keys(a, &keys) {
        return Some(Err(e));
    }
    // "Your" in the text of another player's ability would be read as theirs.
    if seat != PlayerRef::You && names(changes, "AbilityController") {
        return Some(Err(crate::lower::shape("seat ability controller")));
    }
    Some(Ok(Effect::SeatAbility(Box::new(SeatAbility {
        seat,
        ability,
        until,
        next_spell: false,
    }))))
}

/// For a time, permanents are out of the legend rule, or the controller targets them through hexproof: a rule
/// of the game about whatever those are as it is asked (CR 609.4, 611.2c, 704.5j), so its controller has the
/// ability a permanent would print.
fn legend_rule_off(a: &Value) -> Option<Result<Effect, Refusal>> {
    let exempt = |c: &Value| {
        kind(c) == Some("Rule")
            && (args(c).str() == Some("LegendRuleExempt")
                || args(c).get("TargetableDespite").is_some())
    };
    let until = lasts(a.get("duration")?)?;
    if !matches!(a.get("changes")?.arr()?, [c] if exempt(c)) {
        return None;
    }
    let keys = ["affected", "changes", "duration", "evaluation", "source"];
    if let Err(e) = crate::lower::statics::check_keys(a, &keys) {
        return Some(Err(e));
    }
    let said = |k: &str| (k.to_owned(), a.get(k).cloned().unwrap_or(Value::Null));
    let ability = crate::lower::statics::ability(&Value::Obj(vec![
        ("kind".into(), Value::Str("Ordinary".into())),
        said("affected"),
        said("changes"),
    ]));
    let given = |ability| {
        Effect::SeatAbility(Box::new(SeatAbility {
            seat: PlayerRef::You,
            ability,
            until,
            next_spell: false,
        }))
    };
    Some(ability.map(given))
}

/// `Players(One(AbilityController))`.
fn you() -> Value {
    let one = node(
        "One",
        Value::Obj(vec![(
            "kind".into(),
            Value::Str("AbilityController".into()),
        )]),
    );
    keyed("Players", one)
}

/// The node of kind `k` with the arguments `a`.
fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![
        ("args".into(), a),
        ("kind".into(), Value::Str(k.into())),
    ])
}

/// The object with the one key `k`.
fn keyed(k: &str, v: Value) -> Value {
    Value::Obj(vec![(k.into(), v)])
}

/// Whether some node of `v` is of kind `k`.
fn names(v: &Value, k: &str) -> bool {
    match v {
        Value::Str(s) => s == k,
        Value::Arr(xs) => xs.iter().any(|x| names(x, k)),
        Value::Obj(m) => m.iter().any(|(_, x)| names(x, k)),
        _ => false,
    }
}

/// The effects of an instruction that says two things or more that players can't do for a time, one for
/// each (CR 101.2, 611.2a), and of one that says whom their creatures can't attack: a rule about those
/// creatures, which are found as attackers are declared (CR 508.1c, 611.2c). `None` for any other.
pub(in crate::lower) fn apart(op: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let a = args(op);
    let changes = a.get("changes").and_then(Value::arr)?;
    let players = a.get("affected").and_then(|x| x.get("Players"))?;
    fn banned(c: &Value) -> Option<Option<(&str, &Value)>> {
        super::prohibited(c).map(super::only)
    }
    if kind(op) != Some("CreateContinuousEffect") {
        return None;
    }
    if changes
        .iter()
        .any(|c| matches!(banned(c), Some(Some(("PlayCard", _)))))
    {
        return play_card_apart(a, players, changes);
    }
    if !changes.iter().all(|c| banned(c).is_some()) {
        return None;
    }
    let attacks = |c: &Value| {
        matches!(
            banned(c),
            Some(Some(("AttackInto" | "AttackWith" | "AttackDefender", _)))
        )
    };
    if changes.len() < 2 && !changes.iter().any(attacks) {
        return None;
    }
    let one = |c: &Value| {
        let (c, x) = match banned(c)? {
            Some(("AttackInto", to)) => (to, None),
            Some(("AttackWith", of)) => (of, Some(of)),
            Some(("AttackDefender", to)) => (to, None),
            _ => return Some(with(a, "changes", Value::Arr(vec![c.clone()]))),
        };
        let action = match x {
            Some(_) => Value::Str("Any".into()),
            None if kind(c).is_some() => keyed(kind(c)?, args(c).clone()),
            None => c.clone(),
        };
        let attack = keyed("Prohibit", keyed("Attack", action));
        let rule = node("Rule", attack);
        let who = node("ControlledBy", players.clone());
        let creature = x.cloned();
        let creature = creature.unwrap_or_else(|| node("CardType", Value::Str("Creature".into())));
        let zone = Value::Obj(vec![
            (
                "filter".into(),
                node("AllOf", Value::Arr(vec![creature, who])),
            ),
            ("kind".into(), Value::Str("Permanent".into())),
            (
                "scope".into(),
                keyed("Shared", Value::Str("Battlefield".into())),
            ),
        ]);
        let a = with(a, "affected", keyed("Objects", node("Zone", zone)));
        Some(with(&a, "changes", Value::Arr(vec![rule])))
    };
    let lower = |c: &Value| {
        let copy = with(op, "args", one(c)?);
        let since = crate::fields::mark();
        let r = crate::lower::ability::effect(&copy);
        if r.is_ok() {
            crate::fields::read_rewritten(since, op, &copy);
            crate::fields::consume(
                c,
                "CR 101.2, 611.2a: each ban is lowered as an effect of its own",
            );
            crate::fields::consume(
                players,
                "CR 508.1c: the players whose creatures can't attack",
            );
        }
        Some(r)
    };
    // Wrong on purpose under the toggle: the first ban is the whole instruction.
    let n = match crate::toggle::on("ban-of-two-keeps-the-first") {
        true => 1,
        false => changes.len(),
    };
    changes.iter().take(n).map(lower).collect()
}

/// The two `SeatAbility` effects for `Prohibit(PlayCard(InZone(Hand, One(Affected))))`.
fn hand_ban_effects(seat: PlayerRef, until: Duration) -> [Effect; 2] {
    [
        Effect::SeatAbility(Box::new(SeatAbility {
            seat,
            ability: Ability::Replacement(Repl::CantCast {
                who: PlayerSet::One(PlayerRef::You),
                spells: Filter::CastFrom(Zone::Hand),
            }),
            until,
            next_spell: false,
        })),
        Effect::SeatAbility(Box::new(SeatAbility {
            seat,
            ability: Ability::Static(StaticAbility {
                scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
                changes: vec![Change::Rule(Box::new(Rule::CantPlayLandsFromHand))],
                cond: None,
            }),
            until,
            next_spell: false,
        })),
    ]
}

/// The `SeatAbility` effect for `PlayPermission(Exile, Earlier(Exiled, by: One(seat)))`.
fn earlier_exiled_effect(seat: PlayerRef, until: Duration) -> Effect {
    let cards = ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::ExiledWith { link: 0 },
            Filter::Owner(Relation::You),
        ]),
    };
    Effect::SeatAbility(Box::new(SeatAbility {
        seat,
        ability: Ability::Static(StaticAbility {
            scope: Scope::Players(PlayerSet::One(PlayerRef::You)),
            changes: vec![Change::PlayFromExile {
                cards: Box::new(cards),
                spells: Box::new(Filter::Any),
                lands: true,
                casts: true,
                any_mana_type: false,
                flash: false,
            }],
            cond: None,
        }),
        until,
        next_spell: false,
    }))
}

/// Lowers a `CreateContinuousEffect` over one player whose changes include
/// `Prohibit(PlayCard(InZone(Hand, One(Affected))))` (and optionally a `PlayPermission` over
/// cards `Earlier(Exiled, by: One(Bound(b)))` in exile) into `SeatAbility` effects (CR 305.1,
/// 601.3, 607.2a, 611.2a).
fn play_card_apart(
    a: &Value,
    players: &Value,
    changes: &[Value],
) -> Option<Result<Vec<Effect>, Refusal>> {
    if kind(a.get("source")?) != Some("Source")
        || a.get("evaluation").and_then(Value::str) != Some("LiveObjects")
        || kind(players) != Some("One")
    {
        return None;
    }
    let until = lasts(a.get("duration")?)?;
    let seat_node = args(players);
    let seat = crate::lower::filter::player_ref(seat_node).ok()?;
    let mut out = Vec::new();
    for c in changes {
        if let Some(("PlayCard", place)) = super::prohibited(c).and_then(super::only) {
            let pz = (kind(place) == Some("InZone"))
                .then(|| args(place).get("Players"))
                .flatten()?;
            let p_who = pz.get("players")?;
            let hand = pz.get("zone").and_then(Value::str) == Some("Hand")
                && kind(p_who) == Some("One")
                && kind(args(p_who)) == Some("Affected");
            if !hand {
                return None;
            }
            out.extend(hand_ban_effects(seat, until));
        } else if kind(c) == Some("PlayerRule")
            && let Some(("PlayPermission", p)) = super::only(args(c))
            && earlier_exiled_by_bound(p, seat_node)
        {
            out.push(earlier_exiled_effect(seat, until));
        } else {
            return None;
        }
    }
    crate::fields::consume(
        a,
        "CR 305.1, 601.3, 607.2a: play-from-hand ban and earlier-exiled play permission lowered to SeatAbility",
    );
    Some(Ok(out))
}

/// Whether `p` is a plain `Either` permission over `Zone(Exile, Card, InSet(Earlier(Exiled, by: One(seat))))`.
fn earlier_exiled_by_bound(p: &Value, seat: &Value) -> bool {
    let ok = || -> Option<bool> {
        let origins = p.get("origins")?.arr()?;
        if !matches!(origins, [Value::Str(z)] if z == "Exile")
            || p.get("action")?.str() != Some("Either")
            || kind(p.get("filter")?) != Some("Any")
            || !p.get("terms").is_none_or(Value::is_null)
            || !p.get("cast_effects").is_none_or(Value::is_null)
            || !p.get("counter_payment").is_none_or(Value::is_null)
        {
            return Some(false);
        }
        let cards = p.get("cards")?;
        if kind(cards) != Some("Zone") {
            return Some(false);
        }
        let za = args(cards);
        if za.get("kind")?.str() != Some("Card")
            || za.get("scope")?.get("Shared")?.str() != Some("Exile")
        {
            return Some(false);
        }
        let f = za.get("filter")?;
        if kind(f) != Some("InSet") {
            return Some(false);
        }
        let e = args(f);
        if kind(e) != Some("Earlier") {
            return Some(false);
        }
        let ea = args(e);
        if ea.get("what")?.str() != Some("Exiled") {
            return Some(false);
        }
        let by = ea.get("by")?;
        Some(kind(by) == Some("One") && args(by) == seat)
    };
    ok() == Some(true)
}

/// One `Operation` by kind: `CreateContinuousEffect` over the controller with
/// one rule or one permission to play cards is this module's, else today's lowering.
pub fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    let own = k == "CreateContinuousEffect"
        && kind(a.get("source").unwrap_or(&Value::Null)) == Some("Source")
        && matches!(
            a.get("evaluation").and_then(Value::str),
            Some("Snapshot" | "LiveObjects")
        );
    own.then(|| super::named::effect(a))
        .flatten()
        .or_else(|| controllers(k, a))
        .or_else(|| {
            own.then(|| {
                legend_rule_off(a)
                    .or_else(|| seat_ability(a))
                    .or_else(|| permits(a).map(Ok))
            })
            .flatten()
        })
}

/// The permission `p` over the controller's graveyard as a `Zone` object set:
/// `cards` is `Zone(Card, Players(One(Affected | AbilityController), Graveyard))`,
/// `action` is `CastSpell`, and `origins` is `["Graveyard"]` (CR 601.3, 611.2a,
/// 611.2c). Lowers to [`Effect::TurnRule`] with [`Rule::CastFromGraveyard`],
/// combining the card-set filter and the permission filter.
fn graveyard_set(a: &Value, p: &Value) -> Option<Result<Effect, Refusal>> {
    if p.get("action").and_then(Value::str) != Some("CastSpell")
        || !matches!(
            p.get("origins").and_then(Value::arr),
            Some([Value::Str(z)]) if z == "Graveyard"
        )
    {
        return None;
    }
    let cards = p.get("cards")?;
    if kind(cards) != Some("Zone") {
        return None;
    }
    if let Err(e) = crate::lower::statics::check_keys(
        a,
        &[
            "kind",
            "affected",
            "changes",
            "duration",
            "evaluation",
            "source",
        ],
    ) {
        return Some(Err(e));
    }
    if crate::lower::statics::check_keys(p, &["action", "cards", "filter", "origins"]).is_err() {
        return None;
    }
    let z = args(cards);
    if kind(z) != Some("Card")
        || crate::lower::statics::check_keys(z, &["kind", "scope", "filter"]).is_err()
    {
        return None;
    }
    let [(sk, sv)] = z.get("scope")?.obj()? else {
        return None;
    };
    if sk != "Players"
        || crate::lower::statics::check_keys(sv, &["players", "zone"]).is_err()
        || sv.get("zone").and_then(Value::str) != Some("Graveyard")
    {
        return None;
    }
    let players = sv.get("players")?;
    if kind(players) != Some("One")
        || !matches!(kind(args(players)), Some("Affected" | "AbilityController"))
    {
        return None;
    }
    let cf = crate::lower::filter::filter(z.get("filter").unwrap_or(&Value::Null));
    let pf = crate::lower::filter::filter(p.get("filter").unwrap_or(&Value::Null));
    let filter = match (cf, pf) {
        (Ok(Filter::Any), Ok(f)) | (Ok(f), Ok(Filter::Any)) => f,
        (Ok(l), Ok(r)) => Filter::AllOf(vec![l, r]),
        (Err(e), _) | (_, Err(e)) => return Some(Err(e)),
    };
    Some(Ok(Effect::TurnRule(Rule::CastFromGraveyard(filter))))
}

/// The duration of a play permission this lane lowers: end of this turn, or
/// end of the controller's next turn (CR 611.2a).
fn play_until(d: &Value) -> Option<PlayUntil> {
    if d.str() == Some("EndOfTurn") {
        return Some(PlayUntil::ThisTurn);
    }
    if crate::lower::effects::end_of_your_next_turn(d) {
        return Some(PlayUntil::EndOfYourNextTurn);
    }
    None
}

/// A permission of the controller to play cards in exile (CR 601.3, 611.2a): one card exiled from
/// the top of a library ([`Library::MayPlayUntil`], CR 406.1), or the cards exiled with the source
/// as this resolves ([`Library::MayPlayLinked`], CR 607.2a). A live reading and a snapshot name the
/// same cards (CR 611.2c). Any other permission is `None`: [`super::named`]'s, or refused.
fn permits(a: &Value) -> Option<Effect> {
    let until = play_until(a.get("duration")?)?;
    let [change] = a.get("changes").and_then(Value::arr)? else {
        return None;
    };
    if kind(change) != Some("PlayerRule") || !controller(a.get("affected")?) {
        return None;
    }
    let ("PlayPermission", p) = super::only(args(change))? else {
        return None;
    };
    if !crate::lower::play::bare(p) {
        return None;
    }
    permitted(p, until)
}

/// What the permission `p` lets its player do until `until` ([`permits`]).
fn permitted(p: &Value, until: PlayUntil) -> Option<Effect> {
    // A key that is not read would lower a broader permission.
    crate::lower::statics::check_keys(p, &["action", "cards", "filter", "origins"]).ok()?;
    let cast_only = match p.get("action").and_then(Value::str)? {
        "CastSpell" => true,
        "Either" => false,
        _ => return None,
    };
    let [Value::Str(origin)] = p.get("origins").and_then(Value::arr)? else {
        return None;
    };
    if kind(p.get("filter")?) != Some("Any") {
        return None;
    }
    let cards = p.get("cards")?;
    if &**origin != "Exile" {
        return None;
    }
    if kind(cards) == Some("One")
        && let Ok(ObjSet::One(card @ ObjRef::Exiled(_))) = crate::lower::filter::set(cards)
    {
        return Some(Effect::Library(Box::new(Library::MayPlayUntil {
            card,
            until,
            cast_only,
        })));
    }
    let Ok(ObjSet::Zone { filter, .. }) = crate::lower::filter::linked_set(cards)? else {
        return None;
    };
    let linked = Filter::ExiledWith { link: 0 };
    let owned = match filter {
        Filter::AllOf(v) if v == [Filter::Owner(Relation::You), linked.clone()] => true,
        f if f == linked => false,
        _ => return None,
    };
    Some(Effect::Library(Box::new(Library::MayPlayLinked {
        link: 0,
        until,
        cast_only,
        owned,
    })))
}

/// A rule of the controller that a row of its own holds ([`Effect::TurnRule`]).
fn controllers(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    let d = a.get("duration").unwrap_or(&Value::Null);
    let until = crate::lower::effects::your_next_turn(d);
    if k != "CreateContinuousEffect"
        || !(d.str() == Some("EndOfTurn") || until)
        || kind(a.get("source").unwrap_or(&Value::Null)) != Some("Source")
        || !matches!(
            a.get("evaluation").and_then(Value::str),
            Some("Snapshot" | "LiveObjects")
        )
        || !controller(a.get("affected").unwrap_or(&Value::Null))
    {
        return None;
    }
    let [change] = a.get("changes").and_then(Value::arr)? else {
        return None;
    };
    let (name, n) = named(change)?;
    // A key this module does not read would lower a broader rule: refuse by shape.
    if let Err(e) = crate::lower::statics::check_keys(
        a,
        &[
            "kind",
            "affected",
            "changes",
            "duration",
            "evaluation",
            "source",
        ],
    ) {
        return Some(Err(e));
    }
    if name == "SpellTiming" {
        // CR 601.3e: the rule is for the turn alone.
        return (!until).then(|| {
            crate::lower::filter::filter(n).map(|f| Effect::TurnRule(Rule::FlashSpells(f)))
        });
    }
    if name == "GrantKeyword" {
        let rule = Rule::Hexproof;
        return Some(Ok(if until {
            Effect::TurnRuleUntilYourNextTurn(rule)
        } else {
            Effect::TurnRule(rule)
        }));
    }
    // CR 305.2: land plays are counted for one turn only.
    if until {
        return None;
    }
    Some(crate::lower::player_rule::land_plays(n).map(|n| Effect::TurnRule(Rule::ExtraLands(n))))
}
