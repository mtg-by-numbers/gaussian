//! Which cards each proof template takes, and which abilities may stand beside the played one.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::Made;
use super::board::{QUIET, Stock};
use super::cases::{Opener, every, every_beside, kicked};
use super::cost::{Cost, cost};
use super::standing::beside;
use super::text::{self, Filt};
use crate::template::face::{Ab, Face, at, str_at};
use gx_front::json::Value;

/// Why a card of a template's kind has no case: another ability of it could act.
pub(super) const BESIDE: &str = "another ability could act";
/// Why a card of a template's kind has no case: the reader does not know a word of its text.
pub(super) const UNREAD: &str = "its text is not read";

/// Mechanics that act only in combat, from another zone, as another way to cast the card, or as
/// its source leaves.
const ASIDE: &[&str] = &[
    "Annihilator",
    "BattleCry",
    "Bestow",
    "Bushido",
    "Dash",
    "Disguise",
    "Embalm",
    "Encore",
    "Escape",
    "Eternalize",
    "Exalted",
    "Foretell",
    "Madness",
    "Megamorph",
    "Mentor",
    "Morph",
    "Myriad",
    "Ninjutsu",
    "Persist",
    "Plot",
    "Prototype",
    "Recover",
    "Reinforce",
    "Retrace",
    "Scavenge",
    "Soulshift",
    "Spectacle",
    "Suspend",
    "Toxic",
    "Transmute",
    "UmbraArmor",
    "Undying",
    "Unearth",
    "Flanking",
];

/// Whether an ability beside the one a case is about does nothing in it.
pub(super) fn idle(a: &Ab) -> bool {
    match a.kind.as_str() {
        "Keyword" => a.keyword().is_some_and(|k| QUIET.contains(&k)),
        "Activated" => true,
        "Mechanic" => {
            let m = str_at(&a.value, &["mechanic"]);
            m.is_some_and(|m| ASIDE.contains(&m))
        }
        // Works from a hand or a graveyard only.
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

/// An event that does not happen in a main phase in which nobody attacks and the source stays.
fn quiet_event(e: &Value) -> bool {
    // No spell is cast while the source is on the battlefield.
    let never = ["Turn", "Attack", "Pair", "Spell"];
    if never.iter().any(|k| e.get(k).is_some()) {
        return true;
    }
    if let Some(any) = e.get("AnyOf") {
        return any.arr().is_some_and(|a| a.iter().all(quiet_event));
    }
    if let Some(p) = e.get("Player") {
        return str_at(p, &["event"]) == Some("Attacks");
    }
    if let Some(o) = e.get("Object") {
        let ev = str_at(o, &["event"]);
        let own =
            o.get("objects").and_then(text::filt) == Some(Filt::Same(Box::new(text::Sel::This)));
        return ev.is_some_and(|e| {
            let fight = "Attacks Blocks BecomesBlocked AttacksOrBlocks AttacksAlone TurnsFaceUp";
            fight.split(' ').any(|x| x == e) || own && e == "LeavesBattlefield"
        });
    }
    if let Some(d) = e.get("Damage") {
        return str_at(d, &["kind"]) == Some("Combat");
    }
    if let Some(z) = e.get("ZoneChange") {
        return str_at(z, &["from"]) == Some("Battlefield")
            && z.get("objects").and_then(text::filt)
                == Some(Filt::Same(Box::new(text::Sel::This)));
    }
    false
}

/// An instant or sorcery with one spell ability this reader knows: cast, it does what it says
/// and goes to its owner's graveyard.
pub fn spell(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    if !f.is("Instant") && !f.is("Sorcery") {
        return Made::default();
    }
    let read = || {
        // A legendary one needs a legendary creature (CR 205.4e).
        let plain = f.supertypes.is_empty() && f.types.len() == 1;
        plain.then_some(()).ok_or("another type or supertype")?;
        // No mana cost at all: it cannot be cast for one (CR 202.1b).
        (!f.cost.is_empty()).then_some(()).ok_or("no mana cost")?;
        let (one, rest): (Vec<&Ab>, Vec<&Ab>) = f.abilities.iter().partition(|a| a.kind == "Spell");
        let [a] = one[..] else {
            return Err("not one spell ability");
        };
        let (more, rest): (Vec<&Ab>, Vec<&Ab>) =
            (rest.into_iter()).partition(|a| a.value.get("AdditionalCost").is_some());
        let quiet = |a: &&Ab| is_kicker(a) || idle(a) && a.kind != "Triggered";
        let alone = rest.iter().all(quiet);
        alone.then_some(()).ok_or(BESIDE)?;
        let more = more.iter().map(|a| additional(&a.value));
        let more: Vec<Cost> = more.collect::<Option<_>>().ok_or(UNREAD)?;
        let v = text::only(&a.value, &["announcement", "body"]).ok_or(UNREAD)?;
        let whole = |cost: Cost| more.iter().fold(cost, |all, one| all.plus(one));
        let kicker = kicker(f).ok_or(UNREAD)?;
        let mut out = kicked(kicker.as_ref(), &whole(printed_cost(f)), |cost, kick| {
            every_beside(stock, i, f, Opener::Spell, (cost, &[], kick), v)
        })?;
        for a in rest {
            if let Some(cost) = flashback(&a.value) {
                let again = every(stock, i, f, Opener::Flashback, &whole(cost), v);
                out.extend(again?);
            }
        }
        Ok(out)
    };
    read().into()
}

pub(super) fn is_kicker(a: &Ab) -> bool {
    a.kind == "Mechanic" && str_at(&a.value, &["mechanic"]) == Some("Kicker")
}

/// The additional cost of a card with kicker (CR 702.33a): `Some(None)` for a card without one,
/// `None` for two of them or a cost the reader does not know.
pub(super) fn kicker(f: &Face) -> Option<Option<Cost>> {
    let all: Vec<&Ab> = f.abilities.iter().filter(|a| is_kicker(a)).collect();
    match all[..] {
        [] => Some(None),
        [a] => cost(text::only(&a.value, &["cost", "mechanic"])?.get("cost")?).map(Some),
        _ => None,
    }
}

/// A cost every caster must pay besides the mana (CR 601.2f, 118.8).
fn additional(v: &Value) -> Option<Cost> {
    let a = text::only(v, &["AdditionalCost"])?.get("AdditionalCost")?;
    text::only(a, &["cost", "repetition"])?;
    (str_at(a, &["repetition"])? == "Once").then_some(())?;
    cost(a.get("cost")?)
}

/// The cost of casting it from the graveyard with flashback (CR 702.34a).
fn flashback(v: &Value) -> Option<Cost> {
    let p = v.get("Permission")?;
    let exiled = str_at(p, &["leave_stack"])? == "Exile";
    (exiled && str_at(p, &["origin"])? == "Flashback").then_some(())?;
    cost(p.get("cost")?)
}

/// A permanent with one ability that triggers as it enters: cast, it enters with what is printed
/// on it, and the trigger does what it says.
pub fn enters(stock: &Stock<'_>, i: usize, f: &Face) -> Made {
    let any = |s: &str| s.split(' ').any(|t| f.is(t));
    let own = |a: &&Ab| a.kind == "Triggered" && a.value.get("event").is_some_and(own_entry);
    let (one, rest): (Vec<&Ab>, Vec<&Ab>) = f.abilities.iter().partition(own);
    if one.is_empty() {
        return Made::default();
    }
    let read = || {
        let kind = any("Creature Artifact Enchantment")
            && !any("Land Planeswalker Battle")
            && !f.subtypes.iter().any(|s| s == "Aura" || s == "Vehicle")
            && (!f.is("Creature") || f.size.is_some_and(|(_, t)| t > 0));
        kind.then_some(()).ok_or("another type or size")?;
        let [a] = one[..] else {
            return Err("two abilities trigger");
        };
        let mut there = Vec::new();
        for a in rest.iter().filter(|a| !idle(a) && !is_kicker(a)) {
            there.extend(beside(a, true).ok_or(BESIDE)?);
        }
        let v = text::only(&a.value, &["announcement", "body", "event", "limits"]);
        let v = v.filter(|v| {
            v.get("limits")
                .and_then(|l| text::only(l, &["intervening_if"]))
                .is_some()
        });
        let v = v.ok_or(UNREAD)?;
        let kicker = kicker(f).ok_or(UNREAD)?;
        kicked(kicker.as_ref(), &printed_cost(f), |cost, kick| {
            every_beside(stock, i, f, Opener::Enters, (cost, &there, kick), v)
        })
    };
    read().into()
}

pub(super) fn printed_cost(f: &Face) -> Cost {
    Cost {
        mana: f.cost.clone(),
        ..Cost::default()
    }
}

/// Whether the event is the source's own entering.
pub(super) fn own_entry(e: &Value) -> bool {
    let read = || {
        let z = text::only(e.get("ZoneChange")?, &["objects", "to"])?;
        (str_at(z, &["to"])? == "Battlefield").then_some(())?;
        text::filt(z.get("objects")?)
    };
    read() == Some(Filt::Same(Box::new(text::Sel::This)))
}
