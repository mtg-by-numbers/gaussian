//! `gx-front::lower::mech`: keyword mechanics the engine already runs,
//! lowered from card text (02 "Keyword expansion").
//!
//! Each mechanic goes one of three ways:
//!
//! - it carries a parameter the engine reads from the face: protection
//!   from colours (CR 702.16a), landwalk for a basic land type (702.14a),
//!   enchant (702.5a), equip and fortify (702.6a, 702.67a), devoid
//!   (702.114a), morph and disguise (702.37a, 702.168a) become a parameterised
//!   [`Keyword`];
//! - it expands into an ability the compiler already takes: outlast
//!   (702.107a) is a sorcery-speed `{cost}, {T}` ability that puts a +1/+1
//!   counter on its source;
//! - it needs engine work: every other mechanic name refuses the card as
//!   `engine:mechanic <name>` ([`missing`]), so the census counts it.
//!
//! A quality, host set or cost the engine cannot read refuses by a named
//! kind: `engine:protection quality`, `engine:landwalk variant`,
//! `engine:enchant filter`, `engine:equip variant`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::{announcement, cost};
use super::filter::{colour, filter};
use super::{Refusal, args, kind, null};
use crate::json::Value;
use gx_ir::ability::{Ability, AbilitySort, Limits, Repl, TriggerEvent};
use gx_ir::casting::{AltCost, Casting, Pips};
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Counter, Effect, Mana, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::keyword::{Hosts, KeptAuras, Keyword};
use gx_ir::statics::StaticCond;
use gx_ir::value::{Cmp, Value as Num};

mod arms;
pub mod kw2;
pub mod kw3;
pub mod renown;
mod unit;
use arms::{affinity, afterlife, enchant_player, hideaway, living_weapon, ninjutsu, reinforce};
use unit::{unit_casting, unit_keyword, unit_repl};

/// The `Ability::Mechanic` names that lower.
pub const MECHANICS: &[&str] = &[
    renown::NAME,
    "Annihilator",
    "StartYourEngines",
    "Outlast",
    "Fortify",
    "Soulshift",
    "Reinforce",
    "Afterlife",
    "TrampleOverPlaneswalkers",
    "Morph",
    "Megamorph",
    "Disguise",
    "Affinity",
    "Convoke",
    "Improvise",
    "Delve",
    "Retrace",
    "LivingWeapon",
    "Kicker",
    "Toxic",
    "Multikicker",
    "Exalted",
    "Hideaway",
    "ReadAhead",
    "Fuse",
    "Aftermath",
    "Phasing",
    "Decayed",
    "Dethrone",
    "Myriad",
    "SplitSecond",
    "UmbraArmor",
    "Ninjutsu",
    "CommanderNinjutsu",
    "Station",
    "Saddle",
    "Daybound",
    "Nightbound",
    "Banding",
    "Dredge",
    "SpliceOnto",
    "Ascend",
    "Exploit",
    "Storied",
    // Only as what a card in exile gains, `super::effect_on`; refused by name anywhere else.
    "BasicSuspend",
];

/// The alternative cost a mechanic name says (CR 118.9): how its cost is marked when it is paid,
/// and what "if its surge cost was paid" asks for.
pub(super) fn alt_cost(name: &str) -> Option<AltCost> {
    Some(match name {
        "Evoke" => AltCost::Evoke,
        "Impending" => AltCost::Impending,
        "Spectacle" => AltCost::Spectacle,
        "Surge" => AltCost::Surge,
        "Freerunning" => AltCost::Freerunning,
        "WebSlinging" => AltCost::WebSlinging,
        "Sneak" => AltCost::Sneak,
        "Prowl" => AltCost::Prowl,
        _ => return None,
    })
}

/// One `engine:mechanic <name>` refusal per mechanic name among a face's
/// kinds that does not lower (a name is vocabulary, `Mechanic::<name>`).
pub fn missing(kinds: &std::collections::BTreeSet<String>) -> impl Iterator<Item = Refusal> + '_ {
    kinds
        .iter()
        .filter_map(|k| k.strip_prefix("Mechanic::"))
        .filter(|m| !MECHANICS.contains(m) && !kw2::echo::lowers(m))
        .map(|m| format!("engine:mechanic {m}"))
}

/// The lowering of a mechanic ability, or `None` when `a` is not one.
pub fn ability(a: &Value) -> Option<Result<Ability, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    match kind(a)? {
        "Keyword" => {
            let k = super::ability::keyword_node(x);
            match kind(k)? {
                "Prowess" => Some(Ok(prowess())),
                _ => with_quality(k).map(|k| k.map(Ability::Keyword)),
            }
        }
        "Enchant" => Some(enchant(x.get("hosts")?).map(Ability::Keyword)),
        "Mechanic" => Some(mechanic(x)),
        "Activated" if x.get("origin").and_then(Value::str) == Some("Equip") => {
            Some(equip(x).map(Ability::Keyword))
        }
        _ => None,
    }
}

/// CR 702.108a: prowess expands into a trigger on casting a noncreature
/// spell that gives this creature +1/+1 until end of turn.
pub(super) fn prowess() -> Ability {
    let spells = kw2::prowess_spells();
    Ability::Triggered {
        event: TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells,
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::Continuous(Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes: vec![Change::Pump {
                    power: Amount::Fixed(1),
                    // The wrong compile gives no toughness (CR 702.108a).
                    toughness: Amount::Fixed(i16::from(!crate::toggle::on("prowess-no-toughness"))),
                }],
                on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            })],
            ..Default::default()
        },
    }
}

/// The colours of a protection quality (CR 702.16a): objects of one or
/// more colours, or each of several such qualities.
fn colours(p: &Value) -> Option<u8> {
    let (k, v) = match p.obj()? {
        [(k, v)] => (k.as_str(), v),
        _ => return None,
    };
    match k {
        "Each" => {
            let xs = v.arr()?;
            if xs.is_empty() {
                return None;
            }
            // Wrong compile (`cr_real_kw_c`): the shorthand "protection from each
            // colour" (CR 702.16h) leaves its last quality out.
            let keep = xs.len() - usize::from(crate::toggle::on("protection-each-drops-last"));
            xs.iter()
                .take(keep)
                .try_fold(0u8, |m, q| Some(m | colours(q)?))
        }
        "Objects" if v.get("kind").and_then(Value::str) == Some("Any") => {
            filter_colours(v.get("filter")?)
        }
        _ => None,
    }
}

fn filter_colours(f: &Value) -> Option<u8> {
    match kind(f)? {
        "Color" => Some(1 << colour(args(f).str()?)? as u8),
        "AnyOf" => {
            let xs = args(f).arr()?;
            if xs.is_empty() {
                return None;
            }
            xs.iter().try_fold(0u8, |m, x| Some(m | filter_colours(x)?))
        }
        _ => None,
    }
}

/// The filter of a protection quality that is not colours (CR 702.16a): the
/// quality's object filter over the objects it names (any object, or only
/// permanents, spells or cards), or one quality of an "each" list each, as
/// their union (a permanent protected from each of several qualities is
/// protected from any object matching one of them). A shape the front end
/// cannot lower refuses `engine:protection quality`.
pub(crate) fn qualities(p: &Value) -> Result<Filter, Refusal> {
    let (k, v) = match p.obj() {
        Some([(k, v)]) => (k.as_str(), v),
        _ => return Err("engine:protection quality".into()),
    };
    let f = match k {
        // "Protection from A and from B": the union of the qualities.
        "Each" => {
            let xs = v.arr().ok_or("engine:protection quality")?;
            if xs.is_empty() {
                return Err("engine:protection quality".into());
            }
            Filter::AnyOf(xs.iter().map(qualities).collect::<Result<Vec<_>, _>>()?)
        }
        "Objects" => {
            let q = v.get("filter").ok_or("engine:protection quality")?;
            let objs = v.get("kind").unwrap_or(&Value::Null);
            let (objs, q) = (super::filter::object_kind(objs)?, filter(q)?);
            // CR 702.16a: an exception to 109.2, a card type names cards outside the battlefield too.
            // Wrong lowering (scenario mutant): permanents alone.
            if objs == Filter::Permanent
                && names_a_type(&q)
                && !crate::toggle::on("protection-from-permanents-alone")
            {
                q
            } else {
                super::filter::and(objs, q)
            }
        }
        // CR 702.16k: from every object that player controls, whatever else it is.
        "Players" => Filter::Controller(match super::filter::player_set(v)? {
            PlayerSet::One(PlayerRef::Chosen) => Relation::ChosenPlayer,
            PlayerSet::Opponents(PlayerRef::You) => Relation::Opponent,
            _ => return Err("engine:protection quality".into()),
        }),
        _ => return Err("engine:protection quality".into()),
    };
    if empty_choice(&f) {
        return Err("engine:protection quality".into());
    }
    Ok(f)
}

/// Whether a quality says a card type, a subtype or a supertype (CR 702.16a).
fn names_a_type(f: &Filter) -> bool {
    match f {
        Filter::Type(_) | Filter::Subtype(_) | Filter::Supertype(_) => true,
        Filter::AllOf(xs) | Filter::AnyOf(xs) => xs.iter().any(names_a_type),
        _ => false,
    }
}

/// Whether a lowered quality is an empty choice: "from any of nothing" names
/// no quality, and a compiled filter with no clause matches every object.
fn empty_choice(f: &Filter) -> bool {
    match f {
        Filter::AnyOf(xs) | Filter::AllOf(xs) => xs.is_empty() || xs.iter().any(empty_choice),
        Filter::Not(x) => empty_choice(x),
        _ => false,
    }
}

pub(crate) fn protection(p: &Value) -> Result<Keyword, Refusal> {
    if let Some(m) = colours(p) {
        return Ok(Keyword::Protection(m));
    }
    if outside_identity(p) {
        return Ok(Keyword::ProtectionOutsideIdentity);
    }
    qualities(p)
        .map(|f| Keyword::ProtectionFrom(Box::new(f)))
        .map_err(|_| "engine:protection quality".into())
}

/// Whether the quality is every colour that the commanders of the ability's controller don't have in their
/// identity (CR 903.4).
fn outside_identity(p: &Value) -> bool {
    let Some([(k, v)]) = p.obj() else {
        return false;
    };
    let any = v.get("kind").and_then(Value::str) == Some("Any");
    let f = v.get("filter").unwrap_or(&Value::Null);
    k == "Objects"
        && any
        && kind(f) == Some("ColorOutsideCommanderIdentity")
        && kind(args(f)) == Some("AbilityController")
}

/// The colours by name, in the order they are written (CR 105.1).
pub(super) const COLOURS: [&str; 5] = ["White", "Blue", "Black", "Red", "Green"];

/// Whose colours the protection a change `c` gives is from, each of them (CR 702.16a, 105.2).
pub(super) enum ColoursOf<'a> {
    /// Those of the object the change affects, read anew at all times.
    Affected,
    /// Those of one object, named by this reference.
    One(&'a Value),
    /// Those among the objects of this set.
    Among(&'a Value),
}

/// The object or set whose colours the protection or the hexproof of the change `c` is from, and where `c` says it;
/// `None` for any other change.
fn colours_said(c: &Value) -> Option<(ColoursOf<'_>, &Value)> {
    let a = args(c);
    if kind(c) == Some("GrantAbility") && kind(a) == Some("ProtectionExcept") {
        let [said] = args(args(a).get("from")?).get("operands")?.arr()? else {
            return None;
        };
        let t = args(said);
        let [set] = t.get("operands")?.arr()? else {
            return None;
        };
        let among = t.get("form")?.str()? == "ColorsOfPermanents" && kind(set) == Some("Objects");
        return among.then_some((ColoursOf::Among(args(set)), said));
    }
    let p = super::ability::keyword_node(a);
    if kind(c) != Some("GrantKeyword") || !matches!(kind(p), Some("Protection" | "HexproofFrom")) {
        return None;
    }
    let said = args(p).get("Objects")?.get("filter")?;
    let of = match (kind(said)?, args(said)) {
        ("SharesColorWith", x) if kind(x) == Some("Affected") => ColoursOf::Affected,
        ("SharesColorWith", x) => ColoursOf::One(x),
        ("SharesColorWithAny", x) => ColoursOf::Among(x),
        _ => return None,
    };
    Some((of, said))
}

/// A keyword with a quality, as a printed ability or a grant names it: protection (CR 702.16a), a
/// landwalk (CR 702.14a) or "hexproof from" (CR 702.11d). `None` for any other keyword.
pub(super) fn with_quality(k: &Value) -> Option<Result<Keyword, Refusal>> {
    Some(match kind(k)? {
        "Protection" => protection(args(k)),
        "Landwalk" => landwalk(args(k)),
        "HexproofFrom" => qualities(args(k)).map(|f| Keyword::HexproofFrom(Box::new(f))),
        _ => return None,
    })
}

/// "Protection from each of its colours" or "hexproof from each of its colours" as five changes,
/// each with the test of its colour, that give it from that one colour while the object has it (CR
/// 702.16a, 702.11g, 105.2): an object of no
/// colour gives none. `None` for any other change.
pub(super) fn each_colour(c: &Value) -> Option<(ColoursOf<'_>, Vec<(Value, Value)>)> {
    let (of, said) = colours_said(c)?;
    let one = |n: &str| {
        let name = Value::Str(n.into());
        let test = node("Color", name);
        let in_place = if kind(said) == Some("Term") {
            let vocabulary = Value::Obj(vec![
                ("family".into(), Value::Str("Color".into())),
                ("form".into(), Value::Str(n.into())),
            ]);
            let mut t = super::anyof::with(args(said), "form", &Value::Str("Colors".into()));
            t = super::anyof::with(
                &t,
                "operands",
                &Value::Arr(vec![node("Vocabulary", vocabulary)]),
            );
            node("Term", t)
        } else {
            test.clone()
        };
        (test, put(c, said, &in_place))
    };
    // Wrong lowering (scenario mutant): only the first colour of the object counts.
    let n = if crate::toggle::on("protection-from-one-of-its-colours") {
        1
    } else {
        COLOURS.len()
    };
    Some((of, COLOURS.iter().rev().take(n).map(|n| one(n)).collect()))
}

/// `v` with the node `old`, one of its own, replaced by `new`.
fn put(v: &Value, old: &Value, new: &Value) -> Value {
    match v {
        _ if std::ptr::eq(v, old) => new.clone(),
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), put(x, old, new)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| put(x, old, new)).collect()),
        v => v.clone(),
    }
}

pub(super) fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![
        ("args".into(), a),
        ("kind".into(), Value::Str(k.into())),
    ])
}

/// "Protection from <quality>. This effect doesn't remove this Aura" (or "Auras"), CR 702.16n: a
/// colour, each colour, the chosen colour or card types, and the Auras it keeps.
pub(super) fn protection_except(a: &Value) -> Result<Keyword, Refusal> {
    let refused = || Refusal::from("engine:protection quality");
    super::statics::check_keys(a, &["from", "keeps"])?;
    let term = |v: &Value, family: &str| -> Option<(String, Vec<Value>)> {
        let x = (kind(v) == Some("Term")).then(|| args(v))?;
        (x.get("family")?.str()? == family).then_some(())?;
        let operands = x.get("operands").and_then(Value::arr).unwrap_or(&[]);
        Some((x.get("form")?.str()?.to_owned(), operands.to_vec()))
    };
    let (form, of) = a
        .get("from")
        .and_then(|f| term(f, "Protectable"))
        .ok_or_else(refused)?;
    let from = match (form.as_str(), of.as_slice()) {
        ("FromColor", [c]) => {
            let (form, names) = term(c, "ProtectableColor").ok_or_else(refused)?;
            let every = ["White", "Blue", "Black", "Red", "Green"];
            let named = |v: &Value| {
                let x = (kind(v) == Some("Vocabulary")).then(|| args(v))?;
                (x.get("family")?.str()? == "Color").then_some(())?;
                colour(x.get("form")?.str()?)
            };
            let colours: Option<Vec<_>> = match (form.as_str(), names.as_slice()) {
                ("TheChosenColor", []) => {
                    return kept(a)
                        .map(|k| Keyword::ProtectionKeeps(Box::new(Filter::ChosenColour), k));
                }
                ("AnyColor", []) => every.iter().map(|n| colour(n)).collect(),
                ("Colors", [_, ..]) => names.iter().map(named).collect(),
                _ => None,
            };
            let mut one = colours.ok_or_else(refused)?.into_iter().map(Filter::Colour);
            match (one.next(), one.len()) {
                (Some(c), 0) => c,
                (Some(c), _) => Filter::AnyOf(std::iter::once(c).chain(one).collect()),
                _ => return Err(refused()),
            }
        }
        ("FromTypes", [f]) if kind(f) == Some("Filter") => filter(args(f))?,
        _ => return Err(refused()),
    };
    kept(a).map(|k| Keyword::ProtectionKeeps(Box::new(from), k))
}

/// The attachments the protection `a` "doesn't remove": the Aura it is of, or every Aura. Any other set
/// refuses, that of its controller's which were attached before it too (CR 702.16p): timestamps don't tell
/// which those are, as an attachment that turns its face takes a new one.
fn kept(a: &Value) -> Result<KeptAuras, Refusal> {
    use super::filter::set;
    let keeps = a.get("keeps").unwrap_or(&Value::Null);
    let k = super::filter::object_kind(args(keeps).get("kind").unwrap_or(&Value::Null));
    let auras = k.map(|k| super::filter::and(k, Filter::Subtype("Aura".into())));
    match set(keeps) {
        Ok(ObjSet::One(ObjRef::Source)) => Ok(KeptAuras::Granter),
        Ok(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) if Ok(&filter) == auras.as_ref() => Ok(KeptAuras::All),
        _ => Err("engine:protection that keeps some attachments".into()),
    }
}

/// The basic land types, landwalk mask order (CR 205.3i).
pub(super) const BASICS: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// Islandwalk, the bit of the second of the [`BASICS`].
pub(super) const ISLANDWALK: u8 = 1 << 1;

/// Non-basic landwalk variant bytes carried in bits 5..=7 of
/// `Keyword::Landwalk(u8)` (CR 702.14a, 702.14b; bits 0..=4 hold basic land
/// types in WUBRG order). Equal to `gx_view::chars::landwalk_variant::* << 5`.
pub const LANDWALK_NONBASIC: u8 = 1 << 5;
/// Legendary landwalk (`Supertype::Legendary`).
pub const LANDWALK_LEGENDARY: u8 = 2 << 5;
/// Snow landwalk (`Supertype::Snow`).
pub const LANDWALK_SNOW: u8 = 3 << 5;
/// Desertwalk (`Subtype("Desert")`).
pub const LANDWALK_DESERT: u8 = 4 << 5;
/// Snow forestwalk (`AllOf([Snow, Forest])`).
pub const LANDWALK_SNOW_FOREST: u8 = 5 << 5;
/// Snow swampwalk (`AllOf([Snow, Swamp])`).
pub const LANDWALK_SNOW_SWAMP: u8 = 6 << 5;
/// Artifact landwalk (`CardType::Artifact`).
pub const LANDWALK_ARTIFACT: u8 = 7 << 5;

pub(crate) fn landwalk(f: &Value) -> Result<Keyword, Refusal> {
    use gx_ir::filter::{CardType, Supertype};
    let refused = || "engine:landwalk variant".to_owned();
    let parsed = filter(f).map_err(|_| refused())?;
    let byte = match &parsed {
        Filter::Subtype(s) => match BASICS.iter().position(|b| b == s) {
            Some(i) => 1u8 << i,
            None if s == "Desert" => LANDWALK_DESERT,
            None => return Err(refused()),
        },
        Filter::Supertype(Supertype::Legendary) => LANDWALK_LEGENDARY,
        Filter::Supertype(Supertype::Snow) => LANDWALK_SNOW,
        Filter::Type(CardType::Artifact) => LANDWALK_ARTIFACT,
        Filter::Not(inner) if matches!(inner.as_ref(), Filter::Supertype(Supertype::Basic)) => {
            LANDWALK_NONBASIC
        }
        Filter::AllOf(xs) if xs.len() == 2 => {
            let snow = xs.contains(&Filter::Supertype(Supertype::Snow));
            let forest = xs
                .iter()
                .any(|x| matches!(x, Filter::Subtype(s) if s == "Forest"));
            let swamp = xs
                .iter()
                .any(|x| matches!(x, Filter::Subtype(s) if s == "Swamp"));
            if snow && forest {
                LANDWALK_SNOW_FOREST
            } else if snow && swamp {
                LANDWALK_SNOW_SWAMP
            } else {
                return Err(refused());
            }
        }
        _ => return Err(refused()),
    };
    Ok(Keyword::Landwalk(byte))
}

/// Card types of a host filter: one type, any of several, or any permanent.
fn host_types(f: &Filter) -> Option<u16> {
    match f {
        Filter::Any | Filter::Permanent => Some(0),
        Filter::Type(t) => Some(1 << *t as u16),
        Filter::AnyOf(v) if v.is_empty() => None,
        Filter::AnyOf(v) => v.iter().try_fold(0u16, |m, x| match x {
            Filter::Type(t) => Some(m | 1 << *t as u16),
            _ => None,
        }),
        _ => None,
    }
}

fn hosts(f: &Filter) -> Option<Hosts> {
    if let Some(types) = host_types(f) {
        return Some(Hosts {
            types,
            controller: None,
        });
    }
    let Filter::AllOf(v) = f else { return None };
    let (c, rest): (Vec<_>, Vec<_>) = v.iter().partition(|x| matches!(x, Filter::Controller(_)));
    let (&[Filter::Controller(r)], [one]) = (c.as_slice(), rest.as_slice()) else {
        return None;
    };
    Some(Hosts {
        types: host_types(one)?,
        controller: Some(match r {
            Relation::You => Relation::You,
            Relation::Opponent => Relation::Opponent,
            // CR 115.1: an enchant restricted to any other player's
            // permanents is not a host set this path can name.
            _ => return None,
        }),
    })
}

/// Enchant (CR 702.5a): permanents of some card types, perhaps by their
/// controller; any other restriction is the one filter the Aura's target and
/// attachment test share (`Keyword::EnchantWhere`, D-FILT-1). Enchant player
/// and graveyard cards are not built.
fn enchant(h: &Value) -> Result<Keyword, Refusal> {
    let refused = || "engine:enchant filter".to_owned();
    if let Some(p) = h.get("Players") {
        return enchant_player(p);
    }
    let f = filter(h.get("Permanents").ok_or_else(refused)?)?;
    match hosts(&f) {
        Some(h) => Ok(Keyword::Enchant(h)),
        None if !empty_choice(&f) => Ok(Keyword::EnchantWhere(Box::new(f))),
        None => Err(refused()),
    }
}

/// The one mana part of a cost with no `{X}`, if that is all it is.
fn mana_only(c: &Cost) -> Option<ManaCost> {
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 => Some(*m),
        _ => None,
    }
}

/// Whether an instruction's `result` id is one the release marks as read by no
/// later instruction (`0x8000_0000` and above, as the lanes test it): an attach
/// whose outcome something reads is not the plain equip (CR 702.6a, 608.2c).
fn unread_result(r: Option<&Value>) -> bool {
    let r = r.and_then(|r| {
        r.uint()
            .or_else(|| r.int().and_then(|i| u64::try_from(i).ok()))
    });
    r.is_some_and(|r| r >= 0x8000_0000)
}

/// Equip's `Attach` operation attaches the source to its one target (CR 702.6a).
fn attaches_source_to_target0(op: &Value) -> bool {
    if kind(op) != Some("Attach") {
        return false;
    }
    let op_args = args(op);
    let attachments = op_args.get("attachments").unwrap_or(&Value::Null);
    let host = op_args.get("host").unwrap_or(&Value::Null);
    kind(attachments) == Some("One")
        && super::filter::obj_ref(args(attachments)) == Ok(ObjRef::Source)
        && super::filter::obj_ref(host) == Ok(ObjRef::Target(0))
}

/// Equip (CR 702.6a): its cost, sorcery timing, one target "creature you
/// control" (perhaps with a limit on it, CR 702.6c), attach the source to it.
/// Plain mana and no limit is `Keyword::Equip`; any other cost, a limit on
/// the target, or "only once each turn" (CR 602.5b), is `Keyword::EquipWhere`. An `{X}` cost, a target of another
/// kind and any other limit on the ability are variants the engine does not run.
fn equip(x: &Value) -> Result<Keyword, Refusal> {
    let refused = || "engine:equip variant".to_owned();
    let mut paid = cost(x.get("cost").unwrap_or(&Value::Null))?;
    let targets = announcement(x.get("announcement"))?;
    let yours = Filter::AllOf(yours_parts().to_vec());
    let [t] = targets.as_slice() else {
        return Err(refused());
    };
    if t.kind != TargetKind::Object(Zone::Battlefield) {
        return Err(refused());
    }
    let (l, red) = super::activators::limits(x.get("limits"))?;
    paid.parts.extend(red);
    let sorcery = l
        == Limits {
            sorcery: true,
            once_each_turn: l.once_each_turn,
            cond: None,
            ..Limits::default()
        };
    let attach = x
        .get("body")
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
        .is_some_and(|i| {
            matches!(i, [e] if kind(e) == Some("Effect")
                && unread_result(args(e).get("result"))
                && attaches_source_to_target0(args(e).get("operation").unwrap_or(&Value::Null)))
        });
    if !(sorcery && attach) {
        return Err(refused());
    }
    match (mana_only(&paid), t.filter == yours && !l.once_each_turn) {
        (Some(m), true) => Ok(Keyword::Equip(m)),
        _ => {
            // CR 702.6a, 702.6c: "you control" holds beside any limit; a
            // subtype-only equip ("equip Pirate") implies a creature, which
            // `gx-compile::mech::equip_row` enforces alongside `Controller(You)`.
            let Filter::AllOf(parts) = &t.filter else {
                return Err(refused());
            };
            let has = |f: &Filter| parts.contains(f);
            let target_ok =
                has(&yours_parts()[0]) || parts.iter().any(|f| matches!(f, Filter::Subtype(_)));
            if !(target_ok && has(&yours_parts()[1])) {
                return Err(refused());
            }
            Ok(Keyword::EquipWhere {
                cost: paid,
                target: Box::new(t.filter.clone()),
                once_each_turn: l.once_each_turn,
            })
        }
    }
}

fn yours_parts() -> [Filter; 2] {
    [
        Filter::Type(gx_ir::filter::CardType::Creature),
        Filter::Controller(Relation::You),
    ]
}

/// The Station ability (CR 702.184a).
///
/// An activated ability: tap another untapped creature you control to put
/// charge counters on this permanent equal to that creature's power, at sorcery
/// speed. The cost records the tapped creature, and its power is read as
/// the ability resolves, else the number paid stands if it left (CR 608.2h); a
/// negative number puts none (CR 107.1b). `None` for a mechanic that carries a cost, a filter
/// or an amount.
fn station(x: &Value) -> Option<Ability> {
    if !(null(x.get("cost")) && null(x.get("filter")) && null(x.get("amount"))) {
        return None;
    }
    let other = Filter::AllOf(vec![
        Filter::Type(gx_ir::filter::CardType::Creature),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    Some(Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::TapUntapped {
                count: 1,
                set: ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter: other,
                },
            }],
        },
        limits: Limits {
            sorcery: true,
            ..Limits::default()
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddCounters {
                on: ObjSet::One(ObjRef::Source),
                counter: Counter::Charge,
                // Wrong compile (`cr_702_real_b`): one counter, whatever the
                // tapped creature's power.
                count: if crate::toggle::on("station-puts-one-counter") {
                    Num::Fixed(1)
                } else {
                    Num::Expr(Box::new(gx_ir::arith::Expr::Of(
                        Prop::StationPower,
                        ObjRef::Paid(0),
                    )))
                },
            }],
            ..Default::default()
        },
    })
}

/// CR 702.107a: outlast: pay the cost and tap to put a +1/+1 counter on this permanent, at sorcery speed.
fn outlast(cost: ManaCost) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(cost), CostPart::Tap],
        },
        limits: Limits {
            sorcery: true,
            sort: Some(AbilitySort::Outlast),
            ..Limits::default()
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddCounters {
                on: ObjSet::One(ObjRef::Source),
                counter: Counter::PlusOne,
                count: Num::Fixed(1),
            }],
            ..Default::default()
        },
    }
}

/// An `Ability::Mechanic`: outlast expands into its ability, fortify
/// carries its cost; every other name is engine work.
fn mechanic(x: &Value) -> Result<Ability, Refusal> {
    let name = x.get("mechanic").and_then(Value::str).unwrap_or("?");
    let refused = || format!("engine:mechanic {name}");
    let c = || -> Result<ManaCost, Refusal> {
        mana_only(&cost(x.get("cost").unwrap_or(&Value::Null))?).ok_or_else(refused)
    };
    match name {
        "Outlast" => Ok(outlast(c()?)),
        // CR 702.184a: tap another creature, charge counters equal to its power.
        "Station" => station(x).ok_or_else(refused),
        "Saddle" => super::ability::tapcost::saddle(x).ok_or_else(refused),
        "Fortify" => Ok(Ability::Keyword(Keyword::Fortify(c()?))),
        // CR 702.46a: a dies trigger that may return a Spirit card of mana
        // value N or less from the graveyard to hand.
        "Soulshift" => {
            if !null(x.get("cost")) || !null(x.get("filter")) {
                return Err(refused());
            }
            let n = kw2::soulshift_amount(x).ok_or_else(refused)?;
            Ok(Ability::Triggered {
                event: TriggerEvent::ZoneChange {
                    from: Some(Zone::Battlefield),
                    to: Zone::Graveyard,
                    objects: Filter::SameObject(ObjRef::Source),
                },
                body: Body {
                    targets: vec![Target {
                        kind: TargetKind::Object(Zone::Graveyard),
                        filter: Filter::AllOf(vec![
                            Filter::Owner(Relation::You),
                            Filter::Subtype("Spirit".to_owned()),
                            Filter::Compare(
                                Prop::ManaValue,
                                Cmp::Le,
                                Num::Fixed(kw2::soulshift_bound(n)),
                            ),
                        ]),
                        players: Players::All,
                    }],
                    effects: vec![Effect::May(vec![Effect::Move(
                        ObjSet::One(ObjRef::Target(0)),
                        kw2::soulshift_to(),
                    )])],
                    ..Default::default()
                },
            })
        }
        // CR 702.77a: "[Cost], Discard this card: Put N +1/+1 counters on
        // target creature." Functions only from a player's hand (CR 113.6b).
        "Reinforce" => reinforce(x, &refused, &c),
        // CR 702.49a, 702.49c: "[Cost], Return an unblocked attacker you
        // control to hand: Put this card onto the battlefield from your hand
        // tapped and attacking."
        // 702.49d: the commander form also works from the command zone.
        "Ninjutsu" | "CommanderNinjutsu" => ninjutsu(x, &refused, &c, name == "CommanderNinjutsu"),
        // CR 702.135a: a dies trigger that creates N 1/1 white and black
        // flying Spirit tokens.
        "Afterlife" => afterlife(x, &refused),
        // CR 702.19c: trample over planeswalkers.
        "TrampleOverPlaneswalkers" => unit_keyword(x, Keyword::TrampleOverPlaneswalkers, &refused),
        // CR 702.37a, 702.37b, 702.168a, 708.4: morph, megamorph, disguise —
        // cast face down for {3} (disguise with ward {2}), turn face up for
        // the keyword's cost (megamorph adds a +1/+1 counter).
        "Morph" | "Megamorph" | "Disguise" => {
            if !null(x.get("amount")) || !null(x.get("filter")) {
                return Err(refused());
            }
            let k = Box::new(cost(x.get("cost").unwrap_or(&Value::Null))?);
            if k.parts.is_empty() {
                return Err(refused());
            }
            let kw = match name {
                "Morph" => Keyword::Morph(k),
                "Megamorph" => Keyword::Megamorph(k),
                _ => Keyword::Disguise(k),
            };
            Ok(Ability::Keyword(kw))
        }
        // CR 702.41a: affinity for a card type or subtype — costs {1} less to
        // cast for each matching permanent its caster controls.
        "Affinity" => affinity(x, &refused),
        // CR 702.51a: convoke — tapping an untapped creature pays for {1} or
        // one mana of that creature's colour.
        "Convoke" => unit_casting(x, Casting::Convoke, &refused),
        // CR 702.126a: improvise — tapping an untapped artifact pays for {1}.
        "Improvise" => unit_casting(x, Casting::Improvise, &refused),
        // CR 702.66a: delve — exiling a card from your graveyard pays for {1}.
        "Delve" => unit_casting(x, Casting::Delve, &refused),
        // CR 702.81a: retrace — cast this card from your graveyard by
        // discarding a land card as an additional cost.
        "Retrace" => unit_casting(x, Casting::Retrace, &refused),
        // CR 702.92a: living weapon — when this Equipment enters, create a 0/0
        // black Phyrexian Germ creature token, then attach this Equipment to it.
        "LivingWeapon" => living_weapon(x, &refused),
        // CR 702.33a, 702.33b: optional additional kicker mana cost.
        "Kicker" => kicker_cost(x, &refused, &c)
            .map(|pips| Ability::Casting(Box::new(Casting::Kicker(pips)))),
        // CR 702.33c: optional additional cost paid any number of times.
        "Multikicker" => kicker_cost(x, &refused, &c)
            .map(|pips| Ability::Casting(Box::new(Casting::Multikicker(pips)))),
        // CR 702.164a: printed or granted toxic N.
        "Toxic" => kw2::toxic(x, &refused),
        "Dredge" => kw2::dredge(x), // CR 702.52a
        // CR 702.47a: splice onto a subtype or instant-or-sorcery for a mana cost.
        "SpliceOnto" => kw2::splice::splice(x),
        // CR 702.86a: printed or granted annihilator N.
        "Annihilator" => kw2::annihilator(x, &refused),
        // CR 702.75a: an enters trigger that looks at the top N cards, exiles
        // one face down and bottoms the rest at random. The first link id is 0: the face's own
        // hideaway pair is the only one it prints.
        "Hideaway" => hideaway(x, &refused),
        // CR 702.112a: renown N.
        renown::NAME => renown::renown(x, &refused),
        // CR 702.89a: umbra armor — if enchanted permanent would be destroyed,
        // instead remove all damage marked on it and destroy this Aura.
        "UmbraArmor" => unit_repl(x, Repl::UmbraArmor, &refused),
        // CR 702.131b: a permanent's ascend is a static ability with no change
        // of its own; the engine hands out the blessing.
        "Ascend" => unit::watch(x, StaticCond::TenPermanents, &refused),
        // CR 702.195a: storied is the same with an enduring story.
        "Storied" => unit::watch(x, StaticCond::Storied, &refused),
        // CR 702.110a: "when this enters, you may sacrifice a creature".
        "Exploit" => unit::exploit(x, &refused),
        _ => match plain_keyword(name) {
            Some(k) => unit_keyword(x, k, &refused),
            None => kw2::echo::mechanic(name, x).unwrap_or_else(|| Err(refused())),
        },
    }
}

/// The mechanics that lower to a unit [`Keyword`] with no cost, amount or
/// filter. Redundant second instances are dropped by
/// `dedup::keyword_redundant`.
fn plain_keyword(name: &str) -> Option<Keyword> {
    Some(match name {
        // CR 702.83a: exalted.
        "Exalted" => Keyword::Exalted,
        // CR 702.105a: dethrone (each instance triggers separately, 702.105b).
        "Dethrone" => Keyword::Dethrone,
        // CR 702.116a: myriad (each instance triggers separately, 702.116b).
        "Myriad" => Keyword::Myriad,
        // CR 702.26: phasing.
        "Phasing" => Keyword::Phasing,
        // CR 702.61a: split second (CR 702.61c: a second instance is redundant).
        "SplitSecond" => Keyword::SplitSecond,
        // CR 702.147a: decayed.
        "Decayed" => Keyword::Decayed,
        // CR 702.102a: fuse (a split card's two halves cast together from hand).
        "Fuse" => Keyword::Fuse,
        // CR 702.127a: aftermath (cast only from the graveyard; the right half).
        "Aftermath" => Keyword::Aftermath,
        // CR 702.155a: read ahead (CR 702.155c: a second instance is redundant).
        "ReadAhead" => Keyword::ReadAhead,
        // CR 702.145a: daybound and nightbound (a second instance is redundant).
        "Daybound" => Keyword::Daybound,
        "Nightbound" => Keyword::Nightbound,
        // CR 702.179a: start your engines! (a second instance is redundant).
        "StartYourEngines" => Keyword::StartYourEngines,
        // CR 702.22a: banding (CR 702.22m: a second instance is redundant).
        "Banding" => Keyword::Banding,
        _ => return None,
    })
}

/// The cost of the `Kicker` and `Multikicker` arms of [`mechanic`] (CR
/// 702.33a, 702.33b, 702.33c): mana-only, fixed-pip cost without `{X}` or
/// hybrid/Phyrexian symbols, coloured pips first and generic last.
fn kicker_cost(
    x: &Value,
    refused: &dyn Fn() -> Refusal,
    c: &dyn Fn() -> Result<ManaCost, Refusal>,
) -> Result<Pips, Refusal> {
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let m = c()?;
    if !m.flex.is_empty() || m.snow > 0 {
        return Err(refused());
    }
    Ok(pips(&m.pips, m.generic))
}

/// The cost of a `CostBranch` ability with keyword `Kicker` (`kicker_branch`):
/// the same mana-only shape, and the same refusal name, as the `Kicker`
/// mechanic's (CR 702.33a, 702.33b).
pub(crate) fn branch_kicker_cost(x: &Value) -> Result<Pips, Refusal> {
    let refused = || "engine:mechanic Kicker".to_owned();
    let c = || -> Result<ManaCost, Refusal> {
        mana_only(&cost(x.get("cost").unwrap_or(&Value::Null))?).ok_or_else(refused)
    };
    kicker_cost(x, &refused, &c)
}

/// A kicker cost's [`Pips`] from its W, U, B, R, G, C pip counts and its
/// generic mana: coloured pips in that order, generic last.
pub(crate) fn pips(coloured: &[u8; 6], generic: u8) -> Pips {
    const MANA: [Mana; 6] = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G, Mana::C];
    let mut out: Pips = Vec::new();
    for (i, &n) in coloured.iter().enumerate() {
        if n > 0 {
            out.push((Some(MANA[i]), n));
        }
    }
    if generic > 0 {
        out.push((None, generic));
    }
    out
}

/// The kicker costs of a face's abilities `abs`, in card order (CR
/// 702.33b): one entry per `Kicker` mechanic, empty for one that does not
/// lower (the face refuses on it anyway), so an index is the engine's kick
/// bit.
pub(crate) fn kicker_costs(abs: &[Value]) -> Vec<Pips> {
    let mut out = Vec::new();
    for a in abs {
        let mut a = a;
        while kind(a) == Some("WithPresentation") {
            match args(a).get("ability") {
                Some(x) => a = x,
                None => break,
            }
        }
        let x = args(a);
        if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some("Kicker") {
            continue;
        }
        let refused = || "engine:mechanic Kicker".to_owned();
        let c = || -> Result<ManaCost, Refusal> {
            mana_only(&cost(x.get("cost").unwrap_or(&Value::Null))?).ok_or_else(refused)
        };
        out.push(kicker_cost(x, &refused, &c).unwrap_or_default());
    }
    out
}
