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
use gx_ir::ability::{Ability, Limits, TriggerEvent};
use gx_ir::casting::{Casting, Pips};
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{
    Body, Counter, Destination, Effect, Mana, Players, Recipient, Target, TargetKind,
};
use gx_ir::filter::{
    CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone,
};
use gx_ir::keyword::{Hosts, Keyword};
use gx_ir::library::Library;
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::{Cmp, Value as Num};

mod kw2;

/// The kinds this module lowers (added to the lowering's own list).
pub const LOWERED: &[&str] = &[
    "Ability::Enchant",
    "Ability::Mechanic",
    "ActivationOrigin::Equip",
    "Operation::Attach",
    "EnchantHosts::Permanents",
    "Keyword::Protection",
    "Keyword::Landwalk",
    "Keyword::Devoid",
    "Keyword::Prowess",
    "Protection::Objects",
    "Protection::Each",
];

/// The `Ability::Mechanic` names that lower.
pub const MECHANICS: [&str; 20] = [
    "Outlast",
    "Fortify",
    "Soulshift",
    "Reinforce",
    "Afterlife",
    "TrampleOverPlaneswalkers",
    "Morph",
    "Disguise",
    "Affinity",
    "Convoke",
    "Improvise",
    "LivingWeapon",
    "Kicker",
    "Toxic",
    "Multikicker",
    "Exalted",
    "Hideaway",
    "ReadAhead",
    "Fuse",
    "Aftermath",
];

/// One `engine:mechanic <name>` refusal per mechanic name among a face's
/// kinds that does not lower (a name is vocabulary, `Mechanic::<name>`).
pub fn missing(kinds: &std::collections::BTreeSet<String>) -> impl Iterator<Item = Refusal> + '_ {
    kinds
        .iter()
        .filter_map(|k| k.strip_prefix("Mechanic::"))
        .filter(|m| !MECHANICS.contains(m))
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
                "Protection" => Some(protection(args(k)).map(Ability::Keyword)),
                "Landwalk" => Some(landwalk(args(k)).map(Ability::Keyword)),
                "Prowess" => Some(Ok(prowess())),
                _ => None,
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

/// CR 702.108a: prowess expands into "Whenever you cast a noncreature spell,
/// this creature gets +1/+1 until end of turn."
fn prowess() -> Ability {
    let spells = if crate::toggle::on("prowess-hears-creature-spells") {
        Filter::Any
    } else {
        Filter::Not(Box::new(Filter::Type(CardType::Creature)))
    };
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
                    toughness: Amount::Fixed(1),
                }],
                on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
            })],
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
            xs.iter().try_fold(0u8, |m, q| Some(m | colours(q)?))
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
fn qualities(p: &Value) -> Result<Filter, Refusal> {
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
            // CR 109.2: the objects the quality names, and what they are.
            let objs = v.get("kind").unwrap_or(&Value::Null);
            super::filter::and(super::filter::object_kind(objs)?, filter(q)?)
        }
        _ => return Err("engine:protection quality".into()),
    };
    if empty_choice(&f) {
        return Err("engine:protection quality".into());
    }
    Ok(f)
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

fn protection(p: &Value) -> Result<Keyword, Refusal> {
    if let Some(m) = colours(p) {
        return Ok(Keyword::Protection(m));
    }
    qualities(p)
        .map(|f| Keyword::ProtectionFrom(Box::new(f)))
        .map_err(|_| "engine:protection quality".into())
}

/// The basic land types, landwalk mask order (CR 205.3i).
const BASICS: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

fn landwalk(f: &Value) -> Result<Keyword, Refusal> {
    let t = (kind(f) == Some("Subtype"))
        .then(|| args(f).str())
        .flatten()
        .and_then(|s| BASICS.iter().position(|b| *b == s));
    t.map(|i| Keyword::Landwalk(1 << i))
        .ok_or_else(|| "engine:landwalk variant".into())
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
            // CR 115.1: an enchant restricted to a chosen player's permanents
            // is not a host set this path can name.
            Relation::TargetPlayer(_) => return None,
        }),
    })
}

/// Enchant (CR 702.5a): permanents of some card types, perhaps by their
/// controller. Enchant player and graveyard cards are not built.
fn enchant(h: &Value) -> Result<Keyword, Refusal> {
    let refused = || "engine:enchant filter".to_owned();
    let f = h.get("Permanents").ok_or_else(refused)?;
    hosts(&filter(f)?).map(Keyword::Enchant).ok_or_else(refused)
}

/// The one mana part of a cost with no `{X}`, if that is all it is.
fn mana_only(c: &Cost) -> Option<ManaCost> {
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 => Some(*m),
        _ => None,
    }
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

/// Equip (CR 702.6a): its mana cost, sorcery timing, one target "creature
/// you control", attach the source to it. Any other cost or target is a
/// variant the engine does not run.
fn equip(x: &Value) -> Result<Keyword, Refusal> {
    let refused = || "engine:equip variant".to_owned();
    let m = mana_only(&cost(x.get("cost").unwrap_or(&Value::Null))?).ok_or_else(refused)?;
    let targets = announcement(x.get("announcement"))?;
    let yours = Filter::AllOf(vec![
        Filter::Type(gx_ir::filter::CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let one = matches!(targets.as_slice(),
        [t] if t.kind == TargetKind::Object(Zone::Battlefield) && t.filter == yours);
    let l = super::ability::limits(x.get("limits"))?;
    let sorcery = l
        == Limits {
            sorcery: true,
            once_each_turn: false,
            cond: None,
        };
    let attach = x
        .get("body")
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
        .is_some_and(|i| {
            matches!(i, [e] if kind(e) == Some("Effect")
                && attaches_source_to_target0(args(e).get("operation").unwrap_or(&Value::Null)))
        });
    (one && sorcery && attach)
        .then_some(Keyword::Equip(m))
        .ok_or_else(refused)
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
        // CR 702.107a: "{cost}, {T}: put a +1/+1 counter on this
        // permanent. Activate only as a sorcery."
        "Outlast" => Ok(Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Mana(c()?), CostPart::Tap],
            },
            limits: Limits {
                sorcery: true,
                once_each_turn: false,
                cond: None,
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::AddCounters {
                    on: ObjSet::One(ObjRef::Source),
                    counter: Counter::PlusOne,
                    count: Num::Fixed(1),
                }],
            },
        }),
        "Fortify" => Ok(Ability::Keyword(Keyword::Fortify(c()?))),
        // CR 702.46a: "When this permanent is put into a graveyard from the
        // battlefield, you may return target Spirit card with mana value N
        // or less from your graveyard to your hand."
        "Soulshift" => {
            if !null(x.get("cost")) || !null(x.get("filter")) {
                return Err(refused());
            }
            let n = x
                .get("amount")
                .filter(|v| kind(v) == Some("Constant"))
                .and_then(|v| args(v).int())
                .and_then(|v| i32::try_from(v).ok())
                .filter(|&v| v >= 0)
                .ok_or_else(refused)?;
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
                        Destination::Hand,
                    )])],
                },
            })
        }
        // CR 702.77a: "[Cost], Discard this card: Put N +1/+1 counters on
        // target creature." Functions only from a player's hand (CR 113.6b).
        "Reinforce" => reinforce(x, &refused, &c),
        // CR 702.135a: "When this permanent is put into a graveyard from the
        // battlefield, create N 1/1 white and black Spirit creature tokens
        // with flying."
        "Afterlife" => afterlife(x, &refused),
        // CR 702.19c: trample over planeswalkers.
        "TrampleOverPlaneswalkers" => unit_keyword(x, Keyword::TrampleOverPlaneswalkers, &refused),
        // CR 702.37a, 708.4: morph — cast face down for {3}, turn face up
        // for its morph cost.
        "Morph" => {
            if !null(x.get("amount")) || !null(x.get("filter")) {
                return Err(refused());
            }
            Ok(Ability::Keyword(Keyword::Morph(c()?)))
        }
        // CR 702.168a, 708.4: disguise — cast face down for {3} with
        // ward {2}, turn face up for its disguise cost.
        "Disguise" => {
            if !null(x.get("amount")) || !null(x.get("filter")) {
                return Err(refused());
            }
            Ok(Ability::Keyword(Keyword::Disguise(c()?)))
        }
        // CR 702.41a: affinity for a card type or subtype — costs {1} less to
        // cast for each matching permanent its caster controls.
        "Affinity" => affinity(x, &refused),
        // CR 702.51a: convoke — tapping an untapped creature pays for {1} or
        // one mana of that creature's colour.
        "Convoke" => unit_casting(x, Casting::Convoke, &refused),
        // CR 702.126a: improvise — tapping an untapped artifact pays for {1}.
        "Improvise" => unit_casting(x, Casting::Improvise, &refused),
        // CR 702.92a: living weapon — when this Equipment enters, create a 0/0
        // black Phyrexian Germ creature token, then attach this Equipment to it.
        "LivingWeapon" => living_weapon(x, &refused),
        // CR 702.33a, 702.33b: optional additional kicker mana cost.
        "Kicker" => kicker_cost(x, &refused, &c)
            .map(|pips| Ability::Casting(Box::new(Casting::Kicker(pips)))),
        // CR 702.33c: optional additional cost paid any number of times.
        "Multikicker" => kicker_cost(x, &refused, &c)
            .map(|pips| Ability::Casting(Box::new(Casting::Multikicker(pips)))),
        // CR 702.164a: printed toxic N (granted toxic stays refused).
        "Toxic" => toxic(x, &refused),
        // CR 702.83a: exalted.
        "Exalted" => unit_keyword(x, Keyword::Exalted, &refused),
        // CR 702.102a: fuse (a split card's two halves cast together from hand).
        "Fuse" => unit_keyword(x, Keyword::Fuse, &refused),
        // CR 702.127a: aftermath (cast only from the graveyard; the right half).
        "Aftermath" => unit_keyword(x, Keyword::Aftermath, &refused),
        // CR 702.155a: read ahead (a second instance is dropped as redundant,
        // CR 702.155c, by `dedup::keyword_redundant`).
        "ReadAhead" => unit_keyword(x, Keyword::ReadAhead, &refused),
        // CR 702.75a: "When this permanent enters, look at the top N cards
        // of your library, exile one of them face down, put the rest on the
        // bottom in a random order." The first link id is 0: the face's own
        // hideaway pair is the only one it prints.
        "Hideaway" => hideaway(x, &refused),
        _ => Err(refused()),
    }
}

/// The `Hideaway` arm of [`mechanic`] (CR 702.75a): a constant 0 to 255, no
/// cost or filter.
fn hideaway(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .ok_or_else(refused)?;
    Ok(Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::Library(Box::new(Library::Hideaway { n, link: 0 }))],
        },
    })
}

/// A parameterless `Ability::Mechanic` that lowers to a bare [`Keyword`]
/// when cost, filter and amount are all null.
fn unit_keyword(x: &Value, k: Keyword, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Keyword(k))
}

/// A parameterless `Ability::Mechanic` that lowers to a [`Casting`] variant
/// when cost, filter and amount are all null.
fn unit_casting(x: &Value, c: Casting, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Casting(Box::new(c)))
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
    if !m.flex.is_empty() {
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

/// The `LivingWeapon` arm of [`mechanic`] (CR 702.92a).
fn living_weapon(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    let face = TokenFace {
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Phyrexian".to_owned(), "Germ".to_owned()],
        colours: vec![Colour::B],
        pt: Some((0, 0)),
        abilities: Vec::new(),
    };
    Ok(Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![kw2::living_weapon_effect(CreateTokens {
                count: Num::Fixed(1),
                who: PlayerRef::You,
                face,
            })],
        },
    })
}

/// The `Afterlife` arm of [`mechanic`].
fn afterlife(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0)
        .ok_or_else(refused)?;
    let face = TokenFace {
        types: vec![CardType::Creature],
        supertypes: Vec::new(),
        subtypes: vec!["Spirit".to_owned()],
        colours: vec![Colour::W, Colour::B],
        pt: Some((1, 1)),
        abilities: kw2::afterlife_token_abilities(),
    };
    Ok(Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
                count: Num::Fixed(n),
                who: PlayerRef::You,
                face,
            }))],
        },
    })
}

/// The `Reinforce` arm of [`mechanic`].
fn reinforce(
    x: &Value,
    refused: &dyn Fn() -> Refusal,
    c: &dyn Fn() -> Result<ManaCost, Refusal>,
) -> Result<Ability, Refusal> {
    if !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0)
        .ok_or_else(refused)?;
    // CR 702.77a: N counters, not N + 1.
    let n = if crate::toggle::on("reinforce-one-extra-counter") {
        n + 1
    } else {
        n
    };
    Ok(Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Hand,
        cycling: false,
        ability: Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(c()?),
                    CostPart::Discard {
                        count: 1,
                        filter: Filter::SameObject(ObjRef::Source),
                        random: false,
                    },
                ],
            },
            limits: Limits::default(),
            body: Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: Filter::Type(CardType::Creature),
                    players: Players::All,
                }],
                effects: vec![Effect::AddCounters {
                    on: ObjSet::One(ObjRef::Target(0)),
                    counter: Counter::PlusOne,
                    count: Num::Fixed(n),
                }],
            },
        },
    })))
}

/// The `Affinity` arm of [`mechanic`] (CR 702.41a): card type or subtype.
fn affinity(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("amount")) {
        return Err(refused());
    }
    let f = x.get("filter").ok_or_else(refused)?;
    let c = match kind(f) {
        Some("CardType") => {
            let t = args(f)
                .str()
                .and_then(|s| super::filter::card_type(s).ok())
                .ok_or_else(refused)?;
            Casting::Affinity(t)
        }
        Some("Subtype") => {
            let s = args(f)
                .str()
                .filter(|s| !s.is_empty())
                .ok_or_else(refused)?;
            Casting::AffinitySubtype(s.to_owned())
        }
        _ => return Err(refused()),
    };
    Ok(Ability::Casting(Box::new(c)))
}

/// The `Toxic` arm of [`mechanic`] (CR 702.164a): printed `toxic N` with
/// a constant `1 <= N <= 255`.
fn toxic(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v >= 1)
        .ok_or_else(refused)?;
    Ok(Ability::Keyword(Keyword::Toxic(n)))
}
