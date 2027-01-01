//! `Change::GrantAbility` (CR 613.1f, 113.10): a static that gives its
//! objects an activated or a triggered ability, `"<objects> have '<ability>'"`.
//!
//! The granted ability lowers as any ability of its kind does; the grantee is
//! its source (CR 113.10b), so `Source` in its body names the grantee. Any
//! other payload (a casting permission, a static, a mechanic outside
//! `GRANTABLE`) keeps its refusal by name. `gx-compile` serves a static grant of
//! a triggered ability; any other grant refuses there (`engine:granted ability kind`).

use super::{Refusal, args, kind};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::keyword::Keyword;
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope, StaticAbility};

/// The mechanics whose granted form is proved: each lowers to a trigger whose
/// look-back (CR 603.10a) or intervening "if" (CR 603.4) reads the grantee, in
/// `scenarios/702/` (persist and undying, evolve, afterlife) or has neither
/// (annihilator, battle cry, myriad, frenzy: its trigger reads only the attacker;
/// firebending: the same; melee, rampage, provoke, afflict, training, mentor and dethrone: the
/// same; poisonous reads the player its damage was dealt to; extort reads no object;
/// exploit, fabricate and living weapon: the grantee enters under the static, CR 603.6a; cumulative
/// upkeep and renown: the "if" and the counters are the grantee's own). Soulshift is refused until
/// its own proof lands.
const GRANTABLE: [&str; 23] = [
    "Annihilator",
    "Myriad",
    "Persist",
    "Undying",
    "Evolve",
    "Afterlife",
    "BattleCry",
    "Frenzy",
    "Exploit",
    "Firebending",
    "Melee",
    "Rampage",
    "Provoke",
    "Afflict",
    "Training",
    "Mentor",
    "Dethrone",
    "Poisonous",
    "Extort",
    "CumulativeUpkeep",
    "Renown",
    "Fabricate",
    "LivingWeapon",
];

/// The ability under any `WithPresentation` wrapper (CR 207.2c: ability words
/// and reminder wrappers have no rules meaning), plus whether a wrapper was
/// peeled off.
pub(super) fn unwrap_presentation(mut a: &Value) -> (&Value, bool) {
    let mut wrapped = false;
    while kind(a) == Some("WithPresentation") {
        let Some(next) = args(a).get("ability") else {
            break;
        };
        // The ability word is judged here: it carries no rule (CR 207.2c).
        let _ = args(a).get("label");
        a = next;
        wrapped = true;
    }
    (a, wrapped)
}

/// The mechanic's name of `a` (unwrapping `WithPresentation`), if it is one.
fn mechanic_name(a: &Value) -> Option<&str> {
    let (a, _) = unwrap_presentation(a);
    (kind(a) == Some("Mechanic")).then(|| args(a).get("mechanic").and_then(Value::str))?
}

/// The keyword that `c` gives, when the IR carries what it means as other abilities: the grantee has
/// it beside them, as a printed one (CR 613.1f, 113.10; [`super::dedup::printed_marker`]). `Some` of
/// `None` is the wrong lowering (scenario mutant): what the keyword means is given alone.
fn given_marker(c: &Value) -> Option<Option<Change>> {
    if kind(c) != Some("GrantAbility") {
        return None;
    }
    Some(match super::dedup::printed_marker(args(c))? {
        w @ Keyword::Word(_) => Some(Change::GrantAbility(Box::new(Ability::Keyword(w)))),
        _ if crate::toggle::on("granted-keyword-marker-dropped") => None,
        k => Some(Change::GrantKeyword(k)),
    })
}

/// The changes one change node `c` of a static or an effect lowers to: `one`
/// for every node but a `GrantAbility` whose payload triggers on any of several
/// events ("whenever this creature attacks or blocks, ...", CR 603.2), which is
/// one given ability for each event, split as a printed one is
/// (`super::anyof::abilities`, `shape:any of overlap` when one occurrence could
/// match two). All of them are changes of the one static or effect, so they
/// apply and end together (CR 611.2a, 113.1c). Wrong lowering (scenario
/// mutant): only the first event is given.
pub(super) fn expand(
    c: &Value,
    one: fn(&Value) -> Result<Change, Refusal>,
) -> Result<Vec<Change>, Refusal> {
    if kind(c) == Some("GrantAbility")
        && let Some(abs) = super::anyof::abilities(args(c))
    {
        let mut abs = abs?;
        if crate::toggle::on("given-or-trigger-first-event-only") {
            abs.truncate(1);
        }
        return Ok(abs
            .into_iter()
            .map(|x| Change::GrantAbility(Box::new(x)))
            .collect());
    }
    // CR 702.108a, 613.1f: granted prowess is the triggered ability, one for each grant
    // (CR 702.108b), beside the bit "a creature with prowess" reads.
    if kind(c) == Some("GrantKeyword")
        && kind(super::ability::keyword_node(args(c))) == Some("Prowess")
    {
        let mut out = vec![
            Change::GrantAbility(Box::new(super::mech::prowess())),
            Change::GrantKeyword(Keyword::Prowess),
        ];
        if crate::toggle::on("granted-prowess-is-a-word") {
            out.remove(0);
        }
        return Ok(out);
    }
    if let Some(m) = given_marker(c) {
        return Ok(std::iter::once(one(c)?).chain(m).collect());
    }
    if kind(c) == Some("LandTypes") {
        return super::cda::every_basic(args(c));
    }
    if kind(c) == Some("GrantAbility")
        && let Some(inner) = self_rules(args(c))
    {
        // Wrong lowering (scenario mutant): the grant gives nothing (a +0/+0).
        if crate::toggle::on("granted-self-rule-dropped") {
            return Ok(vec![Change::Pump {
                power: gx_ir::change::Amount::Fixed(0),
                toughness: gx_ir::change::Amount::Fixed(0),
            }]);
        }
        let rules = inner_rules(inner, one)?;
        // A rule bit or a blocker limit stays the grant itself, an ability that a
        // later "loses all abilities" removes (CR 613.1f, 613.7): `gx-compile`
        // puts it in layer 6. Any other rule (a combat check) holds as the
        // granter's own.
        if rules.iter().all(|r| {
            matches!(r, Change::Rule(x)
                if !super::rule::is_blocker_check(x) || matches!(&**x, Rule::MaxBlockers(_)))
        }) {
            return Ok(vec![Change::GrantAbility(Box::new(Ability::Static(
                gx_ir::statics::StaticAbility {
                    scope: gx_ir::statics::Scope::This,
                    changes: rules,
                    cond: None,
                },
            )))]);
        }
        return Ok(rules);
    }
    if kind(c) == Some("GrantAbility")
        && let Some(abs) = super::statics::conditional_list(args(c))
    {
        return Ok(abs?
            .into_iter()
            .map(|x| Change::GrantAbility(Box::new(x)))
            .collect());
    }
    one(c).map(|x| vec![x])
}

/// The changes of a granted static that says only what the grantee itself may
/// or may not do ("this creature can't be blocked", CR 613.1f, 113.10): its
/// subject is the source, i.e. the grantee, and every change is a rule.
fn self_rules(st: &Value) -> Option<&[Value]> {
    if kind(st) != Some("Static") {
        return None;
    }
    let a = args(st);
    let me = a.get("affected")?.get("Objects")?;
    if kind(me) != Some("One") || kind(args(me)) != Some("Source") {
        return None;
    }
    if a.get("kind").and_then(Value::str) != Some("Ordinary") {
        return None;
    }
    let ch = a.get("changes")?.arr()?;
    (!ch.is_empty() && ch.iter().all(|x| kind(x) == Some("Rule"))).then_some(ch)
}

/// A rule of the battlefield, which no layer orders: it holds for the grantee
/// as long as the grant does, so it is the same rule the granting static or
/// effect gives its objects directly (CR 613.1f; no layer runs after 6 for it).
fn is_unlayered(c: &Change) -> bool {
    matches!(c, Change::Rule(r) if !matches!(**r, Rule::NoCombatDamage))
}

/// The rules of a granted static as changes of the granting static or effect.
fn inner_rules(
    inner: &[Value],
    one: fn(&Value) -> Result<Change, Refusal>,
) -> Result<Vec<Change>, Refusal> {
    let mut out = Vec::new();
    for x in inner {
        let c = one(x)?;
        if !is_unlayered(&c) {
            return Err("Change::GrantAbility".to_owned());
        }
        out.push(c);
    }
    Ok(out)
}

/// A granted `Ordinary` self-static whose changes set the grantee's base power
/// and/or toughness to dynamic counts (CR 604.3a(5), 613.1f, 613.4b): lowers
/// to a non-CDA `StaticAbility` carrying `CdaChange::SetBasePtCount` (when
/// both sides equal one count) or `SetPowerCount` / `SetToughnessCount`.
/// `None` for any other static.
fn counted_self_pt(inner: &Value) -> Option<Result<Change, Refusal>> {
    let a = args(inner);
    if a.get("kind").and_then(Value::str) != Some("Ordinary") {
        return None;
    }
    let me = a.get("affected")?.get("Objects")?;
    if kind(me) != Some("One") || kind(args(me)) != Some("Source") {
        return None;
    }
    let chs = a.get("changes")?.arr()?;
    if chs.is_empty() || !chs.iter().all(|x| kind(x) == Some("SetBasePowerToughness")) {
        return None;
    }
    let (mut p_node, mut t_node) = (None, None);
    for x in chs {
        let xa = args(x);
        if let Some(p) = xa.get("power").filter(|v| !v.is_null())
            && p_node.replace(p).is_some()
        {
            return None;
        }
        if let Some(t) = xa.get("toughness").filter(|v| !v.is_null())
            && t_node.replace(t).is_some()
        {
            return None;
        }
    }
    if p_node.is_none() && t_node.is_none() {
        return None;
    }
    // Only handle dynamic counts here; fixed constants go through `ability::ability`.
    let is_dyn = |v: Option<&Value>| v.is_some_and(|x| kind(x) != Some("Constant"));
    if !is_dyn(p_node) && !is_dyn(t_node) {
        return None;
    }
    Some((|| {
        let p = p_node.map(super::filter::number).transpose()?;
        let t = t_node.map(super::filter::number).transpose()?;
        let wrap = |change| Change::Cda(Box::new(Cda { change, cda: false }));
        let changes = match (p, t) {
            (Some(pv), Some(tv)) if pv == tv => vec![wrap(CdaChange::SetBasePtCount(pv))],
            (Some(pv), Some(tv)) => vec![
                wrap(CdaChange::SetPowerCount(pv)),
                wrap(CdaChange::SetToughnessCount(tv)),
            ],
            (Some(pv), None) => vec![wrap(CdaChange::SetPowerCount(pv))],
            (None, Some(tv)) => vec![wrap(CdaChange::SetToughnessCount(tv))],
            (None, None) => return Err("Change::GrantAbility".to_owned()),
        };
        Ok(Change::GrantAbility(Box::new(Ability::Static(
            StaticAbility {
                scope: Scope::This,
                changes,
                cond: None,
            },
        ))))
    })())
}

/// "Clues you control have exalted" (CR 702.83a, 613.1f): a granted `Mechanic`
/// that lowers to the bare keyword `Exalted` (no cost, amount or filter) is the
/// layer 6 keyword grant, so the exalted trigger counts the instance (CR
/// 702.83b). `None` for any other granted payload.
fn exalted(payload: &Value) -> Option<Result<Change, Refusal>> {
    if kind(payload) != Some("Mechanic")
        || args(payload).get("mechanic").and_then(Value::str) != Some("Exalted")
    {
        return None;
    }
    Some(match super::mech::ability(payload)? {
        Ok(Ability::Keyword(Keyword::Exalted)) => Ok(Change::GrantKeyword(Keyword::Exalted)),
        Ok(_) => Err("Change::GrantAbility".to_owned()),
        Err(r) => Err(r),
    })
}

/// The change a `GrantAbility` node's payload `a` lowers to.
pub(super) fn change(a: &Value) -> Result<Change, Refusal> {
    if let Some(r) = exalted(a) {
        return r;
    }
    let (inner, wrapped) = unwrap_presentation(a);
    match kind(inner) {
        Some(
            "Activated" | "Triggered" | "Static" | "Conditional" | "Scoped" | "Casting" | "Enchant"
            | "Replacement",
        ) => {
            // CR 207.2c: an ability word or presentation wrapper has no rules
            // meaning; the granted ability lowers like the bare one. Wrong
            // lowering (scenario mutant): the wrapper is kept instead of
            // unwrapped, so the grant gives no ability (a +0/+0).
            if wrapped && crate::toggle::on("granted-presentation-kept") {
                return Ok(Change::Pump {
                    power: gx_ir::change::Amount::Fixed(0),
                    toughness: gx_ir::change::Amount::Fixed(0),
                });
            }
            if kind(inner) == Some("Static")
                && let Some(r) = counted_self_pt(inner)
            {
                return r;
            }
            if kind(inner) == Some("Enchant")
                || (kind(inner) == Some("Activated")
                    && args(inner).get("origin").and_then(Value::str) == Some("Equip"))
            {
                return match super::mech::ability(inner) {
                    Some(Ok(ab)) => Ok(Change::GrantAbility(Box::new(ab))),
                    Some(Err(r)) => Err(r),
                    None => Err("Change::GrantAbility".to_owned()),
                };
            }
            super::ability::ability(inner).map(|x: Ability| Change::GrantAbility(Box::new(x)))
        }
        Some("Mechanic") => granted_mechanic(inner),
        Some("ProtectionExcept") => {
            super::mech::protection_except(args(inner)).map(Change::GrantKeyword)
        }
        Some("AttackCap") => attack_cap(args(inner)),
        _ => Err("Change::GrantAbility".to_owned()),
    }
}

/// "No more than N creatures can attack this permanent each combat" (CR 508.1c), granted to a permanent.
fn attack_cap(a: &Value) -> Result<Change, Refusal> {
    let n = crate::lower::constant(a.get("amount").unwrap_or(&Value::Null))
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v > 0);
    let self_def = a
        .get("defender")
        .filter(|d| kind(d) == Some("Objects"))
        .map(args)
        .is_some_and(|o| kind(o) == Some("One") && kind(args(o)) == Some("Source"));
    match (n, self_def) {
        (Some(n), true) => Ok(Change::Rule(Box::new(
            gx_ir::rule::Rule::MaxAttackersOnSelf(n),
        ))),
        _ => Err("Change::GrantAbility".to_owned()),
    }
}

/// CR 113.10, 613.1f: a granted keyword mechanic that lowers to a triggered
/// ability is the same ability with the grantee as its source (CR 113.10b).
/// Only the mechanics in `GRANTABLE` (plus the proved entry, toxic, banding,
/// outlast and phasing cases) are served; any other is refused by name
/// (`shape:granted <mechanic>`).
fn granted_mechanic(inner: &Value) -> Result<Change, Refusal> {
    match super::mech::ability(inner) {
        // CR 702.22a, 702.83a-b, 613.1f: granted banding and exalted are layer-6 keywords.
        Some(Ok(Ability::Keyword(k @ (Keyword::Banding | Keyword::Exalted)))) => {
            Ok(Change::GrantKeyword(k))
        }
        Some(Ok(
            ab @ (Ability::Triggered { .. }
            | Ability::Keyword(Keyword::Annihilator(_) | Keyword::Myriad | Keyword::Dethrone)),
        )) => match mechanic_name(inner) {
            Some(n) if GRANTABLE.contains(&n) => Ok(Change::GrantAbility(Box::new(
                if crate::toggle::on("granted-mechanic-body-dropped") {
                    // The wrong compile: the trigger fires and does nothing.
                    match ab {
                        Ability::Triggered { event, .. } => Ability::Triggered {
                            event,
                            body: Default::default(),
                        },
                        other => other,
                    }
                } else {
                    ab
                },
            ))),
            n => Err(format!("shape:granted {}", n.unwrap_or("?"))),
        },
        // CR 614.1c, 702.136a, 702.98a, 702.155a: a granted "as it enters"
        // choice, or bloodthirst (702.54a), lowers to the entry the mechanic prints; the compile reads
        // it as a grant on how the objects of the static enter.
        Some(Ok(ab @ (Ability::Enter(_) | Ability::Keyword(Keyword::ReadAhead)))) => {
            match mechanic_name(inner) {
                Some("Riot" | "Unleash" | "ReadAhead" | "Bloodthirst") => {
                    Ok(Change::GrantAbility(Box::new(ab)))
                }
                n => Err(format!("shape:granted {}", n.unwrap_or("?"))),
            }
        }
        // CR 702.164a-b, 613.1f: toxic is a valued keyword whose instances
        // add, not a trigger; lower to `Change::GrantKeyword(Keyword::Toxic(n))`.
        Some(Ok(Ability::Keyword(Keyword::Toxic(n)))) => {
            let n = if crate::toggle::on("granted-toxic-always-one") {
                1
            } else {
                n
            };
            Ok(Change::GrantKeyword(Keyword::Toxic(n)))
        }
        Some(Ok(ab @ (Ability::Activated { .. } | Ability::Keyword(_)))) => {
            unit_or_activated(mechanic_name(inner), ab)
        }
        // CR 702.128a, 113.6b, 113.10: embalm given to a card of a graveyard.
        Some(Ok(ab @ Ability::Scoped(_))) if mechanic_name(inner) == Some("Embalm") => {
            Ok(Change::GrantAbility(Box::new(ab)))
        }
        // CR 702.81a, 702.133a, 702.138a, 702.89a, 613.1f: granted retrace, jump-start, escape and
        // umbra armor lower to the granted casting or replacement ability
        // (leaving convoke/improvise on their costred refusal).
        Some(Ok(ab @ Ability::Casting(_)))
            if matches!(
                mechanic_name(inner),
                Some("Retrace" | "JumpStart" | "Escape" | "Harmonize" | "Mayhem")
            ) =>
        {
            Ok(Change::GrantAbility(Box::new(ab)))
        }
        Some(Ok(ab @ Ability::Replacement(_))) if mechanic_name(inner) == Some("UmbraArmor") => {
            Ok(Change::GrantAbility(Box::new(ab)))
        }
        Some(Err(r)) => Err(r),
        _ => Err("Change::GrantAbility".to_owned()),
    }
}

/// CR 113.10b, 613.1f: a granted outlast is its activated ability with the
/// grantee as its source, as a granted activated ability is; granted phasing
/// is a keyword bit, and so is split second given to the spells on the stack. Any other such mechanic is
/// refused by name. Granted dredge, encore and unearth are their keyword abilities.
fn unit_or_activated(name: Option<&str>, ab: Ability) -> Result<Change, Refusal> {
    match (name, ab) {
        (
            Some("Outlast"),
            Ability::Activated {
                cost,
                mut limits,
                body,
            },
        ) => {
            // Wrong lowering (scenario mutant): not sorcery speed.
            if crate::toggle::on("granted-outlast-any-speed") {
                limits.sorcery = false;
            }
            Ok(Change::GrantAbility(Box::new(Ability::Activated {
                cost,
                limits,
                body,
            })))
        }
        (Some("Phasing"), Ability::Keyword(k)) => Ok(Change::GrantKeyword(
            // Wrong lowering (scenario mutant): the grant is haste.
            if crate::toggle::on("granted-phasing-is-haste") {
                Keyword::Haste
            } else {
                k
            },
        )),
        // CR 702.52a, 113.10: a static granting dredge lowers to the granted
        // keyword ability; `gx-compile::mech::dredge::grant` compiles the
        // graveyard-land static and refuses any other scope or effect.
        (Some("Dredge"), ab @ Ability::Keyword(Keyword::Dredge(_))) => {
            Ok(Change::GrantAbility(Box::new(ab)))
        }
        // CR 702.141a, 113.6b, 613.1f: a static granting encore lowers to the
        // granted keyword ability, its cost the grantee's own (#6278).
        (Some("Encore"), ab @ Ability::Keyword(Keyword::Encore(_) | Keyword::EncoreCost(_))) => {
            Ok(Change::GrantAbility(Box::new(ab)))
        }
        // CR 702.84a, 113.6b, 613.1f: a static giving unearth to cards of a graveyard; the cost is
        // the ability's own.
        (Some("Unearth"), ab @ Ability::Keyword(Keyword::Unearth(_))) => {
            Ok(Change::GrantAbility(Box::new(ab)))
        }
        // CR 702.94a, 113.10: a static giving miracle to cards of a hand; the cost is the ability's own.
        (Some("Miracle"), ab @ Ability::Keyword(Keyword::Miracle(_))) => {
            Ok(Change::GrantAbility(Box::new(ab)))
        }
        // CR 702.61a, 613.1f: granted split second is a keyword of the spell on the stack.
        (Some("SplitSecond"), Ability::Keyword(k)) => Ok(Change::GrantKeyword(k)),
        // CR 702.147a, 613.1f: granted decayed is a layer-6 keyword bit.
        (Some("Decayed"), Ability::Keyword(Keyword::Decayed)) => {
            Ok(Change::GrantKeyword(Keyword::Decayed))
        }
        (n, _) => Err(format!("shape:granted {}", n.unwrap_or("?"))),
    }
}
