//! `gx-front::lower::players::chosen`: a player chosen and named inside one
//! resolution (CR 608.2c, 608.2d, 102.3).
//!
//! | Instruction | Lowers to |
//! |---|---|
//! | `ChooseValue { kind: Player, choosers: One(p), options: [Players(All or OpponentsOf(p))], count: Exactly 1 }` | [`KeywordAct::ChosePlayer`]; in the instructions after it "the chosen player" (`Chosen`) is [`PlayerRef::Bound`], up to the next such choice |
//! | `ChooseAtRandom { kind: Player, options: [the same] }` | the same with `at_random`: nobody chooses |
//! | `ChooseObjects`, `CreateContinuousEffect` or `Move` with one `OneOf(All or OpponentsOf(p))` ("an opponent chooses", "an opponent gains control"), or a `SeparatePiles` one of them makes | the same choice by the controller, then the instruction with that player |
//! | any of these with a `Matching`, alone or in an `Intersection` with one of those sets | the same choice among those of whom its condition is true ([`asked`]) |
//! | the same with `OneOf(One(p))` | the instruction with `p` |
//! | `WithReflexive { action: GiveControl, when: YouDo, body }` | that, with the trigger as what follows a change of control ([`Effect::GainControlThen`]) | 603.12, 608.2c |
//! | `GiveControl { players: OpponentsOf(p) or All, objects: One(the source or a target) }` | the same choice, then [`Effect::GainControlThen`] to that player; `players: One(p)` is no choice (CR 613.1b, 611.2a) |
//! | `SetController(Extreme { highest, players: All })` (control goes to the player ahead of all the others) | a loop over the players in which the one with more than each other ([`Cond::Leads`]) gains it (CR 102.1, 608.2h) |
//!
//! `Chosen` outside those instructions (a static, another ability, an
//! instruction before the choice) is the player a permanent chose as it entered
//! ([`PlayerRef::Chosen`]), and a face with no such choice refuses ([`check_face`]). A secret choice, two players at once, any other set and a text
//! with two `OneOf`s (one player or two, it does not say) refuse.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use crate::json::Value;
use crate::lower::filter::{obj_ref, player_ref, player_set};
use crate::lower::{Refusal, args, kind, shape, statics::is_inert};
use gx_ir::effect::{Effect, KeptChoice, KeywordAct};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Library};
use gx_ir::players::{ForEach, Seats};

/// The first binding number of a chosen player: past every loop's.
const FIRST: usize = 128;

/// A result number at or above this is not read by a later instruction.
pub(super) const UNUSED: u64 = 0x8000_0000;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The operation of the `Effect` instruction `i`, when it is a `k`.
fn op<'a>(i: &'a Value, k: &str) -> Option<&'a Value> {
    let o = args(i).get("operation")?;
    (kind(i) == Some("Effect") && kind(o) == Some(k)).then(|| args(o))
}

/// The words for a choice of a value: by a player, and by chance.
const CHOICES: [&str; 2] = ["ChooseValue", "ChooseAtRandom"];

/// Whether instruction `i` chooses a player.
fn chooses_player(i: &Value) -> bool {
    let of = |k: &&str| op(i, k).is_some_and(|a| at(a, "kind").str() == Some("Player"));
    CHOICES.iter().any(of)
}

/// The players of a `ChooseAtRandom` of a player with arguments `a`.
fn at_random(a: &Value) -> Option<&Value> {
    match a.get("options")?.arr()? {
        [o] if kind(o) == Some("Players") => Some(args(o)),
        _ => None,
    }
}

/// The chooser and the players of a `ChooseValue` of a player with arguments `a`.
fn choice(a: &Value) -> Option<(&Value, &Value)> {
    let (who, t) = (a.get("choosers")?, a.get("terms")?);
    let n = t.get("count")?.get("Exactly")?;
    let [o] = t.get("options")?.arr()? else {
        return None;
    };
    let plain = ["except", "ordered", "random", "secret", "unchosen"];
    (kind(who) == Some("One")
        && kind(n) == Some("Constant")
        && args(n).int() == Some(1)
        && kind(o) == Some("Players")
        && plain.iter().all(|k| t.get(k).is_none_or(is_inert)))
    .then(|| (args(who), args(o)))
}

/// `v` with "the chosen player" as the player `to`, up to the next choice of one in
/// each list of instructions: from there the text means that one.
fn named(v: &Value, to: &Value) -> Value {
    match v {
        _ if kind(v) == Some("Chosen") && is_inert(args(v)) => to.clone(),
        Value::Arr(xs) => {
            let next = xs.iter().position(chooses_player).unwrap_or(xs.len());
            let each = xs.iter().enumerate();
            Value::Arr(
                each.map(|(i, x)| if i < next { named(x, to) } else { x.clone() })
                    .collect(),
            )
        }
        Value::Obj(kv) => Value::Obj(kv.iter().map(|(k, x)| (k.clone(), named(x, to))).collect()),
        _ => v.clone(),
    }
}

/// Whether `v` names the chosen player outside the instructions that follow a choice of one: the
/// player its permanent keeps.
fn names_kept(v: &Value) -> bool {
    match v {
        _ if kind(v) == Some("Chosen") && is_inert(args(v)) => true,
        Value::Arr(xs) => xs.iter().take_while(|x| !chooses_player(x)).any(names_kept),
        Value::Obj(kv) => kv.iter().any(|(_, x)| names_kept(x)),
        _ => false,
    }
}

/// Whether `v` holds "as this enters, choose a player" (CR 614.1c, 614.12).
fn keeps_one(v: &Value) -> bool {
    match v {
        _ if kind(v) == Some("Replacement") => {
            let body = args(v).get("body").and_then(|b| b.get("instructions"));
            at(args(v), "active").str() == Some("SourceEntering")
                && body
                    .and_then(Value::arr)
                    .is_some_and(|b| b.iter().any(chooses_player))
        }
        Value::Arr(xs) => xs.iter().any(keeps_one),
        Value::Obj(kv) => kv.iter().any(|(_, x)| keeps_one(x)),
        _ => false,
    }
}

/// Whether the triggered ability `a` ends with a choice of a kind `of` names, which its source keeps
/// for its other abilities (CR 607.2d).
fn keeps_last(a: &Value, of: &[&str]) -> bool {
    match kind(a) {
        Some("WithPresentation") => args(a).get("ability").is_some_and(|x| keeps_last(x, of)),
        Some("Triggered") => {
            let ins = args(a).get("body").and_then(|b| b.get("instructions"));
            let last = ins.and_then(Value::arr).and_then(<[Value]>::last);
            let kind = last
                .and_then(|x| op(x, "ChooseValue"))
                .map(|o| at(o, "kind"));
            kind.and_then(Value::str).is_some_and(|k| of.contains(&k))
        }
        _ => false,
    }
}

/// Refuses a face of abilities `abs` that names the player it keeps and chooses none, as it enters or
/// at the end of a triggered ability (CR 607.2d): nobody would ever be that player. So does one whose
/// static reads a value a triggered ability chose that its source does not keep.
pub(crate) fn check_face(abs: &[Value]) -> Result<(), Refusal> {
    let keeps = |of: &[&str]| abs.iter().any(|a| keeps_last(a, of));
    if abs.iter().any(names_kept) && !abs.iter().any(keeps_one) && !keeps(&["Player"]) {
        return Err("shape:chosen player kept".into());
    }
    // CR 607.2d: what a triggered ability chose before its end stays with that ability; a static reads
    // the permanent's own.
    let by_trigger = |a: &Value| kind(a) == Some("Triggered") && holds(a, "ChooseValue");
    let by_entry = |a: &Value| kind(a) == Some("Replacement") && holds(a, "ChooseValue");
    let read = |a: &Value| kind(a) == Some("Static") && holds(a, "Chosen");
    if abs.iter().any(by_trigger)
        && abs.iter().any(read)
        && !abs.iter().any(by_entry)
        && !keeps(&["Player", "CardName"])
    {
        return Err("shape:choice of a triggered ability kept".into());
    }
    Ok(())
}

/// Whether a node of kind `k` is under `v`, at any depth.
fn holds(v: &Value, k: &str) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| holds(x, k)),
        Value::Obj(kv) => kind(v) == Some(k) || kv.iter().any(|(_, x)| holds(x, k)),
        _ => false,
    }
}

/// The operations whose acting player [`rest`] lets the controller pick.
const BY_ONE_OF: [&str; 4] = [
    "ChooseObjects",
    "CreateContinuousEffect",
    "Move",
    "SeparatePiles",
];

/// The sets of the `OneOf`s in `v`, in the order they are met.
fn one_ofs<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    match v {
        _ if kind(v) == Some("OneOf") => out.push(args(v)),
        Value::Arr(xs) => xs.iter().for_each(|x| one_ofs(x, out)),
        Value::Obj(kv) => kv.iter().for_each(|(_, x)| one_ofs(x, out)),
        _ => {}
    }
}

/// `v` with its `OneOf` as the player `to`.
fn one_as(v: &Value, to: &Value) -> Value {
    match v {
        _ if kind(v) == Some("OneOf") => to.clone(),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| one_as(x, to)).collect()),
        Value::Obj(kv) => Value::Obj(kv.iter().map(|(k, x)| (k.clone(), one_as(x, to))).collect()),
        _ => v.clone(),
    }
}

fn every_player() -> Value {
    Value::Obj(vec![("kind".into(), Value::Str("All".into()))])
}

/// What the `Matching` with arguments `m` asks of a player, and the number it binds them to.
fn asked(m: &Value) -> Result<(u8, Cond), Refusal> {
    crate::lower::statics::check_keys(m, &["binding", "condition"])?;
    let who = super::binding(at(m, "binding"))?;
    Ok((who, crate::lower::flow::condition(at(m, "condition"))?))
}

/// The choice of one of `from` by `chooser`, or by chance (`None`), bound to `binding`.
fn pick(chooser: Option<PlayerRef>, from: &Value, binding: u8) -> Result<Effect, Refusal> {
    let (from, only) = match super::matching(from) {
        Some((outer, m)) => (outer.clone(), Some(m)),
        None if kind(from) == Some("Matching") => (every_player(), Some(args(from))),
        None => (from.clone(), None),
    };
    let only = only.map(asked).transpose()?;
    // Wrong lowering (scenario mutant): any of the players may be chosen.
    let only = only.filter(|_| !crate::toggle::on("chosen-player-is-any"));
    let from = match player_set(&from)? {
        s @ (PlayerSet::All | PlayerSet::Opponents(_)) => s,
        _ => return Err("shape:chosen player set".into()),
    };
    Ok(Effect::KeywordAct(Box::new(KeywordAct::ChosePlayer {
        binding,
        chooser: chooser.unwrap_or(PlayerRef::You),
        from,
        only,
        at_random: chooser.is_none(),
        gains: None,
    })))
}

/// The source keeps the choice `k` for its other abilities (CR 607.2d).
pub(crate) fn keep(k: KeptChoice) -> Effect {
    Effect::KeywordAct(Box::new(KeywordAct::KeepChosen(k)))
}

/// The choice `first` with what it is for, when the one thing done with the chosen player (`next`) is that
/// they gain control of a permanent, or that cards come onto the battlefield under their control (CR 608.2d).
/// Only the instruction that chooses names the player, so none after it reads the choice ([`rest`]).
fn made_for(first: &mut Effect, next: Option<&Effect>) {
    let Effect::KeywordAct(k) = first else {
        return;
    };
    let KeywordAct::ChosePlayer { binding, gains, .. } = &mut **k else {
        return;
    };
    let by = PlayerRef::Bound(*binding);
    *gains = match next {
        Some(Effect::GainControlThen(p, on @ (ObjRef::Source | ObjRef::Target(_)), _))
            if *p == by =>
        {
            Some(ObjSet::One(*on))
        }
        Some(Effect::Library(l)) => match &**l {
            Library::Put {
                from: Chosen::Set(s),
                controller,
                ..
            } if *controller == by => Some(s.clone()),
            _ => None,
        },
        _ => None,
    };
}

/// The player `v` names, and before that the controller's choice when it is one of a set (CR 608.2d):
/// the choice is the effect `base` of the body.
pub(crate) fn one_of(v: &Value, base: usize) -> Result<(Option<Effect>, PlayerRef), Refusal> {
    if kind(v) != Some("OneOf") || kind(args(v)) == Some("One") {
        return Ok((None, player_ref(v)?));
    }
    let binding = u8::try_from(FIRST + base).map_err(|_| shape("chosen player"))?;
    let first = pick(Some(PlayerRef::You), args(v), binding)?;
    Ok((Some(first), PlayerRef::Bound(binding)))
}

/// The effects of a `GiveControl` with arguments `a`: control of the source or of one target goes to
/// one player for good (CR 613.1b, 611.2a), picked by the controller from a set (CR 608.2d).
fn given(a: &Value, binding: u8) -> Result<Vec<Effect>, Refusal> {
    crate::lower::statics::check_keys(a, &["objects", "players", "until"])
        .map_err(|_| shape("give control"))?;
    if !at(a, "until").is_null() {
        return Err(shape("give control until"));
    }
    let (objects, players) = (at(a, "objects"), at(a, "players"));
    let object = match kind(objects) {
        Some("One") => obj_ref(args(objects))?,
        _ => return Err(shape("give control of a set")),
    };
    if !matches!(object, ObjRef::Source | ObjRef::Target(_)) {
        return Err(shape("give control object"));
    }
    let (first, to) = match kind(players) {
        Some("One") => (None, player_ref(args(players))?),
        _ => (
            Some(pick(Some(PlayerRef::You), players, binding)?),
            PlayerRef::Bound(binding),
        ),
    };
    let gain = Effect::GainControlThen(to, object, Vec::new());
    Ok(first.into_iter().chain([gain]).collect())
}

/// [`given`] with the trigger behind it: "when they do" waits for a player who really gains control
/// (CR 603.12, 608.2c). `a`: a `WithReflexive`'s arguments.
fn given_then(a: &Value, binding: u8) -> Result<Vec<Effect>, Refusal> {
    let mut out = given(args(at(a, "action")), binding)?;
    if let Some(Effect::GainControlThen(_, _, then)) = out.last_mut() {
        let put = crate::lower::lanes::m1_t12::program(at(a, "body"))?;
        // Wrong compile (scenario mutant `GivenWhenUntested`): put though nobody gained control.
        if crate::toggle::on("given-when-untested") {
            out.push(put);
        } else {
            then.push(put);
        }
    }
    Ok(out)
}

/// What `f` finds, with nothing it read credited: a look at the text, not its lowering.
fn look<R>(f: impl FnOnce() -> R) -> Option<R> {
    let mut out = None;
    crate::fields::attempt(|| {
        out = Some(f());
        None::<()>
    });
    out
}

/// The effects of the instructions from `ins[i]`, which land at index `base` of the
/// body, when `ins[i]` chooses a player or is done by one its controller chooses.
pub(crate) fn rest(ins: &[Value], i: usize, base: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    let inst = ins.get(i)?;
    let binding = u8::try_from(FIRST + base).ok()?;
    let bound = crate::json::parse(format!(r#"{{"kind":"Bound","args":{binding}}}"#).as_bytes());
    let bound = bound.ok()?;
    // Lowers `copy`, the instructions from `ins[from]` with the player named.
    let go = |first: Result<Vec<Effect>, Refusal>, from: usize, copy: Value| {
        let mut out = first?;
        let since = crate::fields::mark();
        let list = copy.arr().unwrap_or(&[]);
        out.extend(crate::lower::ability::instructions_at(
            list,
            base + out.len(),
        )?);
        for (o, c) in ins[from..].iter().zip(list) {
            crate::fields::read_rewritten(since, o, c);
        }
        if look(|| chooses_player(inst)) == Some(false)
            && let [first, rest @ ..] = &mut out[..]
        {
            made_for(first, rest.first());
        }
        Ok(out)
    };
    if look(|| chooses_player(inst))? {
        return crate::fields::attempt(|| {
            let (who, from) = match op(inst, "ChooseAtRandom") {
                Some(a) => (None, at_random(a)?),
                None => choice(op(inst, "ChooseValue")?).map(|(w, from)| (Some(w), from))?,
            };
            // No later instruction reads the choice by its number.
            args(inst).get("result")?.uint().filter(|&r| r >= UNUSED)?;
            let who = who.map(player_ref).transpose();
            let first = who.and_then(|w| pick(w, from, binding));
            // CR 607.2d: a choice that ends its text is made for the other abilities of its source.
            if i + 1 == ins.len() {
                let by = PlayerRef::Bound(binding);
                return Some(first.map(|e| vec![e, keep(KeptChoice::Player(by))]));
            }
            let copy = look(|| named(&Value::Arr(ins[i + 1..].to_vec()), &bound))?;
            Some(go(first.map(|e| vec![e]), i + 1, copy))
        });
    }
    if look(|| op(inst, "GiveControl").is_some())? {
        let first = given(op(inst, "GiveControl")?, binding);
        return Some(go(first, i + 1, Value::Arr(ins[i + 1..].to_vec())));
    }
    let gives = |a: &Value| {
        kind(at(a, "action")) == Some("GiveControl") && at(a, "when").str() == Some("YouDo")
    };
    if look(|| op(inst, "WithReflexive").is_some_and(gives))? {
        let first = given_then(op(inst, "WithReflexive").filter(|a| gives(a))?, binding);
        return Some(go(first, i + 1, Value::Arr(ins[i + 1..].to_vec())));
    }
    let set = look(|| {
        let mut sets = Vec::new();
        BY_ONE_OF.iter().find_map(|k| op(inst, k))?;
        // CR 608.2c: who chooses a pile is named with the piles made (`lanes::pick_set`).
        if op(inst, "SeparatePiles").is_some_and(|a| kind(at(a, "chooser")) == Some("OneOf")) {
            return None;
        }
        one_ofs(inst, &mut sets);
        <[&Value; 1]>::try_from(sets).ok().map(|[s]| s)
    })??;
    let (first, by) = if look(|| kind(set) == Some("One"))? {
        (Ok(Vec::new()), args(set).clone())
    } else {
        (
            pick(Some(PlayerRef::You), set, binding).map(|e| vec![e]),
            bound,
        )
    };
    let mut list = ins[i..].to_vec();
    list[0] = look(|| one_as(inst, &by))?;
    Some(go(first, i, Value::Arr(list)))
}

/// The source or a target goes to the player who is ahead of all the others, for good (CR 613.1b,
/// 611.2a, 608.2h): each player is asked whether they have more than each other player, and the one
/// who has gains it. On a tie nobody has the most, and nothing happens: every such text asks first
/// that there is no tie.
pub(in crate::lower) fn most_gains(a: &Value) -> Option<Result<Effect, Refusal>> {
    let [ch] = a.get("changes")?.arr()? else {
        return None;
    };
    let to = args(ch);
    if kind(ch) != Some("SetController") || kind(to) != Some("Extreme") {
        return None;
    }
    let who = super::binding(&Value::Int(i64::from(MOST)));
    Some(who.and_then(|b| {
        let x = args(to);
        crate::lower::statics::check_keys(x, &["highest", "number", "players"])?;
        if !matches!(x.get("highest"), Some(Value::Bool(true)))
            || x.get("players").and_then(kind) != Some("All")
        {
            return Err(shape("control to the player with the most"));
        }
        let by = super::who::measure_named(x.get("number").unwrap_or(&Value::Null))?;
        let bound = Value::Obj(vec![
            ("kind".into(), Value::Str("Bound".into())),
            ("args".into(), Value::Int(i64::from(MOST))),
        ]);
        let one = super::who::renamed(a, to, &bound);
        let since = crate::fields::mark();
        let gain = crate::lower::effects::chosen_gains(&one)
            .ok_or_else(|| shape("control to the player with the most"))??;
        crate::fields::read_rewritten(since, a, &one);
        // Scoped wrong compile (CR 102.1): each player gains it in turn, so the last one keeps it.
        let cond = if crate::toggle::on("the-most-gains-is-the-last-player") {
            Cond::All(Vec::new())
        } else {
            Cond::Leads(PlayerRef::Bound(b), by)
        };
        Ok(Effect::ForEachPlayer(Box::new(ForEach {
            binding: b,
            seats: Seats::All,
            body: vec![Effect::If {
                cond,
                then: vec![gain],
                otherwise: Vec::new(),
            }],
        })))
    }))
}

/// The binding of the loop of [`most_gains`]: past every loop's of the release.
const MOST: u8 = 127;
