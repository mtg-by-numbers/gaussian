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
use gx_ir::ability::{Ability, Limits, Step, TriggerEvent};
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost};
use gx_ir::effect::{
    Body, Counter, Destination, Effect, Mana, Players, Recipient, Target, TargetKind,
};
use gx_ir::filter::{Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;

mod unions;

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

fn count_one(c: &Value) -> Result<u8, Refusal> {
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
    let f = filter(field(t, "filter"))?;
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

fn recipients_objects_list(r: &Value, out: &mut Vec<ObjSet>) -> Result<(), Refusal> {
    if kind(r) == Some("Union") {
        let xs = args(r).arr().unwrap_or(&[]);
        if xs.is_empty() {
            return Err(shape("recipients"));
        }
        for x in xs {
            recipients_objects_list(x, out)?;
        }
        return Ok(());
    }
    out.push(recipients_objects(r)?);
    Ok(())
}

fn recipients_list(r: &Value, out: &mut Vec<Recipient>) -> Result<(), Refusal> {
    if kind(r) == Some("Union") {
        let xs = args(r).arr().unwrap_or(&[]);
        if xs.is_empty() {
            return Err(shape("recipients"));
        }
        for x in xs {
            recipients_list(x, out)?;
        }
        return Ok(());
    }
    out.push(recipient(r)?);
    Ok(())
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

fn destination(d: &Value) -> Result<Destination, Refusal> {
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

fn add_mana(a: &Value) -> Result<Effect, Refusal> {
    if !matches!(
        player_set(field(a, "players"))?,
        PlayerSet::One(PlayerRef::You)
    ) || !null(a.get("restriction"))
    {
        // A restriction on spending the mana: the mana family, else today's
        // refusal.
        if !null(a.get("restriction"))
            && let Some(r) = super::mana::restriction(a)
        {
            return r;
        }
        return Err(shape("add mana"));
    }
    let m = field(a, "mana");
    let one = |x: &Value| -> Result<(Mana, u8), Refusal> {
        let am = x.get("Amount").ok_or_else(|| shape("mana production"))?;
        let n = match number(field(am, "amount"))? {
            gx_ir::value::Value::Fixed(n) => u8::try_from(n).map_err(|_| shape("mana amount"))?,
            _ => return Err(shape("mana amount")),
        };
        let c = mana(am.get("color").and_then(Value::str)).ok_or_else(|| shape("mana colour"))?;
        Ok((c, n))
    };
    let list = if m.get("Amount").is_some() {
        vec![one(m)?]
    } else if let Some(xs) = m.get("All").and_then(Value::arr) {
        xs.iter().map(one).collect::<Result<_, _>>()?
    } else if let Some(xs) = m.get("ChooseOne").and_then(Value::arr) {
        // CR 106.1, 106.4: one type among several, each the same amount.
        let alts = xs.iter().map(one).collect::<Result<Vec<_>, _>>()?;
        let amount = alts.first().map_or(0, |a| a.1);
        if alts.len() < 2 || alts.iter().any(|a| a.1 != amount) {
            return Err(shape("mana choice"));
        }
        let mut colours: Vec<Mana> = alts.into_iter().map(|a| a.0).collect();
        colours.sort_unstable();
        colours.dedup();
        return Ok(Effect::AddManaChoice {
            colours,
            amount,
            identity: false,
        });
    } else {
        if let Some(r) = super::mana::production(m).or_else(|| super::cmdr::mana(m)) {
            return r;
        }
        return Err(format!(
            "ManaProduction::{}",
            m.obj()
                .and_then(|o| o.first())
                .map_or("?", |(k, _)| k.as_str())
        ));
    };
    Ok(Effect::AddMana(list))
}

/// One `Operation`, possibly expanded into several IR effects (e.g.
/// `Recipients::Union`).
pub fn effects(op: &Value) -> Result<Vec<Effect>, Refusal> {
    let a = args(op);
    match kind(op) {
        Some("DealDamage") => {
            if obj_ref(field(a, "source"))? != ObjRef::Source || is_false(a.get("preventable")) {
                return Err(shape("damage source"));
            }
            let amount = number(field(a, "amount"))?;
            let mut tos = Vec::new();
            recipients_list(field(a, "recipients"), &mut tos)?;
            return Ok(tos
                .into_iter()
                .map(|to| Effect::Damage {
                    to,
                    amount: amount.clone(),
                })
                .collect());
        }
        Some("PutCounters") => {
            let [p] = field(a, "placements").arr().unwrap_or(&[]) else {
                return Err(shape("placements"));
            };
            if !null(p.get("selection")) {
                return Err(shape("counter selection"));
            }
            let counter = counter(field(p, "kind"))?;
            let count = number(field(p, "amount"))?;
            let mut ons = Vec::new();
            recipients_objects_list(field(p, "recipients"), &mut ons)?;
            return Ok(ons
                .into_iter()
                .map(|on| Effect::AddCounters {
                    on,
                    counter,
                    count: count.clone(),
                })
                .collect());
        }
        _ => {}
    }
    effect(op).map(|e| vec![e])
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
    }) {
        return r;
    }
    let n = |k: &str| number(field(a, k));
    let players = || player_set(field(a, "players"));
    Ok(match kind(op) {
        Some("DealDamage") => {
            if obj_ref(field(a, "source"))? != ObjRef::Source || is_false(a.get("preventable")) {
                return Err(shape("damage source"));
            }
            Effect::Damage {
                to: recipient(field(a, "recipients"))?,
                amount: n("amount")?,
            }
        }
        Some("Destroy") => Effect::Destroy(set(field(a, "objects"))?),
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
        Some("AddMana") => add_mana(a)?,
        Some("CreateTokens") => super::tokens::effect(a)?,
        Some("CreateContinuousEffect") => super::effects::effect(a)?,
        other => return Err(format!("Operation::{}", other.unwrap_or("?"))),
    })
}

fn deal_damage_parts(a: &Value) -> Result<Vec<Effect>, Refusal> {
    if obj_ref(field(a, "source"))? != ObjRef::Source || is_false(a.get("preventable")) {
        return Err(shape("damage source"));
    }
    let parts = field(a, "parts").arr().unwrap_or(&[]);
    if parts.is_empty() {
        return Err(shape("damage parts"));
    }
    parts
        .iter()
        .map(|p| {
            Ok(Effect::Damage {
                to: recipient(field(p, "recipients"))?,
                amount: number(field(p, "amount"))?,
            })
        })
        .collect()
}

/// One `Operation` as one or more IR effects (multi-recipe `CreateTokens`,
/// `DealDamageParts` and `ObjectSet::Union` expand into one effect per entry).
pub fn effects_of(op: &Value) -> Result<Vec<Effect>, Refusal> {
    match kind(op) {
        Some("CreateTokens") => super::tokens::effects(args(op)),
        Some("DealDamageParts") => deal_damage_parts(args(op)),
        _ => unions::expand(op),
    }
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
    let mut out = Vec::new();
    for i in ins {
        if kind(i) == Some("Effect") {
            out.extend(effects_of(field(args(i), "operation"))?);
        } else {
            // A conditional or a choice (CR 608.2c, 608.2d): the flow
            // family, else today's refusal by the instruction's kind.
            let e = match super::flow::instruction(i) {
                Some(r) => r?,
                None => return Err(format!("Instruction::{}", kind(i).unwrap_or("?"))),
            };
            out.push(e);
        }
    }
    Ok(Body {
        targets,
        effects: out,
    })
}

/// A triggered ability's arguments `x` with the event `ev` (its own
/// `event`, or one event of several for `super::anyof`), checked in today's
/// order: the intervening "if" (the flow family's leading effect, else
/// refused; CR 603.4), the limits, the event, then the targets and body
/// (CR 603.1).
pub fn triggered(x: &Value, ev: &Value) -> Result<Ability, Refusal> {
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
    let mut b = body(x.get("body"), announcement(x.get("announcement"))?)?;
    if let Some(e) = lead {
        b.effects.insert(0, e);
    }
    super::flow::check_event(&event, &b.effects)?;
    Ok(Ability::Triggered { event, body: b })
}

fn limits(l: Option<&Value>) -> Result<Limits, Refusal> {
    let l = l.unwrap_or(null_v());
    if !(null(l.get("activators"))
        && null(l.get("condition"))
        && null(l.get("keyword"))
        && empty(l.get("modifiers"))
        && is_false(l.get("once")))
    {
        return Err(shape("activation limits"));
    }
    Ok(Limits {
        sorcery: matches!(l.get("sorcery"), Some(Value::Bool(true))),
        once_each_turn: matches!(l.get("once_each_turn"), Some(Value::Bool(true))),
    })
}

fn step(p: Option<&str>) -> Result<Step, Refusal> {
    Ok(match p {
        Some("UpkeepBegins") => Step::Upkeep,
        Some("DrawStepBegins") => Step::Draw,
        Some("FirstMainPhaseBegins") => Step::PrecombatMain,
        Some("CombatBegins") => Step::BeginCombat,
        Some("SecondMainPhaseBegins" | "PostcombatMainPhaseBegins") => Step::PostcombatMain,
        Some("EndStepBegins") => Step::End,
        other => return Err(format!("TurnPoint::{}", other.unwrap_or("?"))),
    })
}

/// One `EventSpec` (externally tagged): the trigger events of
/// [`TriggerEvent`]; any other refuses by its kind.
pub fn trigger_event(v: &Value) -> Result<TriggerEvent, Refusal> {
    let Some([(k, a)]) = v.obj() else {
        return Err(format!("EventSpec::{}", v.str().unwrap_or("?")));
    };
    let objects = || filter(field(a, "objects"));
    let players = || player_set(field(a, "players"));
    let ev = field(a, "event").str();
    Ok(match (k.as_str(), ev) {
        ("ZoneChange", _) => TriggerEvent::ZoneChange {
            from: match a.get("from") {
                None | Some(Value::Null) => None,
                Some(z) => Some(zone(z.str())?),
            },
            to: zone(field(a, "to").str())?,
            objects: objects()?,
        },
        ("Turn", _) => TriggerEvent::Step {
            step: step(field(a, "point").str())?,
            players: players()?,
        },
        ("Object", Some("Attacks")) => TriggerEvent::Attacks(objects()?),
        ("Object", Some("Blocks")) => TriggerEvent::Blocks(objects()?),
        ("Object", Some("BecomesTapped")) => TriggerEvent::BecomesTapped(objects()?),
        ("Object", Some("LeavesBattlefield")) => TriggerEvent::Leaves(objects()?),
        ("Spell", Some("Cast")) => TriggerEvent::Cast {
            players: players()?,
            spells: filter(field(a, "spells"))?,
        },
        ("Player", Some(e @ ("GainsLife" | "LosesLife" | "Draws"))) => {
            if !null(a.get("objects")) {
                return Err(shape("player event objects"));
            }
            let p = players()?;
            match e {
                "GainsLife" => TriggerEvent::GainsLife(p),
                "LosesLife" => TriggerEvent::LosesLife(p),
                _ => TriggerEvent::Draws(p),
            }
        }
        // "Enters under your control": a move onto the battlefield whose
        // object filter names its controller (CR 603.6a).
        ("Player", Some("EntersUnderControl")) if players()? == PlayerSet::All => {
            TriggerEvent::ZoneChange {
                from: None,
                to: gx_ir::filter::Zone::Battlefield,
                objects: objects()?,
            }
        }
        (k, e) => {
            // Damage and discard events: their families, else today's refusal.
            return super::dmgtrig::event(v)
                .or_else(|| super::discard::event(v))
                .unwrap_or_else(|| match e {
                    Some(e) => Err(format!("{k}Event::{e}")),
                    None => Err(format!("EventSpec::{k}")),
                });
        }
    })
}

/// One `Ability`, through any presentation wrapper (CR 207.2c).
pub fn ability(a: &Value) -> Result<Ability, Refusal> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    let x = args(a);
    match kind(a) {
        Some("Keyword") => {
            let name = if kind(x) == Some("WithReminder") {
                field(args(x), "keyword")
            } else {
                x
            };
            let n = kind(name).unwrap_or("?");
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
            if field(x, "origin").str() != Some("Ordinary") {
                return Err(format!(
                    "ActivationOrigin::{}",
                    field(x, "origin").str().unwrap_or("?")
                ));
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
        Some("Static") => super::costred::ability(x).unwrap_or_else(|| super::statics::ability(x)),
        // How a permanent enters (CR 614.1c): the enter family, else
        // today's refusal.
        Some("Replacement") => {
            super::enter::ability(x).unwrap_or_else(|| Err("Ability::Replacement".into()))
        }
        // Abilities of another zone and ways to cast: the cycling and
        // casting families, else today's refusal by the kind.
        Some("Scoped") => {
            super::cycling::ability(x).unwrap_or_else(|| Err("Ability::Scoped".into()))
        }
        Some(k @ ("Casting" | "CostBranch")) => {
            super::casting::ability(x).unwrap_or_else(|| Err(format!("Ability::{k}")))
        }
        other => Err(format!("Ability::{}", other.unwrap_or("?"))),
    }
}
