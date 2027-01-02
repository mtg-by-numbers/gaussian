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
use crate::lower::{Refusal, any_node, args, holds, kind, shape, statics::is_inert};
use gx_ir::ability::Ability;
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

/// The chooser (`None` when chosen at random) and the players of a `ChooseValue` of a player with
/// arguments `a`.
fn choice(a: &Value) -> Option<(Option<&Value>, &Value)> {
    let (who, t) = (a.get("choosers")?, a.get("terms")?);
    let n = t.get("count")?.get("Exactly")?;
    let [o] = t.get("options")?.arr()? else {
        return None;
    };
    let random = matches!(t.get("random"), Some(Value::Bool(true)));
    let plain = ["except", "ordered", "secret", "unchosen"];
    (kind(who) == Some("One")
        && kind(n) == Some("Constant")
        && args(n).int() == Some(1)
        && kind(o) == Some("Players")
        && plain.iter().all(|k| t.get(k).is_none_or(is_inert)))
    .then(|| ((!random).then(|| args(who)), args(o)))
}

/// The `Named` player ordinal referenced with result `r` in `v`, when every such node shares one
/// ordinal.
fn named_ordinal(v: &Value, r: u64, out: &mut Option<Option<u64>>) {
    match v {
        _ if kind(v) == Some("Named") => {
            if args(v).get("result").and_then(Value::uint) == Some(r) {
                let idx = args(v).get("index").and_then(Value::uint);
                match (out.as_ref(), idx) {
                    (None, Some(k)) => *out = Some(Some(k)),
                    (Some(Some(prev)), Some(k)) if *prev == k => {}
                    _ => *out = Some(None),
                }
            }
        }
        Value::Arr(xs) => xs.iter().for_each(|x| named_ordinal(x, r, out)),
        Value::Obj(kv) => kv.iter().for_each(|(_, x)| named_ordinal(x, r, out)),
        _ => {}
    }
}

/// `v` with every `Named { index: ord, .. }` replaced by `to`.
fn rename_named(v: &Value, ord: u64, to: &Value) -> Value {
    match v {
        _ if kind(v) == Some("Named")
            && args(v).get("index").and_then(Value::uint) == Some(ord) =>
        {
            to.clone()
        }
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| rename_named(x, ord, to)).collect()),
        Value::Obj(kv) => Value::Obj(
            kv.iter()
                .map(|(k, x)| (k.clone(), rename_named(x, ord, to)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// Reads the two words of each `Named { index: ord, result }` in `v` that [`rename_named`] took for the
/// player just chosen: `index` says which choice, and `result` from which step on it is known, so a step
/// before that choice (`res`) names something else and stays unread (CR 608.2c, 608.2d).
fn read_named(v: &Value, ord: u64, res: u64) {
    match v {
        _ if kind(v) == Some("Named") => {
            let named = look(|| {
                let is = |k: &str| args(v).get(k).and_then(Value::uint);
                is("index") == Some(ord) && is("result").is_some_and(|r| r >= res)
            });
            if named == Some(true) {
                let _ = (args(v).get("index"), args(v).get("result"));
            }
        }
        Value::Arr(xs) => xs.iter().for_each(|x| read_named(x, ord, res)),
        Value::Obj(kv) => kv.iter().for_each(|(_, x)| read_named(x, ord, res)),
        _ => {}
    }
}

/// Whether instruction `i` chooses a recipient (a player or a planeswalker they control).
fn chooses_recipient(i: &Value) -> bool {
    op(i, "ChooseValue").is_some_and(|a| at(a, "kind").str() == Some("Recipient"))
}

/// `v` with "the chosen player" as the player `to`, up to the next choice of one in
/// each list of instructions: from there the text means that one. A recipient choice reads the
/// chosen player itself, and instructions after it read the chosen recipient instead.
fn named(v: &Value, to: &Value) -> Value {
    match v {
        _ if kind(v) == Some("Chosen") && is_inert(args(v)) => to.clone(),
        Value::Arr(xs) => {
            let mut stop = xs.len();
            for (i, x) in xs.iter().enumerate() {
                if chooses_player(x) {
                    stop = i;
                    break;
                }
                if chooses_recipient(x) {
                    stop = i + 1;
                    break;
                }
            }
            let each = xs.iter().enumerate();
            Value::Arr(
                each.map(|(i, x)| if i < stop { named(x, to) } else { x.clone() })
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
        _ if kind(v) == Some("Chosen") && is_inert(args(v)) || is_kept(v) => true,
        Value::Arr(xs) => xs
            .iter()
            .take_while(|x| !chooses_player(x) && !chooses_recipient(x))
            .any(names_kept),
        Value::Obj(kv) => kv.iter().any(|(_, x)| names_kept(x)),
        _ => false,
    }
}

/// Whether `v` is the set of the one player who was chosen earlier for the source (CR 607.2d): each of whom it
/// is true that they are the choice.
pub(crate) fn is_kept(v: &Value) -> bool {
    let (m, c) = (args(v), at(args(v), "condition"));
    kind(v) == Some("Matching")
        && kind(c) == Some("ValueChosenIs")
        && kind(args(c)) == Some("Bound")
        && args(args(c)).int() == at(m, "binding").int()
}

/// Whether `v` is the object that an ability of the source chose earlier and its source keeps (CR 607.2d).
pub(crate) fn is_kept_object(v: &Value) -> bool {
    let a = args(v);
    kind(v) == Some("Earlier")
        && at(a, "what").str() == Some("Selected")
        && ["by", "filter", "measure", "result"]
            .iter()
            .all(|k| a.get(k).is_none_or(is_inert))
}

/// Has the source of a face that names the object it keeps (abilities `abs`) keep the one that its one pick of a
/// triggered ability chose (CR 607.2d). A face with no such pick, or with two, does not say which is meant.
pub(crate) fn keep_object(abilities: &mut [Ability], abs: &[Value]) -> Result<(), Refusal> {
    let named = |v: &Value| kind(v) == Some("InSet") && is_kept_object(args(v));
    if !abs.iter().any(|a| any_node(a, &named)) {
        return Ok(());
    }
    let pick = |e: &Effect| matches!(e, Effect::ChoosePermanent(PlayerRef::You, _));
    let mut bodies = abilities.iter_mut().filter_map(|a| match a {
        Ability::Triggered { body, .. } if body.effects.iter().any(pick) => Some(body),
        _ => None,
    });
    if let (Some(body), None) = (bodies.next(), bodies.next())
        && let Some(i) = body.effects.iter().position(pick)
        && !body.effects[i + 1..].iter().any(pick)
    {
        body.effects.insert(i + 1, keep(KeptChoice::Object));
        return Ok(());
    }
    Err(shape("chosen object kept"))
}

/// Whether `v` holds "as this enters, choose a player" (CR 614.1c, 614.12), or as it transforms (CR 701.27i).
fn keeps_one(v: &Value) -> bool {
    match v {
        _ if kind(v) == Some("Replacement") => {
            let body = args(v).get("body").and_then(|b| b.get("instructions"));
            at(args(v), "active").str() == Some("SourceEntering")
                && body
                    .and_then(Value::arr)
                    .is_some_and(|b| b.iter().any(chooses_player))
        }
        _ if kind(v) == Some("Term") => at(args(v), "form").str() == Some("ChooseAPlayer"),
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

/// The binding of a `ThoseWho` exclusion filter (`pick` on `Intersection([OthersThan, OthersThan])`).
const EXCLUDE: u8 = 126;

/// The choice of one of `from` by `chooser`, or by chance (`None`), bound to `binding`.
fn pick(chooser: Option<PlayerRef>, from: &Value, binding: u8) -> Result<Effect, Refusal> {
    if kind(from) == Some("Intersection")
        && let Some([a, b]) = args(from).arr()
        && kind(a) == Some("OthersThan")
        && kind(b) == Some("OthersThan")
    {
        let (p1, p2) = (player_ref(args(a))?, player_ref(args(b))?);
        let cond = Cond::All(vec![
            Cond::Not(Box::new(Cond::SamePlayer(PlayerRef::Bound(EXCLUDE), p1))),
            Cond::Not(Box::new(Cond::SamePlayer(PlayerRef::Bound(EXCLUDE), p2))),
        ]);
        let only = (!crate::toggle::on("chosen-player-is-any")).then_some((EXCLUDE, cond));
        return Ok(Effect::KeywordAct(Box::new(KeywordAct::ChosePlayer {
            binding,
            chooser: chooser.unwrap_or(PlayerRef::You),
            from: PlayerSet::All,
            only,
            at_random: chooser.is_none(),
            gains: None,
        })));
    }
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

/// The player `p` when `a` is `ChooseValue(Recipient)` by the controller choosing one of `p` or a
/// planeswalker controlled by `p` (CR 608.2d).
fn recipient_player(a: &Value) -> Option<Result<PlayerRef, Refusal>> {
    let (who, t) = (a.get("choosers")?, a.get("terms")?);
    let n = t.get("count")?.get("Exactly")?;
    let [o] = t.get("options")?.arr()? else {
        return None;
    };
    let plain = ["except", "ordered", "random", "secret", "unchosen"];
    if kind(who) != Some("One")
        || kind(args(who)) != Some("AbilityController")
        || kind(n) != Some("Constant")
        || args(n).int() != Some(1)
        || kind(o) != Some("Recipients")
        || !plain.iter().all(|k| t.get(k).is_none_or(is_inert))
    {
        return None;
    }
    let u = args(o);
    let [pl, obj] = (kind(u) == Some("Union")).then(|| args(u).arr())?? else {
        return None;
    };
    if kind(pl) != Some("Players") || kind(args(pl)) != Some("One") || kind(obj) != Some("Objects")
    {
        return None;
    }
    let z = args(obj);
    if kind(z) != Some("Zone")
        || at(args(z), "kind").str() != Some("Permanent")
        || at(at(args(z), "scope"), "Shared").str() != Some("Battlefield")
    {
        return None;
    }
    let f = at(args(z), "filter");
    let [pw, ctl] = (kind(f) == Some("AllOf")).then(|| args(f).arr())?? else {
        return None;
    };
    let ok = kind(pw) == Some("CardType")
        && args(pw).str() == Some("Planeswalker")
        && kind(ctl) == Some("ControlledBy")
        && kind(args(ctl)) == Some("One")
        && args(args(ctl)) == args(args(pl));
    ok.then(|| player_ref(args(args(pl))))
}

/// Lowers `(ChooseValue(Recipient), DealDamage(Chosen))` to one damage effect on
/// [`gx_ir::effect::Recipient::PlayerOrPlaneswalker`] (CR 608.2d).
fn recipient_damage(ins: &[Value], i: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    let pick_op = op(ins.get(i)?, "ChooseValue")?;
    if at(pick_op, "kind").str() != Some("Recipient") {
        return None;
    }
    let dmg_op = op(ins.get(i + 1)?, "DealDamage")?;
    let rec = dmg_op.get("recipients")?;
    if kind(rec) != Some("Chosen") || !is_inert(args(rec)) {
        return None;
    }
    if args(ins.get(i)?).get("result").and_then(Value::uint)? < UNUSED {
        return None;
    }
    let who = recipient_player(pick_op)?;
    Some((|| {
        let p = who?;
        if !dmg_op.get("additional").is_none_or(is_inert)
            || !dmg_op.get("rider").is_none_or(is_inert)
        {
            return Err(shape("recipient damage"));
        }
        let source = obj_ref(at(dmg_op, "source"))?;
        let amount = crate::lower::filter::number(at(dmg_op, "amount"))?;
        let preventable = match dmg_op.get("preventable") {
            None | Some(Value::Bool(true)) => true,
            Some(Value::Bool(false)) => false,
            _ => return Err(shape("recipient damage preventable")),
        };
        let to = gx_ir::effect::Recipient::PlayerOrPlaneswalker(p);
        let eff = match source {
            ObjRef::Source => Effect::Damage { to, amount },
            source => Effect::DamageFrom { source, to, amount },
        };
        let eff = if preventable {
            eff
        } else {
            Effect::Unpreventable(Box::new(eff))
        };
        Ok(vec![eff])
    })())
}

/// Lowers `ins[i..]` when `ins[i]` chooses a player (CR 608.2d, 607.2d).
fn player_choice(
    ins: &[Value],
    i: usize,
    base: usize,
    binding: u8,
    bound: &Value,
) -> Option<Result<Vec<Effect>, Refusal>> {
    let inst = ins.get(i)?;
    let (who, from) = match op(inst, "ChooseAtRandom") {
        Some(a) => (None, at_random(a)?),
        None => choice(op(inst, "ChooseValue")?)?,
    };
    let res = args(inst).get("result")?.uint()?;
    let who = who.map(player_ref).transpose();
    let first = who.and_then(|w| pick(w, from, binding));
    // CR 607.2d: a choice that ends its text is made for the other abilities of its source.
    if res >= UNUSED && i + 1 == ins.len() {
        let by = PlayerRef::Bound(binding);
        return Some(first.map(|e| vec![e, keep(KeptChoice::Player(by))]));
    }
    let tail = Value::Arr(ins[i + 1..].to_vec());
    let mut ord = None;
    let copy = if res >= UNUSED {
        look(|| named(&tail, bound))?
    } else {
        let mut found = None;
        look(|| named_ordinal(&tail, res, &mut found));
        let k = found??;
        ord = Some(k);
        look(|| rename_named(&tail, k, bound))?
    };
    let first = first.map(|e| vec![e]);
    let out = lower_tail(ins, i + 1, base, first, copy, false);
    if let (Ok(_), Some(k)) = (&out, ord) {
        ins[i + 1..].iter().for_each(|x| read_named(x, k, res));
    }
    Some(out)
}

/// Lowers `copy` (rewritten from `ins[from..]`) after `first`, crediting rewritten fields.
fn lower_tail(
    ins: &[Value],
    from: usize,
    base: usize,
    first: Result<Vec<Effect>, Refusal>,
    copy: Value,
    check_made: bool,
) -> Result<Vec<Effect>, Refusal> {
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
    if check_made && let [first, rest @ ..] = &mut out[..] {
        made_for(first, rest.first());
    }
    Ok(out)
}

/// The effects of the instructions from `ins[i]`, which land at index `base` of the
/// body, when `ins[i]` chooses a player or is done by one its controller chooses.
pub(crate) fn rest(ins: &[Value], i: usize, base: usize) -> Option<Result<Vec<Effect>, Refusal>> {
    let inst = ins.get(i)?;
    if look(|| chooses_recipient(inst)) == Some(true)
        && let Some(first) = crate::fields::attempt(|| recipient_damage(ins, i))
    {
        return Some((|| {
            let mut out = first?;
            out.extend(crate::lower::ability::instructions_at(
                &ins[i + 2..],
                base + out.len(),
            )?);
            Ok(out)
        })());
    }
    let binding = u8::try_from(FIRST + base).ok()?;
    let bound = crate::json::parse(format!(r#"{{"kind":"Bound","args":{binding}}}"#).as_bytes());
    let bound = bound.ok()?;
    if look(|| chooses_player(inst))? {
        return crate::fields::attempt(|| player_choice(ins, i, base, binding, &bound));
    }
    if look(|| op(inst, "GiveControl").is_some())? {
        let first = given(op(inst, "GiveControl")?, binding);
        return Some(lower_tail(
            ins,
            i + 1,
            base,
            first,
            Value::Arr(ins[i + 1..].to_vec()),
            true,
        ));
    }
    let gives = |a: &Value| {
        kind(at(a, "action")) == Some("GiveControl") && at(a, "when").str() == Some("YouDo")
    };
    if look(|| op(inst, "WithReflexive").is_some_and(gives))? {
        let first = given_then(op(inst, "WithReflexive").filter(|a| gives(a))?, binding);
        return Some(lower_tail(
            ins,
            i + 1,
            base,
            first,
            Value::Arr(ins[i + 1..].to_vec()),
            true,
        ));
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
    Some(lower_tail(ins, i, base, first, Value::Arr(list), true))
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
