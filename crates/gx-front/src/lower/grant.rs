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
use gx_ir::change::Change;
use gx_ir::keyword::Keyword;

/// The mechanics whose granted form is proved: each lowers to a trigger whose
/// look-back (CR 603.10a) or intervening "if" (CR 603.4) reads the grantee, in
/// `scenarios/702/` (persist and undying, evolve, afterlife) or has neither
/// (annihilator, battle cry, myriad, frenzy: its trigger reads only the attacker;
/// firebending: the same;
/// exploit: the grantee enters under the static, CR 603.6a). Cumulative upkeep, living weapon and
/// soulshift are refused until their own proofs land.
const GRANTABLE: [&str; 10] = [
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
];

/// The ability under any `WithPresentation` wrapper (CR 207.2c: ability words
/// and reminder wrappers have no rules meaning), plus whether a wrapper was
/// peeled off.
fn unwrap_presentation(mut a: &Value) -> (&Value, bool) {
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
    let _no_self_name = (kind(c) == Some("GrantAbility")).then(super::meld::hold_no_name);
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
        // A rule bit stays the grant itself, an ability that a later "loses
        // all abilities" removes (CR 613.1f, 613.7): `gx-compile` puts it in
        // layer 6. Any other rule (a combat check) holds as the granter's own.
        if rules.iter().all(|r| matches!(r, Change::Rule(_))) {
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
    matches!(
        c,
        Change::Rule(_)
            | Change::MaxBlockers(_)
            | Change::MinBlockers(_)
            | Change::BlockExtra(_)
            | Change::BlockedBy(_)
            | Change::CantBlock(_)
    )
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

/// The change a `GrantAbility` node's payload `a` lowers to.
pub(super) fn change(a: &Value) -> Result<Change, Refusal> {
    // CR 201.4, 201.5: a name inside a granted ability is the card named, not the
    // grantee referring to itself, so it stays a literal `Filter::Named`.
    let _no_self_name = super::meld::hold_no_name();
    let (inner, wrapped) = unwrap_presentation(a);
    match kind(inner) {
        Some("Activated" | "Triggered") => {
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
            super::ability::ability(inner).map(|x: Ability| Change::GrantAbility(Box::new(x)))
        }
        Some("Mechanic") => granted_mechanic(inner),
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
        // CR 702.22a, 613.1f: granted banding is a layer-6 keyword bit.
        Some(Ok(Ability::Keyword(Keyword::Banding))) => Ok(Change::GrantKeyword(Keyword::Banding)),
        Some(Ok(
            ab @ (Ability::Triggered { .. }
            | Ability::Keyword(Keyword::Annihilator(_) | Keyword::Myriad)),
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
        // choice lowers to the entry the mechanic prints; the compile reads
        // it as a grant on how the objects of the static enter.
        Some(Ok(ab @ (Ability::Enter(_) | Ability::Keyword(Keyword::ReadAhead)))) => {
            match mechanic_name(inner) {
                Some("Riot" | "Unleash" | "ReadAhead") => Ok(Change::GrantAbility(Box::new(ab))),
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
        Some(Err(r)) => Err(r),
        _ => Err("Change::GrantAbility".to_owned()),
    }
}

/// CR 113.10b, 613.1f: a granted outlast is its activated ability with the
/// grantee as its source, as a granted activated ability is; granted phasing
/// is a keyword bit. Any other such mechanic is refused by name: dethrone has
/// no keyword bit, and split second is not yet read from a static whose scope
/// is the stack. Granted dredge and encore are their keyword abilities.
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
        (n, _) => Err(format!("shape:granted {}", n.unwrap_or("?"))),
    }
}
