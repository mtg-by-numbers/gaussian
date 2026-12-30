//! `gx-front::lower::attach`: "attach" as an instruction (CR 701.3a), outside
//! equip's own ability (`mech`, CR 702.6a).
//!
//! | `Operation::Attach` | Lowers to |
//! |---|---|
//! | `attachments: One(r)`, `host: h` | `Effect::Attach { what: r, to: h }` |
//! | `attachments` of any other set (`Targets(i)`, `Created(i)`, a battlefield set) | the same for each of its objects (`each_object`) |
//! | `ChooseObjects { player: you \| ControllerOf(..), objects: battlefield set, count: AsManyAsCan 1 }`, then `Attach { attachments: One(Source \| Target(i)), host: Result(choice) }` | `Effect::AttachToChosen { what, player, set }`: one pick list, no target (CR 608.2d, 115.10) |
//! | `CreateTokens` (one token, result `r`), `ChooseObjects { player: you, objects: Created(r), count: AsManyAsCan 1 }`, `Attach { attachments: One(Source), host: Result(choice) }` | `Effect::CreateTokenAndAttach` (CR 701.3a, 111.1) |
//! | the same choice among `Created(i)`, and `attachments: One(EventSubject)` | the same: "attach it to the token", of several tokens to one of them (CR 111.1, 608.2c) |
//! | `AttachChosen { attachments: battlefield set, count, hosts }` | `KeywordAct::AttachChosen`: the things are picked as it resolves (CR 608.2d) |
//! | `PayCost(PlayerAction(ChooseObjects(you, one, battlefield set)))`, then `If(PaymentChosen)` of `AttachChosen` to the choice and nothing otherwise | the same with a host picked first: the parser spells "choose a creature" as a payment made by choosing |
//! | `AttachEach { .., each_host: true, hosts: Objects(s) }` | the same for each object of `s`, a choice for each |
//! | `AttachEach { attachments: One(r), hosts: Players(One(p)) }` | `Effect::AttachToPlayer(r, p)` |
//! | `AttachEach { attachments: s, count: AnyNumber, hosts: Objects(h) }`, not `each_host` | for each object of `s`, "you may" `AttachToChosen` among `h` |
//! | `attachments: One(EventSubject)` or `host: EventSubject`, in a zone-change trigger's body | `ObjRef::EventSubject` (CR 603.2, 608.2h) |
//!
//! An Equipment that attaches itself to a creature of yours as it enters, one
//! that attaches to each creature of yours that enters, and an Aura moved
//! onto a target creature. Refused by name: the event's
//! object outside a zone-change trigger (`shape:attach event object`), and a
//! host the object references do not name (a returned object keeps its
//! `ObjectRef` refusal).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{obj_ref, player_ref, player_set, set};
use super::lanes::m1_thisway::with;
use super::{Refusal, args, constant, empty, kind, shape};
use crate::json::Value;
use gx_ir::effect::{AttachHost, Effect, KeywordAct};
use gx_ir::filter::{ObjRef, ObjSet, PlayerSet, Zone};

/// `Operation::Attach`, `AttachChosen` or `AttachEach` as an instruction; `None` for any other operation.
pub fn effect(k: &str, a: &Value) -> Option<Result<Effect, Refusal>> {
    match k {
        "Attach" => Some(attach(a)),
        "AttachChosen" => Some(host(field(a, "hosts")).and_then(|h| attach_chosen(a, h))),
        "AttachEach" if kind(field(a, "hosts")) == Some("Players") => Some(to_player(a)),
        "AttachEach" => {
            Some(each_own(a).unwrap_or_else(|| each(a).and_then(|h| attach_chosen(a, h))))
        }
        _ => None,
    }
}

/// `AttachEach` of any number of attachments, each to a host of its own among a set: "for each of them,
/// you may attach it to a creature" is one pick of a host, or of none, for each (CR 608.2d, 608.2f).
fn each_own(a: &Value) -> Option<Result<Effect, Refusal>> {
    let hosts = field(a, "hosts");
    let own = field(a, "each_host") != &Value::Bool(true)
        && field(a, "count").str() == Some("AnyNumber")
        && kind(hosts) == Some("Objects");
    own.then(|| {
        let PlayerSet::One(player) = player_set(field(a, "actor"))? else {
            return Err(shape("attach actor"));
        };
        let set = permanents(set(args(hosts))?)?;
        permanents(self::set(field(a, "attachments"))?)?;
        super::each_object::for_each_set(
            super::each_object::fresh_binding()?,
            field(a, "attachments"),
            true,
            |what| {
                let set = set.clone();
                let one = Effect::AttachToChosen { what, player, set };
                Ok(vec![Effect::May(vec![one])])
            },
        )
    })
}

/// `AttachEach` of one Aura to one player (CR 701.3a, 303.4b): there is nothing to choose.
fn to_player(a: &Value) -> Result<Effect, Refusal> {
    super::statics::check_keys(a, &["actor", "attachments", "hosts"])
        .map_err(|_| shape("attach to a player"))?;
    let (what, host) = (field(a, "attachments"), args(field(a, "hosts")));
    let (Some("One"), PlayerSet::One(to), PlayerSet::One(_)) = (
        kind(what),
        player_set(host)?,
        player_set(field(a, "actor"))?,
    ) else {
        return Err(shape("attach to a player"));
    };
    if !matches!(field(a, "each_host"), Value::Null | Value::Bool(false)) {
        return Err(shape("attach to a player"));
    }
    Ok(Effect::AttachToPlayer(object(args(what))?, to))
}

/// `AttachEach`: a choice of its own for each host. One choice of several attachments among
/// several hosts, a set that is attached with no choice, and a player as the host are not read.
fn each(a: &Value) -> Result<AttachHost, Refusal> {
    let hosts = field(a, "hosts");
    match (field(a, "each_host"), kind(hosts)) {
        (Value::Bool(true), Some("Objects")) => set(args(hosts)).map(AttachHost::Each),
        _ => Err(shape("attach each")),
    }
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `s` when it is a set of permanents anywhere on the battlefield.
fn permanents(s: ObjSet) -> Result<ObjSet, Refusal> {
    match s {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        } => Ok(s),
        _ => Err(shape("attach any set")),
    }
}

/// What the picks are attached to: one object, one of the objects just created (CR 111.1), or a
/// permanent chosen among a set.
fn host(v: &Value) -> Result<AttachHost, Refusal> {
    match kind(v) {
        Some("One") => object(args(v)).map(AttachHost::Object),
        _ => Ok(AttachHost::Among(match set(v)? {
            s @ ObjSet::Created(_) => s,
            s => permanents(s)?,
        })),
    }
}

/// `AttachChosen`'s arguments `a`: its actor picks how many the count says of the attachments.
fn attach_chosen(a: &Value, host: AttachHost) -> Result<Effect, Refusal> {
    let PlayerSet::One(player) = player_set(field(a, "actor"))? else {
        return Err(shape("attach actor"));
    };
    let count = field(a, "count");
    let n = |k: &str| {
        let v = count.get(k).filter(|v| kind(v) == Some("Constant"))?;
        args(v)
            .int()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|&n| (1..u8::MAX).contains(&n))
    };
    let picks = match (count.str(), n("Exactly"), n("UpTo")) {
        (Some("AnyNumber"), ..) => (0, u8::MAX),
        (_, Some(n), _) => (n, n),
        (_, _, Some(n)) => (0, n),
        _ => return Err(shape("attach count")),
    };
    // CR 603.12: those that go along with a reflexive trigger, or permanents anywhere.
    let what = match set(field(a, "attachments"))? {
        ObjSet::EventGroup => ObjSet::EventGroup,
        s => permanents(s)?,
    };
    Ok(Effect::KeywordAct(Box::new(KeywordAct::AttachChosen {
        what,
        player,
        picks,
        host,
    })))
}

/// The effect the instructions at `ins[at]` that choose a permanent and attach to it lower to, and
/// how many they are; `None` for any other instruction (CR 608.2d, 701.3a).
pub(super) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    token_and_attach(ins, at)
        .or_else(|| to_chosen(ins, at))
        .or_else(|| paid_choice(ins, at))
}

/// "Create a token, then attach this Equipment to it" (CR 701.3a, 111.1): the one token the
/// instruction makes, `Effect::CreateTokenAndAttach`; its controller's pick where more are made.
fn token_and_attach(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (Some(made), "CreateTokens", _) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (ca, what) = host_choice(ins, at + 1)?;
    let among = field(ca, "objects");
    let own = kind(among) == Some("Created")
        && args(among).int() == Some(made)
        && kind(field(ca, "player")) == Some("AbilityController")
        && kind(args(what)) == Some("Source");
    own.then(|| {
        let made = super::ability::effects(field(args(&ins[at]), "operation"));
        let one = made.and_then(|made| match made.as_slice() {
            // Test-only wrong lowering (docs/hld/16-scenarios.md, "Oracle
            // faces"): the token is made and nothing is attached.
            [e @ Effect::CreateTokens(_)] if crate::toggle::on("created-token-attach-dropped") => {
                Ok(e.clone())
            }
            [Effect::CreateTokens(k)] if k.count == gx_ir::value::Value::Fixed(1) => {
                Ok(Effect::CreateTokenAndAttach(k.clone()))
            }
            _ => Err(shape("create and attach")),
        });
        (3, one)
    })
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

/// "Choose a [permanent]. Attach [things] to it", the choice spelled as a payment.
fn paid_choice(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (Some(res), "PayCost", pay) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let [part] = field(field(pay, "cost"), "parts").arr()? else {
        return None;
    };
    let act = part.get("PlayerAction")?;
    let [choose] = field(field(act, "body"), "instructions").arr()? else {
        return None;
    };
    let (Some(chosen), "ChooseObjects", ch) = effect_op(choose)? else {
        return None;
    };
    let iff = ins
        .get(at + 1)
        .filter(|i| kind(i) == Some("If"))
        .map(args)?;
    let cond = field(iff, "condition");
    let [attach] = field(field(iff, "then"), "instructions").arr()? else {
        return None;
    };
    let (_, "AttachChosen", aa) = effect_op(attach)? else {
        return None;
    };
    let hosts = field(aa, "hosts");
    let to = args(args(hosts));
    let one = field(ch, "count").get("AsManyAsCan").map(constant);
    let you = |v: &Value| kind(v) == Some("AbilityController");
    (matches!(field(pay, "optional"), Value::Bool(false))
        && you(field(pay, "player"))
        && you(field(act, "player"))
        && you(field(ch, "player"))
        && empty(ch.get("constraints"))
        && one == Some(Some(1))
        && kind(cond) == Some("PaymentChosen")
        && args(cond).int() == Some(res)
        && empty(field(iff, "otherwise").get("instructions"))
        && kind(hosts) == Some("One")
        && kind(args(hosts)) == Some("Result")
        && field(to, "result").int() == Some(chosen)
        && super::before(to) == Some(false)
        && field(to, "index").int() == Some(0))
    .then(|| {
        let among = set(field(ch, "objects")).and_then(permanents);
        (
            2,
            among.and_then(|s| attach_chosen(aa, AttachHost::Among(s))),
        )
    })
}

/// The pieces of the pair at `ins[at]`: the choice's arguments and what is
/// attached.
fn host_choice(ins: &[Value], at: usize) -> Option<(&Value, &Value)> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (_, "Attach", aa) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let host = field(aa, "host");
    let what = field(aa, "attachments");
    let objects = field(ca, "objects");
    let one = field(ca, "count").get("AsManyAsCan").map(constant);
    (field(ca, "constraints")
        .arr()
        .is_some_and(<[Value]>::is_empty)
        && one == Some(Some(1))
        && (kind(objects) == Some("Created")
            || kind(objects) == Some("Zone")
                && field(args(objects), "scope")
                    .get("Shared")
                    .and_then(Value::str)
                    == Some("Battlefield"))
        && kind(what) == Some("One")
        && matches!(kind(args(what)), Some("Source" | "Target" | "EventSubject"))
        && kind(host) == Some("Result")
        && field(args(host), "result").int() == Some(res)
        && super::before(args(host)) == Some(false)
        && field(args(host), "index").int() == Some(0))
    .then_some((ca, what))
}

/// `objects` without the conjunct `CouldBeEnchantedBy(what)`: the choice of a host offers only what
/// the attached object can be attached to (CR 303.4j, 701.3a). `None` when it has no such conjunct.
fn hosts(objects: &Value, what: &Value) -> Option<Value> {
    let zone = args(objects);
    let filter = field(zone, "filter");
    let all = args(filter)
        .arr()
        .filter(|_| kind(filter) == Some("AllOf"))?;
    let said = |f: &Value| kind(f) == Some("CouldBeEnchantedBy") && args(f) == args(what);
    let rest: Vec<Value> = all.iter().filter(|f| !said(f)).cloned().collect();
    (rest.len() < all.len()).then(|| {
        with(
            objects,
            "args",
            with(zone, "filter", with(filter, "args", Value::Arr(rest))),
        )
    })
}

/// "Choose a permanent, attach this to it" at `ins[at]`, or `None`.
fn to_chosen(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (ca, what) = host_choice(ins, at)?;
    let lowered = || {
        let player = player_ref(field(ca, "player"))?;
        let objects = field(ca, "objects");
        let since = crate::fields::mark();
        let set = match hosts(objects, what) {
            Some(rest) => {
                let s = set(&rest)?;
                crate::fields::read_rewritten(since, objects, &rest);
                s
            }
            None => set(objects)?,
        };
        if !matches!(
            set,
            ObjSet::Created(_)
                | ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    ..
                }
        ) {
            return Err(shape("choose host set"));
        }
        let what = object(args(what))?;
        Ok(Effect::AttachToChosen { what, player, set })
    };
    Some((2, lowered()))
}

fn attach(a: &Value) -> Result<Effect, Refusal> {
    let what = field(a, "attachments");
    // The one card that a payment put there, named as the set of it (`pay::moved`).
    if let Some(of) = a
        .get(super::pay::moved::HOST_OF)
        .filter(|_| kind(what) == Some("One"))
    {
        let what = object(args(what))?;
        return super::each_object::for_each_set(
            super::each_object::fresh_binding()?,
            of,
            true,
            |to| {
                // Wrong lowering (scenario mutant, CR 609.1): the object put there is not attached to.
                let loose = crate::toggle::on("equipment-loose-by-the-put");
                let to = if loose { what } else { to };
                Ok(vec![Effect::Attach { what, to }])
            },
        );
    }
    let to = object(field(a, "host"))?;
    match kind(what) {
        Some("One") => object(args(what)).map(|what| Effect::Attach { what, to }),
        // CR 701.3a: each of the set, one after the other; one that cannot be attached stays (CR 701.3b).
        _ => super::each_object::for_each_set(
            super::each_object::fresh_binding()?,
            what,
            true,
            |what| Ok(vec![Effect::Attach { what, to }]),
        ),
    }
}

/// One object reference, or the trigger's event object inside the body of a
/// zone-change trigger (CR 603.2: "that creature", "it").
fn object(v: &Value) -> Result<ObjRef, Refusal> {
    if kind(v) == Some("EventSubject") {
        return if super::evsubj::in_body() {
            Ok(ObjRef::EventSubject)
        } else {
            Err(shape("attach event object"))
        };
    }
    obj_ref(v)
}
