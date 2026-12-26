//! Card selection and idle-ability checks for spell and enters proof templates.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::{Stock, quiet_kw};
use super::cases::{Opener, every_beside, kicked};
use super::cost::{Cost, cost};
use super::standing::beside;
use super::text::{self, Filt};
use crate::template::face::{Ab, Face, at, str_at};
use gx_front::json::Value;

pub(super) const BESIDE: &str = "another ability could act";
pub(super) const UNREAD: &str = "its text is not read";

const ASIDE: &str = "Annihilator BattleCry Bestow Bushido Dash Disguise Embalm Encore Escape \
    Eternalize Exalted Flanking Foretell Madness Megamorph Mentor Morph Myriad Ninjutsu Persist \
    Plot Prototype Recover Reinforce Retrace Scavenge Soulshift Spectacle Suspend Toxic \
    Transmute UmbraArmor Undying Unearth";

pub(super) fn idle(a: &Ab) -> bool {
    match a.kind.as_str() {
        "Keyword" => a.keyword().is_some_and(|k| quiet_kw(k, true)),
        "Activated" => true,
        "Mechanic" => {
            str_at(&a.value, &["mechanic"]).is_some_and(|m| ASIDE.split(' ').any(|x| x == m))
        }
        "Scoped" => at(&a.value, &["zones"])
            .and_then(Value::arr)
            .is_some_and(|z| {
                z.iter()
                    .all(|z| matches!(z.str(), Some("Hand" | "Graveyard")))
            }),
        "Casting" => a.value.get("Permission").is_some(),
        "Triggered" => a.value.get("event").is_some_and(quiet_event),
        _ => false,
    }
}

fn quiet_event(e: &Value) -> bool {
    let this = || Some(Filt::Same(Box::new(text::Sel::This)));
    if ["Turn", "Attack", "Pair", "Spell"]
        .iter()
        .any(|k| e.get(k).is_some())
    {
        return true;
    }
    if let Some(any) = e.get("AnyOf") {
        return any.arr().is_some_and(|a| a.iter().all(quiet_event));
    }
    if let Some(p) = e.get("Player") {
        return str_at(p, &["event"]) == Some("Attacks");
    }
    if let Some(o) = e.get("Object") {
        let own = o.get("objects").and_then(text::filt) == this();
        let fight = "Attacks Blocks BecomesBlocked AttacksOrBlocks AttacksAlone TurnsFaceUp";
        return str_at(o, &["event"]).is_some_and(|ev| {
            fight.split(' ').any(|x| x == ev) || own && ev == "LeavesBattlefield"
        });
    }
    if let Some(d) = e.get("Damage") {
        return str_at(d, &["kind"]) == Some("Combat");
    }
    if let Some(z) = e.get("ZoneChange") {
        return str_at(z, &["from"]) == Some("Battlefield")
            && z.get("objects").and_then(text::filt) == this();
    }
    false
}

pub fn spell(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    if !f.is("Instant") && !f.is("Sorcery") {
        return Made::default();
    }
    let read = || {
        (f.supertypes.is_empty() && f.types.len() == 1)
            .then_some(())
            .ok_or("another type or supertype")?;
        (!f.cost.is_empty()).then_some(()).ok_or("no mana cost")?;
        let (one, rest): (Vec<_>, Vec<_>) = f
            .abilities
            .iter()
            .enumerate()
            .partition(|(_, a)| a.kind == "Spell");
        let [(spell_i, a)] = one[..] else {
            return Err("not one spell ability");
        };
        let (more, rest): (Vec<_>, Vec<_>) = rest
            .into_iter()
            .partition(|(_, a)| a.value.get("AdditionalCost").is_some());
        rest.iter()
            .all(|(_, a)| is_kicker(a) || idle(a) && a.kind != "Triggered")
            .then_some(())
            .ok_or(BESIDE)?;
        let mut base_bits = bit(spell_i);
        let more: Vec<Cost> = more
            .iter()
            .map(|(k, a)| {
                base_bits |= bit(*k);
                additional(&a.value)
            })
            .collect::<Option<_>>()
            .ok_or(UNREAD)?;
        let v = text::only(&a.value, &["announcement", "body"]).ok_or(UNREAD)?;
        let whole = |cost: Cost| more.iter().fold(cost, |all, one| all.plus(one));
        let kicker = kicker(f).ok_or(UNREAD)?;
        let (kcost, kbit) = kicker.as_ref().map_or((None, 0), |(c, b)| (Some(c), *b));
        let mut out = kicked(kcost, &whole(printed_cost(f)), |cost, kick| {
            let bits = base_bits | if kick == Some(true) { kbit } else { 0 };
            every_beside(
                stock,
                i,
                f,
                Opener::Spell,
                (cost, &[], kick),
                (bits, false),
                v,
            )
        })?;
        for (fb_i, a) in rest {
            if let Some(cost) = flashback(&a.value) {
                out.extend(every_beside(
                    stock,
                    i,
                    f,
                    Opener::Flashback,
                    (&whole(cost), &[], None),
                    (base_bits | bit(fb_i), false),
                    v,
                )?);
            }
        }
        Ok(out)
    };
    read().into()
}

pub(super) fn is_kicker(a: &Ab) -> bool {
    a.kind == "Mechanic" && str_at(&a.value, &["mechanic"]) == Some("Kicker")
}

/// Additional cost and ability bit of kicker (CR 702.33a).
pub(super) fn kicker(f: &Face) -> Option<Option<(Cost, u64)>> {
    let all: Vec<(usize, &Ab)> = f
        .abilities
        .iter()
        .enumerate()
        .filter(|(_, a)| is_kicker(a))
        .collect();
    match all[..] {
        [] => Some(None),
        [(k, a)] => Some(Some((
            cost(text::only(&a.value, &["cost", "mechanic"])?.get("cost")?)?,
            bit(k),
        ))),
        _ => None,
    }
}

fn additional(v: &Value) -> Option<Cost> {
    let a = text::only(v, &["AdditionalCost"])?.get("AdditionalCost")?;
    text::only(a, &["cost", "repetition"])?;
    (str_at(a, &["repetition"])? == "Once").then_some(())?;
    cost(a.get("cost")?)
}

fn flashback(v: &Value) -> Option<Cost> {
    let p = v.get("Permission")?;
    let ok = str_at(p, &["leave_stack"])? == "Exile" && str_at(p, &["origin"])? == "Flashback";
    ok.then_some(())?;
    cost(p.get("cost")?)
}

pub fn enters(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let any = |s: &str| s.split(' ').any(|t| f.is(t));
    let own = |(_, a): &(usize, &Ab)| {
        a.kind == "Triggered" && a.value.get("event").is_some_and(own_entry)
    };
    let (one, rest): (Vec<_>, Vec<_>) = f.abilities.iter().enumerate().partition(own);
    if one.is_empty() {
        return Made::default();
    }
    let read = || {
        let kind = any("Creature Artifact Enchantment")
            && !any("Land Planeswalker Battle")
            && !f.subtypes.iter().any(|s| s == "Aura" || s == "Vehicle")
            && (!f.is("Creature") || f.size.is_some_and(|(_, t)| t > 0));
        kind.then_some(()).ok_or("another type or size")?;
        let [(trig_i, a)] = one[..] else {
            return Err("two abilities trigger");
        };
        let mut there = Vec::new();
        for (_, a) in rest.iter().filter(|(_, a)| !idle(a) && !is_kicker(a)) {
            there.extend(beside(a, true).ok_or(BESIDE)?);
        }
        let v = text::only(&a.value, &["announcement", "body", "event", "limits"])
            .filter(|v| {
                v.get("limits")
                    .and_then(|l| text::only(l, &["intervening_if"]))
                    .is_some()
            })
            .ok_or(UNREAD)?;
        let kicker = kicker(f).ok_or(UNREAD)?;
        let (kcost, kbit) = kicker.as_ref().map_or((None, 0), |(c, b)| (Some(c), *b));
        kicked(kcost, &printed_cost(f), |cost, kick| {
            let bits = bit(trig_i) | if kick == Some(true) { kbit } else { 0 };
            every_beside(
                stock,
                i,
                f,
                Opener::Enters,
                (cost, &there, kick),
                (bits, false),
                v,
            )
        })
    };
    read().into()
}

pub(super) fn bit(k: usize) -> u64 {
    if k < 64 { 1u64 << k } else { 0 }
}

pub(super) fn printed_cost(f: &Face) -> Cost {
    Cost {
        mana: f.cost.clone(),
        ..Cost::default()
    }
}

pub(super) fn own_entry(e: &Value) -> bool {
    let read = || {
        let z = text::only(e.get("ZoneChange")?, &["objects", "to"])?;
        (str_at(z, &["to"])? == "Battlefield").then_some(())?;
        text::filt(z.get("objects")?)
    };
    read() == Some(Filt::Same(Box::new(text::Sel::This)))
}
