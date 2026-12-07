//! `gx-front::lower::ability`: oracle-grammar abilities, costs, targets
//! and effect instructions, lowered to `gx-ir::ability`, `::cost` and
//! `::effect`.
//!
//! A presentation wrapper (an ability word or a reminder, CR 207.2c) is
//! lowered through: it carries no rules meaning. A body lowers when every
//! instruction is one effect of [`effect`]'s list; conditionals, choices and
//! loops are other families and refuse by their kind.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{filter, number, obj_ref, player_set, set, zone};
use super::{Refusal, args, empty, is_false, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, Limits, TriggerEvent};
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_ir::effect::{
    Body, Counter, Destination, Effect, Mana, Players, Recipient, Target, TargetKind,
};
use gx_ir::filter::{Colour, Filter, ObjRef, ObjSet, PlayerSet};
use gx_ir::keyword::Keyword;

mod event;
mod parts;
// `judge` asks it where a count of "any number" lowers (CR 702.122a).
pub(crate) mod tapcost;
mod unions;
mod ward;

pub use event::trigger_event;
pub use parts::effects_of;

fn null_v() -> &'static Value {
    &Value::Null
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(null_v())
}

/// A mana type name, colourless included.
pub fn mana(n: Option<&str>) -> Option<Mana> {
    Some(match n? {
        "White" => Mana::W,
        "Blue" => Mana::U,
        "Black" => Mana::B,
        "Red" => Mana::R,
        "Green" => Mana::G,
        "Colorless" => Mana::C,
        _ => return None,
    })
}

/// A list of mana symbols (a mana cost or a cost's mana part, CR 107.4).
pub fn mana_cost(syms: &Value) -> Result<ManaCost, Refusal> {
    let colour = |s: Option<&str>| -> Option<Colour> {
        Some(match s? {
            "White" => Colour::W,
            "Blue" => Colour::U,
            "Black" => Colour::B,
            "Red" => Colour::R,
            "Green" => Colour::G,
            _ => return None,
        })
    };
    let mut k = ManaCost::default();
    for sym in syms.arr().unwrap_or(&[]) {
        if let Some(n) = sym.get("Generic").and_then(Value::int) {
            k.generic = k.generic.saturating_add(u8::try_from(n).unwrap_or(u8::MAX));
        } else if let Some(c) = mana(sym.get("Color").and_then(Value::str)) {
            let i = c as usize;
            if let Some(p) = k.pips.get_mut(i) {
                *p = p.saturating_add(1);
            }
        } else if sym.str() == Some("X") {
            k.x = k.x.saturating_add(1);
        } else if let Some([a, b]) = sym.get("Hybrid").and_then(Value::arr)
            && let (Some(a), Some(b)) = (colour(a.str()), colour(b.str()))
        {
            if !k.flex.push(FlexPip::Hybrid(a, b)) {
                return Err(shape("flex pips"));
            }
        } else if let Some(c) = sym
            .get("MonocoloredHybrid")
            .and_then(Value::str)
            .and_then(|s| colour(Some(s)))
        {
            if !k.flex.push(FlexPip::TwoGeneric(c)) {
                return Err(shape("flex pips"));
            }
        } else if let Some(arr) = sym.get("Phyrexian").and_then(Value::arr) {
            let pip = match arr {
                [c] => colour(c.str()).map(FlexPip::Phyrexian),
                [a, b] => colour(a.str())
                    .zip(colour(b.str()))
                    .map(|(a, b)| FlexPip::HybridPhyrexian(a, b)),
                _ => None,
            };
            let Some(pip) = pip else {
                return Err("ManaSymbol::Phyrexian".into());
            };
            if !k.flex.push(pip) {
                return Err(shape("flex pips"));
            }
        } else {
            let name = match sym {
                Value::Str(s) => s.clone(),
                Value::Obj(m) => m.first().map(|(k, _)| k.clone()).unwrap_or_default(),
                _ => String::new(),
            };
            return Err(format!("ManaSymbol::{name}"));
        }
    }
    Ok(k)
}

pub(super) fn count_one(c: &Value) -> Result<u8, Refusal> {
    let n = c.get("Exactly").and_then(|e| {
        (kind(e) == Some("Constant"))
            .then(|| args(e).int())
            .flatten()
    });
    match n.and_then(|n| u8::try_from(n).ok()) {
        Some(n) => Ok(n),
        None if c.is_null() => Ok(1),
        None => Err(shape("cost count")),
    }
}

fn source_only(sel: &Value) -> bool {
    matches!(sel.arr(), Some([s]) if kind(field(s, "objects")) == Some("One")
        && kind(args(field(s, "objects"))) == Some("Source"))
}

fn cost_part(p: &Value) -> Result<CostPart, Refusal> {
    if p.str() == Some("TapSymbol") {
        return Ok(CostPart::Tap);
    }
    let Some([(k, a)]) = p.obj() else {
        return Err(format!("CostPart::{}", p.str().unwrap_or("?")));
    };
    // A cost that taps other permanents (CR 602.2b, 702.122a) is the tap
    // cost module's, before "untap this" and the by-kind refusal.
    if let Some(r) = tapcost::part(k, a) {
        return r;
    }
    // An M1 lane's cost part (SEAM-M1), else today's arms.
    if let Some(r) = super::lanes::cost_part(k, a) {
        return r;
    }
    Ok(match k.as_str() {
        "Mana" => CostPart::Mana(mana_cost(a)?),
        "ChangeTapState"
            if matches!(a.get("tapped"), Some(Value::Bool(false)))
                && source_only(field(a, "selections")) =>
        {
            CostPart::Untap
        }
        "Sacrifice" => CostPart::Sacrifice {
            set: set(field(a, "objects"))?,
            count: count_one(field(a, "choose"))?,
        },
        "Discard" => CostPart::Discard {
            count: match number(field(a, "count"))? {
                gx_ir::value::Value::Fixed(n) => u8::try_from(n).map_err(|_| shape("discard"))?,
                _ => return Err(shape("discard count")),
            },
            filter: filter(field(a, "filter"))?,
            random: matches!(a.get("random"), Some(Value::Bool(true))),
        },
        "Life" => CostPart::PayLife(number(a)?),
        "RemoveCounters" => return Err("CostPart::RemoveCounters".into()),
        other => return Err(format!("CostPart::{other}")),
    })
}

/// A `Cost`.
pub fn cost(c: &Value) -> Result<Cost, Refusal> {
    let parts = field(c, "parts").arr().unwrap_or(&[]);
    Ok(Cost {
        parts: parts.iter().map(cost_part).collect::<Result<_, _>>()?,
    })
}

/// One `TargetSpec` at announcement position `at`.
fn target(t: &Value, at: usize) -> Result<Target, Refusal> {
    // An M1 lane's target spec (SEAM-M1), else today's checks.
    if let Some(r) = super::lanes::target(t, at) {
        return r;
    }
    if t.get("slot").and_then(Value::int) != Some(at as i64) {
        return Err(shape("target slot order"));
    }
    if count_one(field(t, "count"))? != 1
        || !null(t.get("chooser"))
        || !empty(t.get("constraints"))
        || !null(t.get("distribute"))
    {
        return Err(shape("target count"));
    }
    let mut f = filter(field(t, "filter"))?;
    let tk = field(t, "kind");
    // The players a target may name: any player, or an opponent of the
    // controller ("target opponent", CR 102.2, 115.1c); any other set refuses.
    let players = match t.get("players") {
        None => Some(Players::All),
        Some(p) if p.is_null() || kind(p) == Some("All") => Some(Players::All),
        Some(p)
            if matches!(kind(p), Some("OpponentsOf" | "OthersThan"))
                && kind(args(p)) == Some("AbilityController") =>
        {
            Some(Players::Opponents)
        }
        Some(_) => None,
    };
    let tkind = match tk.str() {
        Some("Player") => {
            if players.is_none() || f != Filter::Any {
                return Err(shape("player target"));
            }
            TargetKind::Player
        }
        Some("DamageRecipient") => {
            if players.is_none() {
                return Err(shape("player target"));
            }
            TargetKind::Any
        }
        _ => {
            let obj = tk
                .get("Object")
                .ok_or_else(|| format!("TargetKind::{}", tk.str().unwrap_or("?")))?;
            let zones = field(obj, "zones").arr().unwrap_or(&[]);
            let [z] = zones else {
                return Err(shape("target zones"));
            };
            let z = zone(z.str())?;
            match field(obj, "kind").str() {
                Some("Permanent") if z == gx_ir::filter::Zone::Battlefield => {}
                Some("Card") if z != gx_ir::filter::Zone::Battlefield => {}
                Some("Spell") if z == gx_ir::filter::Zone::Stack => {
                    f = if f == Filter::Any {
                        Filter::Spell
                    } else {
                        Filter::AllOf(vec![Filter::Spell, f])
                    };
                }
                other => return Err(format!("ObjectKind::{}", other.unwrap_or("?"))),
            }
            TargetKind::Object(z)
        }
    };
    // An object target names no player: its `players` stays at `All`.
    let players = match tkind {
        TargetKind::Object(_) => Players::All,
        _ => players.unwrap_or_default(),
    };
    Ok(Target {
        kind: tkind,
        filter: f,
        players,
    })
}

/// An `Announcement`: its targets (modes are another family).
pub fn announcement(a: Option<&Value>) -> Result<Vec<Target>, Refusal> {
    let a = a.unwrap_or(null_v());
    if !null(a.get("modes")) {
        return Err("ModeSelection".into());
    }
    field(a, "targets")
        .arr()
        .unwrap_or(&[])
        .iter()
        .enumerate()
        .map(|(i, t)| target(t, i))
        .collect()
}

fn recipients_objects(r: &Value) -> Result<ObjSet, Refusal> {
    match kind(r) {
        Some("Objects") => set(args(r)),
        Some("Targets") => args(r)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(|s| ObjSet::One(ObjRef::Target(s)))
            .ok_or_else(|| shape("recipients")),
        Some("Target") => {
            super::filter::target_index(args(r)).map(|i| ObjSet::One(ObjRef::Target(i)))
        }
        _ => Err(format!("Recipients::{}", kind(r).unwrap_or("?"))),
    }
}

fn recipient(r: &Value) -> Result<Recipient, Refusal> {
    match kind(r) {
        Some("Targets") => args(r)
            .int()
            .and_then(|s| u8::try_from(s).ok())
            .map(Recipient::Target)
            .ok_or_else(|| shape("recipients")),
        Some("Target") => super::filter::target_index(args(r)).map(Recipient::Target),
        Some("Objects") => set(args(r)).map(Recipient::Objects),
        Some("Players") => player_set(args(r)).map(Recipient::Players),
        _ => Err(format!("Recipients::{}", kind(r).unwrap_or("?"))),
    }
}

pub(crate) fn destination(d: &Value) -> Result<Destination, Refusal> {
    let Some([(k, a)]) = d.obj() else {
        return Err(format!("MovementDestination::{}", d.str().unwrap_or("?")));
    };
    let plain = |a: &Value| {
        let arr = a.get("arrival").unwrap_or(a);
        empty(arr.get("counters")) && empty(arr.get("states"))
    };
    let dest = match k.as_str() {
        "OwnersHand" => Destination::Hand,
        "OwnersGraveyard" => Destination::Graveyard,
        "Exile" if field(a, "visibility").str() == Some("FaceUp") => Destination::Exile,
        "Library" => match field(a, "position").str() {
            Some("Top") => Destination::LibraryTop,
            Some("Bottom") => Destination::LibraryBottom,
            Some("Shuffled") if field(a, "order").str() == Some("DestinationDefault") => {
                Destination::LibraryShuffled
            }
            _ => return Err(shape("library position")),
        },
        other => return Err(format!("MovementDestination::{other}")),
    };
    if !plain(a) {
        return Err(shape("arrival"));
    }
    Ok(dest)
}

fn counter(k: &Value) -> Result<Counter, Refusal> {
    match k.get("PowerToughness").and_then(Value::arr) {
        Some([p, t]) if p.int() == Some(1) && t.int() == Some(1) => Ok(Counter::PlusOne),
        Some([p, t]) if p.int() == Some(-1) && t.int() == Some(-1) => Ok(Counter::MinusOne),
        _ => Err("CounterKind::Named".into()),
    }
}

/// One `Operation`, possibly expanded into multiple sequential effects
/// (`Keyword`) or a simultaneous union batch (`Recipients::Union`,
/// `ObjectSet::Union`; CR 608.2f).
pub fn effects(op: &Value) -> Result<Vec<Effect>, Refusal> {
    if kind(op) == Some("Keyword") {
        return super::tokens::keyword_actions(args(op));
    }
    unions::expand(op)
}

/// One `Operation`.
pub fn effect(op: &Value) -> Result<Effect, Refusal> {
    let a = args(op);
    // The library family lowers the ops it takes (`super::library::takes`);
    // `None` keeps today's arm and today's refusal.
    // The pay and discard families ask the same way.
    if let Some(r) = kind(op).and_then(|k| {
        super::library::effect(k, a)
            .or_else(|| super::pay::effect(k, a))
            .or_else(|| super::discard::effect(k, a))
            .or_else(|| super::counter::effect(k, a))
            .or_else(|| super::sacrifice::effect(k, a))
            .or_else(|| super::untap_next::effect(k, a))
            .or_else(|| super::attach::effect(k, a))
            .or_else(|| super::lanes::effect(k, a))
    }) {
        return r;
    }
    let n = |k: &str| number(field(a, k));
    let players = || player_set(field(a, "players"));
    Ok(match kind(op) {
        Some("DealDamage") => {
            if !empty(a.get("additional")) {
                return Err(shape("damage parts"));
            }
            let source = match field(a, "source") {
                s if kind(s) == Some("EventSubject") && super::evsubj::in_body() => {
                    ObjRef::EventSubject
                }
                s => obj_ref(s)?,
            };
            // CR 615.12: wraps the damage (parts: `parts::deal_damage_parts`); no excess form.
            let unpreventable = is_false(a.get("preventable"));
            let to = recipient(field(a, "recipients"))?;
            let amount = n("amount")?;
            if !null(a.get("rider")) {
                return match unpreventable {
                    true => Err(shape("unpreventable excess damage")),
                    false => excess_rider(a, source, to, amount),
                };
            }
            let unprev = |e| match unpreventable {
                true => Effect::Unpreventable(Box::new(e)),
                false => e,
            };
            match source {
                ObjRef::Source => unprev(Effect::Damage { to, amount }),
                // CR 120.2, 120.3: the object itself deals the damage.
                source @ (ObjRef::Target(_) | ObjRef::EventSubject) => {
                    unprev(Effect::DamageFrom { source, to, amount })
                }
                // Neither is an object a damage instruction can name.
                ObjRef::AttachedToSource
                | ObjRef::AttachedToSourceLki
                | ObjRef::SourceCard
                | ObjRef::Paid(_)
                // M1L-19 (seam M1-IR2): built by that lane.
                | ObjRef::TargetBecame(_)
                | ObjRef::SourceBecame
                | ObjRef::EventDestination => {
                    return Err(shape("damage source"));
                }
            }
        }
        Some("Destroy") => destroy(a)?(set(field(a, "objects"))?),
        // CR 701.19a: "regenerate" makes a regeneration shield for the turn.
        Some("CreateRegenerationShields") => Effect::Regenerate(set(field(a, "objects"))?),
        Some("SetTapped") => {
            let s = set(field(a, "objects"))?;
            match a.get("tapped") {
                Some(Value::Bool(true)) => Effect::Tap(s),
                Some(Value::Bool(false)) => Effect::Untap(s),
                _ => return Err(shape("tapped")),
            }
        }
        Some("Move") if empty(a.get("qualifiers")) => Effect::Move(
            set(field(a, "objects"))?,
            destination(field(a, "destination"))?,
        ),
        Some("PutCounters") => {
            let [p] = field(a, "placements").arr().unwrap_or(&[]) else {
                return Err(shape("placements"));
            };
            if !null(p.get("selection")) {
                return Err(shape("counter selection"));
            }
            Effect::AddCounters {
                on: recipients_objects(field(p, "recipients"))?,
                counter: counter(field(p, "kind"))?,
                count: number(field(p, "amount"))?,
            }
        }
        Some("Draw") => Effect::Draw(players()?, n("amount")?),
        Some("GainLife") => Effect::GainLife(players()?, n("amount")?),
        Some("LoseLife") => Effect::LoseLife(players()?, n("amount")?),
        Some("Mill") => Effect::Mill(players()?, n("amount")?),
        Some("AddMana") => super::mana::add_mana(a)?,
        Some("CreateTokens") => super::tokens::effect(a)?,
        Some("Keyword") => super::tokens::keyword_action(a)?,
        Some("CreateContinuousEffect") => super::effects::effect(a)?,
        Some("PlayCards") => super::play::effect(a)?,
        other => return Err(format!("Operation::{}", other.unwrap_or("?"))),
    })
}

/// CR 120.4a: a `DealDamage` whose `ExcessTo` rider sends the part above
/// lethal damage to the damaged creature's controller. The recipient must be
/// one target object and the rider's `ControllerOf` must name that same
/// target; any other rider shape is refused.
fn excess_rider(
    a: &Value,
    source: ObjRef,
    to: Recipient,
    amount: gx_ir::value::Value,
) -> Result<Effect, Refusal> {
    let Some(excess) = a.get("rider").and_then(|r| r.get("ExcessTo")) else {
        return Err("DamageRider::ExcessTo".into());
    };
    if kind(excess) != Some("ControllerOf") {
        return Err(format!("DamageRider::{}", kind(excess).unwrap_or("?")));
    }
    let Ok(rider) = obj_ref(args(excess)) else {
        return Err("DamageRider::ExcessTo".into());
    };
    let (Recipient::Objects(ObjSet::One(ObjRef::Target(j))), ObjRef::Target(k)) = (&to, rider)
    else {
        return Err("DamageRider::ExcessTo".into());
    };
    if *j != k {
        return Err("DamageRider::ExcessTo".into());
    }
    Ok(Effect::DamageExcess {
        source,
        to: ObjRef::Target(*j),
        amount,
    })
}

/// Lowers a slice of `Instruction` values (shared by [`body`] and
/// `flow::effects`), matching whole look-take, reveal-until and post-search
/// reveal chains (`super::library::look`) before single-instruction arms.
pub(crate) fn instructions(ins: &[Value]) -> Result<Vec<Effect>, Refusal> {
    let mut out = Vec::with_capacity(ins.len());
    let mut searched = Vec::new();
    let mut i = 0;
    while i < ins.len() {
        if let Some((used, res)) = super::library::look::lower_at(ins, i, &searched) {
            out.push(res?);
            i += used;
            continue;
        }
        // A choice of one permanent and its move (`super::lanes::m1_t15`), or
        // of a colour and what it names (`super::lanes::sb_colour`).
        if let Some((used, res)) =
            super::lanes::m1_t15::pair(ins, i).or_else(|| super::lanes::sb_colour::split(ins, i))
        {
            out.push(res?);
            i += used;
            continue;
        }
        let inst = &ins[i];
        super::library::look::note_search(inst, &mut searched);
        if kind(inst) == Some("Effect") {
            let a = args(inst);
            let op = field(a, "operation");
            if kind(op) == Some("BindValue") {
                out.push(super::arith::bind_value(a)?);
            } else if kind(op) == Some("FightEach") {
                out.push(super::tokens::fight_each(
                    args(op),
                    i.checked_sub(1).map(|j| &ins[j]),
                )?);
            } else {
                out.extend(effects_of(op)?);
            }
        } else {
            // A conditional or a choice (CR 608.2c, 608.2d): the flow
            // family, else today's refusal by the instruction's kind.
            let e = match super::flow::instruction(inst) {
                Some(r) => r?,
                None => return Err(format!("Instruction::{}", kind(inst).unwrap_or("?"))),
            };
            out.push(e);
        }
        i += 1;
    }
    Ok(out)
}

/// A `Program` of effect instructions.
pub fn body(b: Option<&Value>, targets: Vec<Target>) -> Result<Body, Refusal> {
    let ins = b
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
        .unwrap_or(&[]);
    if ins.is_empty() {
        return Err(shape("empty body"));
    }
    Ok(Body {
        targets,
        effects: instructions(ins)?,
        ..Default::default()
    })
}

/// A triggered ability's arguments `x` with the event `ev` (its own
/// `event`, or one event of several for `super::anyof`), checked in today's
/// order: the intervening "if" (the flow family's leading effect, else
/// refused; CR 603.4), the limits, the event, then the targets and body
/// (CR 603.1).
pub fn triggered(x: &Value, ev: &Value) -> Result<Ability, Refusal> {
    // An M1 lane's triggered ability (SEAM-M1), else today's order.
    if let Some(r) = super::lanes::triggered(x, ev) {
        return r;
    }
    let lead = match x.get("intervening_if").filter(|c| !c.is_null()) {
        None => None,
        Some(c) => match super::flow::intervening(c) {
            Some(r) => Some(r?),
            None => return Err(shape("intervening if")),
        },
    };
    let l = field(x, "limits");
    if !null(l.get("per_turn")) || !null(l.get("total")) {
        return Err(shape("trigger limits"));
    }
    // A trigger event with a condition (CR 603.2): the flow family's
    // leading effect, tested only when the event occurs.
    let (ev, lead) = match super::flow::filtered(ev) {
        None => (ev, lead),
        Some(_) if lead.is_some() => return Err(shape("filtered event with an intervening if")),
        Some(r) => {
            let (inner, e) = r?;
            (inner, Some(e))
        }
    };
    let event = trigger_event(ev)?;
    // A trigger on the source's own move to a public zone holds that zone
    // while the announcement and the body lower, so "not the card this became"
    // there names the source's card (CR 400.2, 400.7e, 406.2, 603.6). Moves to
    // hidden zones (hand, library) cannot track the moved card.
    let _moved_to = super::filter::self_moved_to(match &event {
        TriggerEvent::ZoneChange {
            to,
            objects: Filter::SameObject(ObjRef::Source),
            ..
        } if is_public_zone(*to) => Some(*to),
        _ => None,
    });
    // The announcement's targets are not the body's: a target filter that reads
    // the damage amount ("that much") is refused like any other number outside a
    // damage trigger's body (CR 603.2), so it lowers before the flag is set.
    let ann = announcement(x.get("announcement"));
    // CR 508.3a: an attack trigger's body reads "its controller" as the
    // attacking player (the active player); any other body reads it as
    // refused.
    let mut b = super::atkdef::body(&event, || {
        super::dmgtrig::body(&event, || {
            super::evsubj::body(&event, || {
                if !null(field(x, "announcement").get("modes")) {
                    super::modal::trigger(x).unwrap_or_else(|| Err("ModeSelection".into()))
                } else {
                    body(x.get("body"), ann?)
                }
            })
        })
    })?;
    if let Some(e) = lead {
        b.effects.insert(0, e);
    }
    super::flow::check_event(&event, &b.effects)?;
    Ok(Ability::Triggered { event, body: b })
}

/// Whether `z` is a public zone (CR 400.2): a zone-change trigger can track
/// the new object its source became only when it moved to a public zone
/// (CR 400.7e).
fn is_public_zone(z: gx_ir::filter::Zone) -> bool {
    use gx_ir::filter::Zone;
    match z {
        Zone::Battlefield | Zone::Graveyard | Zone::Stack | Zone::Exile | Zone::Command => true,
        Zone::Hand | Zone::Library => false,
    }
}

pub(super) fn limits(l: Option<&Value>) -> Result<Limits, Refusal> {
    let l = l.unwrap_or(null_v());
    // An M1 lane's activation limits (SEAM-M1), else today's checks.
    if let Some(r) = super::lanes::limits(l) {
        return r;
    }
    let any_player = super::activators::any_player(l)?;
    let once = super::activators::once(l)?;
    if !(null(l.get("condition")) && null(l.get("keyword")) && empty(l.get("modifiers"))) {
        return Err(shape("activation limits"));
    }
    Ok(Limits {
        sorcery: matches!(l.get("sorcery"), Some(Value::Bool(true)))
            && !crate::toggle::on("sorcery-restriction-dropped"),
        once_each_turn: matches!(l.get("once_each_turn"), Some(Value::Bool(true))),
        cond: None,
        any_player,
        once,
    })
}

/// A keyword argument without its reminder-text wrapper (CR 702.1).
pub(crate) fn keyword_node(v: &Value) -> &Value {
    if kind(v) == Some("WithReminder") {
        field(args(v), "keyword")
    } else {
        v
    }
}

/// One `Ability`, through any presentation wrapper (CR 207.2c).
pub fn ability(a: &Value) -> Result<Ability, Refusal> {
    // An M1 lane's ability (SEAM-M1), else today's arms.
    if let Some(r) = super::lanes::ability(a) {
        return r;
    }
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    let x = args(a);
    match kind(a) {
        Some("Keyword") => {
            // Ward carries its cost (CR 702.21a): the ward module's.
            if let Some(w) = ward::ward(x) {
                return w.map(Ability::Keyword);
            }
            let n = kind(keyword_node(x)).unwrap_or("?");
            Keyword::of(n)
                .map(Ability::Keyword)
                .ok_or_else(|| format!("Keyword::{n}"))
        }
        // A modal spell (CR 700.2a): the modal family, else today's refusal.
        Some("Spell") if !null(field(x, "announcement").get("modes")) => {
            super::modal::spell(x).unwrap_or_else(|| Err("ModeSelection".into()))
        }
        Some("Spell") => Ok(Ability::Spell(body(
            x.get("body"),
            announcement(x.get("announcement"))?,
        )?)),
        Some("Activated") => {
            // Crew is an activated ability like any other (CR 702.122a): its
            // cost prices it, and it may be activated any time its controller
            // has priority.
            let origin = field(x, "origin").str();
            if !matches!(origin, Some("Ordinary" | "Crew")) {
                return Err(format!("ActivationOrigin::{}", origin.unwrap_or("?")));
            }
            Ok(Ability::Activated {
                cost: cost(field(x, "cost"))?,
                limits: limits(x.get("limits"))?,
                body: body(x.get("body"), announcement(x.get("announcement"))?)?,
            })
        }
        Some("Triggered") => triggered(x, field(x, "event")),
        // A cost modifier (CR 601.2f) is the costred family's; any other
        // static is `statics`'.
        Some("Static") => super::costred::ability(x)
            .or_else(|| super::player_rule::ability(x))
            .unwrap_or_else(|| super::statics::ability(x)),
        // "As long as" and "unless" on a static (CR 611.3a): one condition on
        // the one static its `then` carries (`lower::statics`).
        Some("Conditional") => super::statics::conditional(x),
        // How a permanent enters (CR 614.1c): the enter family, else
        // today's refusal.
        Some("Replacement") => super::enter::ability(x)
            .or_else(|| super::replace::ability(x))
            .unwrap_or_else(|| Err("Ability::Replacement".into())),
        // Abilities of another zone and ways to cast: the cycling and
        // casting families, else today's refusal by the kind.
        Some("Scoped") => super::yard_cast::ability(x)
            .or_else(|| super::cycling::ability(x))
            .unwrap_or_else(|| Err("Ability::Scoped".into())),
        Some(k @ ("Casting" | "CostBranch")) => {
            super::casting::ability(x).unwrap_or_else(|| Err(format!("Ability::{k}")))
        }
        Some("Prototype") => super::proto::ability(x),
        Some("Backup") => super::backup::ability(x),
        other => Err(format!("Ability::{}", other.unwrap_or("?"))),
    }
}

/// The destroy effect `Destroy`'s `regeneration` asks for (CR 701.8): `true`
/// is a plain destroy, `false` ("It can't be regenerated") one no
/// regeneration shield replaces (CR 701.19c, #2146).
pub(super) fn destroy(a: &Value) -> Result<fn(ObjSet) -> Effect, Refusal> {
    match a.get("regeneration") {
        None | Some(Value::Bool(true)) => Ok(Effect::Destroy),
        Some(Value::Bool(false)) => Ok(Effect::DestroyNoRegen),
        Some(_) => Err(shape("destroy regeneration")),
    }
}
