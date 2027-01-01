//! `gx-front::lower::lanes::sb_delayed`: a delayed triggered ability created
//! as an ability resolves and lasting until end of turn (CR 603.7a, 603.7b),
//! a reason the single-blocker census ranked (sb-run7).
//!
//! | Instruction | Lowers to |
//! |---|---|
//! | `CreateTrigger { duration: EndOfTurn or EndOfCombat, event, body, once, .. }` | [`Effect::DelayedTrigger`] of the event and body a printed triggered ability of the same shape lowers to |
//!
//! A token made when that creature dies this turn, a draw whenever a creature of
//! yours dies until end of turn, a draw whenever you cast a creature spell
//! this turn. The event names the creating
//! ability's target through one `SameObject(Target)` (the event's object, or a
//! member of its top-level `AllOf`): that member is taken out of the event and
//! kept as [`DelayedTrigger::subject`] (CR 603.7c: the trigger follows that
//! object), and the body reads the same target as the event's object ([`followed`]). A body
//! that reads the target while the event names none holds it ([`held_ref`]), and one that reads the card a move
//! of the creating ability made holds that ([`made_ref`]). What the body itself made of the followed object is
//! the set its move made ([`moved_here`]). An attack's target
//! attacker is followed in the same way, and the targets of an ability the body grants are that
//! ability's own (CR 603.3d). Any other
//! duration (the next end step, an indefinite one), a body that reads another target of
//! the creating ability, a second target reference in
//! the event, or one in a place the event does not name its object keeps the
//! refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::m1p_delayed::{FOLLOWED, HELD_PLAYER, credited, made_ref, swap_outer};
use super::{Answer, Hooks, held_ref};
use crate::json::Value;
use crate::lower::modal::shift;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::{Ability, DelayedTrigger, Followed};
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjSet, PlayerRef};

/// This lane's hooks: the instruction.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is `SameObject(Target(..))`.
fn same_target(v: &Value) -> bool {
    kind(v) == Some("SameObject") && kind(args(v)) == Some("Target")
}

/// How many objects of the creating ability `v` names anywhere: its targets, and a token it made.
fn named_in(v: &Value) -> usize {
    match v {
        Value::Arr(xs) => xs.iter().map(named_in).sum(),
        Value::Obj(kv) => {
            usize::from(matches!(kind(v), Some("Target" | "Affected" | FOLLOWED)))
                + kv.iter().map(|(_, x)| named_in(x)).sum::<usize>()
        }
        _ => 0,
    }
}

/// `v` with target `i`, which the event follows, read as the event's object: the trigger fires on
/// that object's event alone, so they are one (CR 603.7c). Another slot or index is another target
/// and stays, for the caller to refuse.
pub(super) fn followed(v: &Value, i: u8) -> Value {
    let it = kind(v) == Some("Target") && crate::lower::filter::target_index(args(v)) == Ok(i);
    // CR 115.1b: a word of "up to one target" is that one object.
    if kind(v) == Some("Targets") && args(v).int() == Some(i64::from(i)) {
        let slot = Value::Obj(vec![
            ("index".to_owned(), Value::Int(0)),
            ("slot".to_owned(), Value::Int(i64::from(i))),
        ]);
        return node("One", followed(&node("Target", slot), i));
    }
    match v {
        // Wrong engine (scenario mutant): what the body names is the source.
        _ if it && crate::toggle::on("followed-target-is-the-source") => {
            Value::Obj(vec![("kind".to_owned(), Value::Str("Source".to_owned()))])
        }
        _ if it => Value::Obj(vec![("kind".to_owned(), Value::Str("EventSubject".to_owned()))]),
        Value::Obj(kv) => {
            Value::Obj(kv.iter().map(|(k, x)| (k.clone(), followed(x, i))).collect())
        }
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| followed(x, i)).collect()),
        other => other.clone(),
    }
}

/// `v` with what a move of its own (`own`) made of the followed target `i` read as the set that move made: the
/// trigger moved its event's object, and has no target (CR 400.7, 603.7c, 608.2c).
fn moved_here(v: &Value, i: u8, own: &[i64]) -> Value {
    let it = args(v);
    if kind(v) == Some("One")
        && held_ref::reads_own(it, own)
        && let Some((_, r)) = super::m1_l19::became(it).filter(|b| b.0 == i)
    {
        // Wrong lowering (scenario mutant): what comes back is the source.
        if crate::toggle::on("moved-followed-object-is-the-source") {
            return node("One", Value::Obj(vec![("kind".to_owned(), Value::Str("Source".to_owned()))]));
        }
        let of = [("phase", Value::Str("After".to_owned())), ("result", r.clone())];
        return node("Transition", Value::Obj(of.map(|(k, x)| (k.to_owned(), x)).to_vec()));
    }
    match v {
        Value::Obj(kv) => Value::Obj(kv.iter().map(|(k, x)| (k.clone(), moved_here(x, i, own))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| moved_here(x, i, own)).collect()),
        other => other.clone(),
    }
}

/// A node of kind `k` over `args`.
fn node(k: &str, args: Value) -> Value {
    Value::Obj(vec![("kind".to_owned(), Value::Str(k.to_owned())), ("args".to_owned(), args)])
}

/// `v` with member `k` of its object replaced by `x`.
fn with(v: &Value, k: &str, x: Value) -> Value {
    match v {
        Value::Obj(kv) => Value::Obj(
            kv.iter()
                .map(|(n, y)| (n.clone(), if n == k { x.clone() } else { y.clone() }))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// What the filter `objects` names by the effect that made it (`m1p_delayed::FOLLOWED`) or acted on it.
fn of_effect(objects: &Value) -> Option<Followed> {
    let it = args(objects);
    let k = u8::try_from(args(it).int()?).ok()?;
    match kind(it).filter(|_| kind(objects) == Some("InSet"))? {
        FOLLOWED => Some(Followed::Created(k)),
        "Affected" => Some(Followed::Affected(k)),
        _ => None,
    }
}

/// The object filter `objects` without its one `SameObject(Target)`, and
/// that target's index: the filter itself becomes `Any`, a member of its
/// top-level `AllOf` is dropped. `None` for any other place.
fn split_objects(objects: &Value) -> Option<Result<(Value, Followed), Refusal>> {
    let any = || Value::Obj(vec![("kind".to_owned(), Value::Str("Any".to_owned()))]);
    if let Some(f) = of_effect(objects) {
        return Some(Ok((any(), f)));
    }
    if same_target(objects) {
        return Some(crate::lower::filter::target_index(args(args(objects))).map(|i| (any(), Followed::Target(i))));
    }
    if kind(objects) != Some("AllOf") {
        return None;
    }
    let members = args(objects).arr()?;
    let (hits, rest): (Vec<&Value>, Vec<&Value>) = members.iter().partition(|m| same_target(m));
    let [hit] = hits.as_slice() else {
        return None;
    };
    let i = match crate::lower::filter::target_index(args(args(hit))) {
        Ok(i) => Followed::Target(i),
        Err(e) => return Some(Err(e)),
    };
    let left = match rest.as_slice() {
        [] => any(),
        [one] => (*one).clone(),
        _ => with(
            objects,
            "args",
            Value::Arr(rest.into_iter().cloned().collect()),
        ),
    };
    Some(Ok((left, i)))
}

/// The event `ev` without the creating ability's target and that target's
/// index (`None` when it names none): only an object event's `objects`
/// (a zone change, an object or player event) or a damage event's `sources`
/// may name it, and an `AnyOf` of such events only the one target in each.
pub(super) fn split_event(ev: &Value) -> Result<(Value, Option<Followed>), Refusal> {
    let n = named_in(ev);
    if n == 0 {
        return Ok((ev.clone(), None));
    }
    let refused = || shape("delayed trigger event target");
    let Some((name, inner)) = ev.obj().and_then(|kv| match kv {
        [(name, inner)] => Some((name.as_str(), inner)),
        _ => None,
    }) else {
        return Err(refused());
    };
    // CR 603.7c: each member of "A or B" names the same object (the card says
    // "that creature" of both), so the trigger follows it either way.
    if name == "AnyOf" {
        let members = inner.arr().filter(|m| m.len() == n).ok_or_else(refused)?;
        let mut out = Vec::with_capacity(members.len());
        let mut index = None;
        for m in members {
            let (clean, i) = split_event(m)?;
            if i.is_none() || (index.is_some() && index != i) {
                return Err(refused());
            }
            index = i;
            out.push(clean);
        }
        return Ok((Value::Obj(vec![(name.to_owned(), Value::Arr(out))]), index));
    }
    if name == "Damage" && n == 1 && named_in(at(inner, "recipients")) == 1 {
        let (recipients, i) = split_recipients(at(inner, "recipients")).ok_or_else(refused)??;
        let inner = with(inner, "recipients", recipients);
        return Ok((Value::Obj(vec![(name.to_owned(), inner)]), Some(i)));
    }
    // CR 510.2, 120.3: the damage's source is the event's object.
    let place = match name {
        "ZoneChange" | "Object" | "Player" => "objects",
        "Damage" => "sources",
        "Attack" => "attackers",
        _ => return Err(refused()),
    };
    if n != 1 {
        return Err(refused());
    }
    let (objects, i) = split_objects(at(inner, place)).ok_or_else(refused)??;
    let inner = with(inner, place, objects);
    Ok((Value::Obj(vec![(name.to_owned(), inner)]), Some(i)))
}

/// The recipients `v` of a damage event without the target that is dealt the damage (CR 120.3).
fn split_recipients(v: &Value) -> Option<Result<(Value, Followed), Refusal>> {
    let [(name, objects)] = v.obj()? else {
        return None;
    };
    let split = split_objects(objects).filter(|_| name == "Objects")?;
    Some(split.and_then(|(rest, f)| match f {
        Followed::Target(i) => {
            Ok((Value::Obj(vec![(name.clone(), rest)]), Followed::Damaged(i)))
        }
        _ => Err(shape("delayed trigger event target")),
    }))
}

/// The event `ev` of damage dealt to a target player, with the player its record keeps in that place, and
/// that player (CR 603.7c).
fn to_player(ev: &Value) -> Option<Result<(Value, PlayerRef), Refusal>> {
    let inner = ev.get("Damage")?;
    let players = at(at(inner, "recipients"), "Players");
    let who = args(players);
    if kind(players) != Some("One") || kind(who) != Some("Target") || named_in(ev) != 1 {
        return None;
    }
    let held = Value::Obj(vec![("kind".to_owned(), Value::Str(HELD_PLAYER.to_owned()))]);
    let to = Value::Obj(vec![("Players".to_owned(), node("One", held))]);
    let ev = Value::Obj(vec![("Damage".to_owned(), with(inner, "recipients", to))]);
    Some(crate::lower::filter::player_ref(who).map(|p| (ev, p)))
}

/// `CreateTrigger` lasting until end of turn.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "CreateTrigger").then(|| lower(a))
}

/// A repeating `CreateTrigger` whose event is "A or B": one delayed trigger for
/// each alternative, with the one body and the one followed object (CR 603.2,
/// 603.2c, 603.7c). The alternatives must be provably disjoint, so one
/// occurrence triggers one of them (`anyof::overlap`); a `once` trigger would
/// have each alternative fire once, so it is not split. `None` for any other event.
pub(crate) fn any_of(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let ev = at(a, "event");
    let once = matches!(at(a, "once"), Value::Bool(true));
    if once || !matches!(ev.obj(), Some([(k, Value::Arr(_))]) if k == "AnyOf") {
        return None;
    }
    Some(split_any_of(a, ev))
}

fn split_any_of(a: &Value, ev: &Value) -> Result<Vec<Effect>, Refusal> {
    let (clean, subject) = split_event(ev)?;
    let alts = clean.obj().and_then(|kv| kv.first()).and_then(|(_, v)| v.arr());
    let effects = alts
        .unwrap_or(&[])
        .iter()
        .map(|m| lower_event(a, m, subject, None))
        .collect::<Result<Vec<_>, _>>()?;
    let events: Vec<_> = effects
        .iter()
        .filter_map(|e| match e {
            Effect::DelayedTrigger(d) => Some(&d.event),
            _ => None,
        })
        .collect();
    for (i, x) in events.iter().enumerate() {
        if events.iter().skip(i + 1).any(|y| crate::lower::anyof::overlap(x, y)) {
            return Err(shape("any of overlap"));
        }
    }
    Ok(effects)
}

fn lower(a: &Value) -> Result<Effect, Refusal> {
    if let Some(to) = to_player(at(a, "event")) {
        let (event, player) = to?;
        return lower_event(a, &event, None, Some(player));
    }
    let (event, subject) = split_event(at(a, "event"))?;
    lower_event(a, &event, subject, None)
}

/// The delayed trigger of `a` for the one `event`, which follows `subject` or damage to `player`.
fn lower_event(
    a: &Value,
    event: &Value,
    subject: Option<Followed>,
    player: Option<PlayerRef>,
) -> Result<Effect, Refusal> {
    let dur = at(a, "duration").str();
    // CR 511.3, 603.7b: "this combat".
    let combat = dur == Some("EndOfCombat");
    let until_turn = crate::lower::effects::your_next_turn(at(a, "duration"));
    let once = match at(a, "once") {
        Value::Bool(b) => *b,
        _ => return Err(shape("delayed trigger once")),
    };
    let next = match (dur, once) {
        (Some("EndOfTurn"), _) => false,
        _ if combat => false,
        // CR 603.10d, 603.7b: an indefinite one-shot trigger ("when you lose
        // control of it") waits without an end-of-turn expiry (`next: true`);
        // checked below to be a control-change event.
        (Some("Indefinite"), true) => true,
        // CR 611.2a, 603.7: "until your next turn" repeats until that turn begins
        // (`next` without `once`, the compile's `UNTIL_TURN`).
        (_, false) if until_turn => true,
        _ => return Err(shape("delayed trigger duration")),
    };
    if until_turn && subject.is_some() {
        return Err(shape("delayed trigger duration"));
    }
    let mut x = with(a, "event", event.clone());
    if let Some(Followed::Target(i)) = subject {
        for k in ["body", "intervening_if"] {
            x = with(&x, k, followed(at(a, k), i));
        }
        x = with(&x, "body", moved_here(at(&x, "body"), i, &held_ref::own_results(at(&x, "body"))));
    }
    // What is dealt the damage is the event's object where the ability is about it (CR 120.3).
    if let Some(Followed::Damaged(i)) = subject
        && event.get("Damage").and_then(|d| at(d, "subject").str()) == Some("Recipient")
    {
        for k in ["body", "intervening_if"] {
            x = with(&x, k, followed(at(a, k), i));
        }
    }
    let hold = kept(&mut x, subject)?;
    own_from_zero(&mut x);
    match credited(a, x, |x| {
        let trig = node("Triggered", x.clone());
        match crate::lower::total_word::ability(&trig) {
            Some(r) => r,
            None => crate::lower::ability::triggered(x, event),
        }
    })? {
        Ability::Triggered { event, body } => {
            if next && once && !matches!(event, gx_ir::ability::TriggerEvent::ControlChange { .. }) {
                return Err(shape("delayed trigger duration"));
            }
            Ok(Effect::DelayedTrigger(Box::new(DelayedTrigger {
                event,
                body,
                subject,
                once,
                next,
                hold,
                player,
                number: None,
                first: false,
                waits: None,
                combat,
            })))
        }
        _ => Err(shape("delayed trigger ability")),
    }
}

/// What the trigger `x` keeps of the creating ability's targets for its body (CR 603.7c), which
/// then reads that. Its own targets have slots of their own; one of the creating ability's beside
/// them, or beside the target its event follows, is refused.
fn kept(x: &mut Value, subject: Option<Followed>) -> Result<Option<ObjSet>, Refusal> {
    let own: Vec<_> = at(at(x, "announcement"), "targets")
        .arr()
        .unwrap_or(&[])
        .iter()
        .filter_map(|t| at(t, "slot").int())
        .collect();
    let outer = outer_targets(at(x, "body"), &own) + outer_targets(at(x, "intervening_if"), &own);
    if outer == 0 {
        // CR 603.7c, 400.7: the card a move of the creating ability made, where the body names no other object.
        let mut made = None;
        let body = swap_outer(at(x, "body"), &mut made, &made_ref);
        return Ok(match (body, made) {
            (Some(body), Some(r)) if own.is_empty() && subject.is_none() => {
                *x = with(x, "body", body);
                // Wrong lowering (scenario mutant): the trigger keeps nothing.
                Some(match crate::toggle::on("made-card-forgotten") {
                    true => ObjSet::Union(Vec::new()),
                    false => ObjSet::One(r),
                })
            }
            _ => None,
        });
    }
    let refused = || shape("delayed trigger reads the creating targets");
    if !own.is_empty() || subject.is_some() || held_ref::pays(at(x, "body")) {
        return Err(refused());
    }
    match held_ref::keep(at(x, "body")) {
        Some((body, hold, false)) if outer_targets(at(x, "intervening_if"), &own) == 0 => {
            *x = with(x, "body", body);
            Ok(Some(hold))
        }
        _ => Err(refused()),
    }
}

/// The trigger's own target slots, numbered after the creating ability's in the release, from 0:
/// its targets are the first of its own list (CR 603.3d).
fn own_from_zero(x: &mut Value) {
    let ann = at(x, "announcement");
    let specs = at(ann, "targets").arr().unwrap_or(&[]);
    let Some(first) = specs.iter().filter_map(|t| at(t, "slot").int()).min().filter(|m| *m > 0) else {
        return;
    };
    let specs = specs
        .iter()
        .map(|t| match at(t, "slot").int() {
            Some(s) => with(&shift(t, -first), "slot", Value::Int(s - first)),
            None => t.clone(),
        })
        .collect();
    let ann = with(ann, "targets", Value::Arr(specs));
    *x = with(x, "announcement", ann);
    for k in ["body", "intervening_if"] {
        *x = with(x, k, shift(at(x, k), -first));
    }
}

/// How many references to targets in `v` have none of the slots `own`.
fn outer_targets(v: &Value, own: &[i64]) -> usize {
    match v {
        Value::Arr(xs) => xs.iter().map(|x| outer_targets(x, own)).sum(),
        Value::Obj(kv) => {
            // CR 603.3d: an ability the body grants has targets of its own.
            let granted = v.get("announcement").map(|a| at(a, "targets"));
            let granted = granted.and_then(Value::arr).unwrap_or(&[]);
            let own = &[own, &granted.iter().filter_map(|t| at(t, "slot").int()).collect::<Vec<_>>()].concat();
            let slot = match kind(v) {
                Some("Target") => Some(at(args(v), "slot").int()),
                Some("Targets") => Some(args(v).int()),
                _ => None,
            };
            let here = slot.is_some_and(|s| !s.is_some_and(|s| own.contains(&s)));
            usize::from(here) + kv.iter().map(|(_, x)| outer_targets(x, own)).sum::<usize>()
        }
        _ => 0,
    }
}
