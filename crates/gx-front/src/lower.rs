//! `gx-front::lower`: the proof of concept's lowering, oracle-grammar IR to
//! [`gx_ir::poc::Card`], and the pool census that refuses every other card
//! by kind name.
//!
//! A pool card is lowerable only if it is one face, every kind its
//! abilities use is in [`LOWERED`] (or is vocabulary), its characteristics
//! are in the subset (card types, supertypes, mana symbols, printed power
//! and toughness), and the shape lowers: vanilla and keyword-only creatures
//! (a creature may also have the mana ability below), lands with their
//! intrinsic mana abilities (305.6) and at most one `{T}: Add one mana`
//! ability (605.1a), and instants and sorceries whose one spell ability is
//! one effect (damage, draw, gain or lose life, destroy) with zero or one
//! target. Every refusal is counted under a kind name; no card text leaves
//! this module except the face's name, which the caller keeps out of
//! tracked files.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::census::{Census, Schema};
use crate::json::Value;
use crate::ogram::{FaceRec, Release};
use gx_ir::poc::{Card, CardType, Cost, Effect, Keyword, Mana, Spell, Target, Who};
use std::collections::{BTreeMap, BTreeSet};

/// The ability kinds the proof of concept lowers.
pub const LOWERED: [&str; 48] = [
    "Ability::Keyword",
    "Keyword::WithReminder",
    "Keyword::Flying",
    "Keyword::Reach",
    "Keyword::FirstStrike",
    "Keyword::DoubleStrike",
    "Keyword::Deathtouch",
    "Keyword::Lifelink",
    "Keyword::Trample",
    "Keyword::Vigilance",
    "Keyword::Haste",
    "Keyword::Menace",
    "Keyword::Defender",
    "Keyword::Indestructible",
    "Keyword::Infect",
    "Keyword::Wither",
    "Keyword::Fear",
    "Keyword::Intimidate",
    "Keyword::Shadow",
    "Keyword::Horsemanship",
    "Keyword::Skulk",
    "Keyword::Flash",
    "Keyword::Hexproof",
    "Keyword::Shroud",
    "Ability::Activated",
    "ActivationOrigin::Ordinary",
    "CostPart::TapSymbol",
    "Operation::AddMana",
    "ManaProduction::Amount",
    "Ability::Spell",
    "Instruction::Effect",
    "Expr::Constant",
    "PlayerRef::AbilityController",
    "PlayerRef::Target",
    "PlayerSet::One",
    "PlayerSet::All",
    "Count::Exactly",
    "TargetKind::Player",
    "TargetKind::DamageRecipient",
    "TargetKind::Object",
    "ObjectFilter::Any",
    "ObjectFilter::CardType",
    "ObjectRef::Source",
    "ObjectRef::Target",
    "ObjectSet::One",
    "Recipients::Targets",
    "Operation::DealDamage",
    "Operation::Draw",
];

/// Ability kinds lowered besides [`LOWERED`] (kept apart so the array
/// above stays one screen).
const LOWERED_MORE: [&str; 5] = [
    "Operation::GainLife",
    "Operation::LoseLife",
    "Operation::Destroy",
    "EventZone::Battlefield",
    "ObjectKind::Permanent",
];

fn lowered(kind: &str) -> bool {
    LOWERED.contains(&kind)
        || LOWERED_MORE.contains(&kind)
        || kind.starts_with("ManaColor::")
        || kind.starts_with("CardType::")
}

/// A refusal: the kind name (or shape reason) that stops a card.
pub type Refusal = String;

fn kw(name: &str) -> Option<Keyword> {
    use Keyword as K;
    Some(match name {
        "Flying" => K::Flying,
        "Reach" => K::Reach,
        "FirstStrike" => K::FirstStrike,
        "DoubleStrike" => K::DoubleStrike,
        "Deathtouch" => K::Deathtouch,
        "Lifelink" => K::Lifelink,
        "Trample" => K::Trample,
        "Vigilance" => K::Vigilance,
        "Haste" => K::Haste,
        "Menace" => K::Menace,
        "Defender" => K::Defender,
        "Indestructible" => K::Indestructible,
        "Infect" => K::Infect,
        "Wither" => K::Wither,
        "Fear" => K::Fear,
        "Intimidate" => K::Intimidate,
        "Shadow" => K::Shadow,
        "Horsemanship" => K::Horsemanship,
        "Skulk" => K::Skulk,
        "Flash" => K::Flash,
        "Hexproof" => K::Hexproof,
        "Shroud" => K::Shroud,
        _ => return None,
    })
}

fn colour(name: &str) -> Option<Mana> {
    Some(match name {
        "White" => Mana::W,
        "Blue" => Mana::U,
        "Black" => Mana::B,
        "Red" => Mana::R,
        "Green" => Mana::G,
        "Colorless" => Mana::C,
        _ => return None,
    })
}

fn kind(v: &Value) -> Option<&str> {
    v.get("kind").and_then(Value::str)
}

fn args(v: &Value) -> &Value {
    v.get("args").unwrap_or(&Value::Null)
}

fn constant(v: Option<&Value>) -> Option<u8> {
    let v = v?;
    (kind(v) == Some("Constant"))
        .then(|| args(v).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
}

fn is_false(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(false)))
}

fn empty(v: Option<&Value>) -> bool {
    v.and_then(Value::arr).is_some_and(<[_]>::is_empty)
}

fn null(v: Option<&Value>) -> bool {
    v.is_none_or(Value::is_null)
}

fn shape(why: &str) -> Refusal {
    format!("shape:{why}")
}

/// The one effect instruction of a body.
fn one_operation(body: Option<&Value>) -> Result<&Value, Refusal> {
    match body
        .and_then(|b| b.get("instructions"))
        .and_then(Value::arr)
    {
        Some([i]) if kind(i) == Some("Effect") => {
            args(i).get("operation").ok_or_else(|| shape("operation"))
        }
        _ => Err(shape("one instruction")),
    }
}

fn ability_controller(players: Option<&Value>) -> bool {
    players.is_some_and(|p| kind(p) == Some("One") && kind(args(p)) == Some("AbilityController"))
}

fn first_target(v: &Value) -> bool {
    kind(v) == Some("Target")
        && args(v).get("index").and_then(Value::int) == Some(0)
        && args(v).get("slot").and_then(Value::int) == Some(0)
}

/// `{T}: Add one mana of one type.`
fn mana_ability(a: &Value) -> Result<Mana, Refusal> {
    let parts = a
        .get("cost")
        .and_then(|c| c.get("parts"))
        .and_then(Value::arr);
    if !matches!(parts, Some([p]) if p.str() == Some("TapSymbol")) {
        return Err(shape("mana ability cost"));
    }
    let l = a.get("limits");
    let lim = |k| l.and_then(|l| l.get(k));
    if !(null(lim("activators"))
        && null(lim("condition"))
        && null(lim("keyword"))
        && empty(lim("modifiers"))
        && is_false(lim("once"))
        && is_false(lim("once_each_turn"))
        && is_false(lim("sorcery")))
    {
        return Err(shape("activation limits"));
    }
    let ann = a.get("announcement");
    if !null(ann.and_then(|x| x.get("modes"))) || !empty(ann.and_then(|x| x.get("targets"))) {
        return Err(shape("activated announcement"));
    }
    let op = one_operation(a.get("body"))?;
    let oa = args(op);
    if kind(op) != Some("AddMana")
        || !ability_controller(oa.get("players"))
        || !null(oa.get("restriction"))
    {
        return Err(shape("activated effect"));
    }
    let amt = oa.get("mana").and_then(|m| m.get("Amount"));
    match amt {
        Some(m) if constant(m.get("amount")) == Some(1) => m
            .get("color")
            .and_then(Value::str)
            .and_then(colour)
            .ok_or_else(|| shape("mana colour")),
        _ => Err(shape("mana amount")),
    }
}

fn target_spec(t: &Value) -> Result<Target, Refusal> {
    let one = t
        .get("count")
        .and_then(|c| c.get("Exactly"))
        .and_then(|c| constant(Some(c)));
    if one != Some(1)
        || !null(t.get("chooser"))
        || !empty(t.get("constraints"))
        || !null(t.get("distribute"))
        || t.get("slot").and_then(Value::int) != Some(0)
    {
        return Err(shape("target count"));
    }
    let filter = t.get("filter").unwrap_or(&Value::Null);
    let any = kind(filter) == Some("Any");
    let tk = t.get("kind").unwrap_or(&Value::Null);
    match tk.str() {
        Some("Player") if any && kind(t.get("players").unwrap_or(&Value::Null)) == Some("All") => {
            return Ok(Target::Player);
        }
        Some("DamageRecipient") if any => return Ok(Target::Any),
        _ => {}
    }
    let obj = tk.get("Object").ok_or_else(|| shape("target kind"))?;
    let zones = obj.get("zones").and_then(Value::arr);
    if kind(obj) != Some("Permanent")
        || !matches!(zones, Some([z]) if z.str() == Some("Battlefield"))
    {
        return Err(shape("target object"));
    }
    if any {
        return Ok(Target::Permanent);
    }
    if kind(filter) == Some("CardType") && args(filter).str() == Some("Creature") {
        return Ok(Target::Creature);
    }
    Err(shape("target filter"))
}

fn who(players: Option<&Value>, target: Option<Target>) -> Result<Who, Refusal> {
    if ability_controller(players) {
        return Ok(Who::You);
    }
    let p = players.ok_or_else(|| shape("players"))?;
    if kind(p) == Some("One") && first_target(args(p)) && target == Some(Target::Player) {
        return Ok(Who::Target);
    }
    Err(shape("players"))
}

fn spell(a: &Value) -> Result<Spell, Refusal> {
    let ann = a.get("announcement");
    if !null(ann.and_then(|x| x.get("modes"))) {
        return Err(shape("modes"));
    }
    let target = match ann.and_then(|x| x.get("targets")).and_then(Value::arr) {
        Some([]) => None,
        Some([t]) => Some(target_spec(t)?),
        _ => return Err(shape("targets")),
    };
    let op = one_operation(a.get("body"))?;
    let oa = args(op);
    let n = || constant(oa.get("amount")).ok_or_else(|| shape("amount"));
    let effect = match kind(op) {
        Some("DealDamage") => {
            let to_target = oa
                .get("recipients")
                .is_some_and(|r| kind(r) == Some("Targets") && args(r).int() == Some(0));
            if kind(oa.get("source").unwrap_or(&Value::Null)) != Some("Source")
                || !to_target
                || target.is_none()
            {
                return Err(shape("damage"));
            }
            Effect::Damage(n()?)
        }
        Some("Draw") => Effect::Draw(who(oa.get("players"), target)?, n()?),
        Some("GainLife") => Effect::GainLife(who(oa.get("players"), target)?, n()?),
        Some("LoseLife") => Effect::LoseLife(who(oa.get("players"), target)?, n()?),
        Some("Destroy") => {
            let o = oa.get("objects").unwrap_or(&Value::Null);
            if kind(o) != Some("One")
                || !first_target(args(o))
                || !matches!(target, Some(Target::Creature | Target::Permanent))
            {
                return Err(shape("destroy"));
            }
            Effect::Destroy
        }
        _ => return Err(shape("operation")),
    };
    // A targeted effect must use its target (no unused target).
    let uses = matches!(
        effect,
        Effect::Damage(_)
            | Effect::Destroy
            | Effect::Draw(Who::Target, _)
            | Effect::GainLife(Who::Target, _)
            | Effect::LoseLife(Who::Target, _)
    );
    if target.is_some() != uses {
        return Err(shape("target use"));
    }
    Ok(Spell { target, effect })
}

fn characteristics(c: &Value, printed_pt: &str) -> Result<Card, Refusal> {
    let ch = c.get("characteristics").unwrap_or(&Value::Null);
    let mut types = Vec::new();
    for t in ch.get("card_types").and_then(Value::arr).unwrap_or(&[]) {
        let n = t.str().unwrap_or("?");
        types.push(match n {
            "Artifact" => CardType::Artifact,
            "Creature" => CardType::Creature,
            "Enchantment" => CardType::Enchantment,
            "Instant" => CardType::Instant,
            "Land" => CardType::Land,
            "Sorcery" => CardType::Sorcery,
            _ => return Err(format!("CardType::{n}")),
        });
    }
    let (mut basic, mut legendary) = (false, false);
    for s in ch.get("supertypes").and_then(Value::arr).unwrap_or(&[]) {
        match s.str() {
            Some("Basic") => basic = true,
            Some("Legendary") => legendary = true,
            other => return Err(format!("Supertype::{}", other.unwrap_or("?"))),
        }
    }
    if !empty(ch.get("color_indicator")) {
        return Err("ColorIndicator".into());
    }
    let cost = match ch.get("mana_cost") {
        None | Some(Value::Null) => None,
        Some(m) => {
            let mut k = Cost::default();
            for sym in m.arr().unwrap_or(&[]) {
                if let Some(n) = sym.get("Generic").and_then(Value::int) {
                    k.generic = k.generic.saturating_add(u8::try_from(n).unwrap_or(u8::MAX));
                } else if let Some(c) = sym.get("Color").and_then(Value::str).and_then(colour) {
                    k.pips[c as usize] += 1;
                } else {
                    let name = match sym {
                        Value::Str(s) => s.clone(),
                        Value::Obj(m) => m.first().map(|(k, _)| k.clone()).unwrap_or_default(),
                        _ => String::new(),
                    };
                    return Err(format!("ManaSymbol::{name}"));
                }
            }
            Some(k)
        }
    };
    let creature = types.contains(&CardType::Creature);
    let pt = if creature {
        if printed_pt != "Known" {
            return Err(format!("PrintedPowerToughness::{printed_pt}"));
        }
        match ch.get("power_toughness").and_then(Value::arr) {
            Some([p, t]) => Some((
                p.int()
                    .and_then(|x| i16::try_from(x).ok())
                    .ok_or_else(|| shape("power"))?,
                t.int()
                    .and_then(|x| i16::try_from(x).ok())
                    .ok_or_else(|| shape("toughness"))?,
            )),
            _ => return Err(shape("power and toughness")),
        }
    } else {
        None
    };
    let mut taps_for = Vec::new();
    if types.contains(&CardType::Land) {
        // 305.6: a basic land type grants its mana ability.
        for s in ch.get("subtypes").and_then(Value::arr).unwrap_or(&[]) {
            let m = match s.str() {
                Some("Plains") => Mana::W,
                Some("Island") => Mana::U,
                Some("Swamp") => Mana::B,
                Some("Mountain") => Mana::R,
                Some("Forest") => Mana::G,
                _ => continue,
            };
            taps_for.push(m);
        }
    }
    Ok(Card {
        types,
        basic,
        legendary,
        cost,
        pt,
        keywords: Vec::new(),
        taps_for,
        spell: None,
    })
}

/// Lowers one face whose kinds all lower.
pub fn lower(f: &FaceRec) -> Result<Card, Refusal> {
    let mut card = characteristics(&f.card, &f.printed_pt)?;
    let creature = card.types.contains(&CardType::Creature);
    let land = card.types.contains(&CardType::Land);
    let one_shot = card
        .types
        .iter()
        .any(|t| matches!(t, CardType::Instant | CardType::Sorcery));
    if one_shot && card.types.len() > 1 {
        return Err(shape("one-shot with another type"));
    }
    let mut printed_mana = 0;
    for a in f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
        match kind(a) {
            Some("Keyword") if creature => {
                let k = args(a);
                let name = if kind(k) == Some("WithReminder") {
                    args(k).get("keyword").and_then(kind)
                } else {
                    kind(k)
                };
                let k = name.and_then(kw).ok_or_else(|| shape("keyword"))?;
                if !card.keywords.contains(&k) {
                    card.keywords.push(k);
                }
            }
            Some("Activated") if !one_shot => {
                printed_mana += 1;
                card.taps_for.push(mana_ability(args(a))?);
            }
            Some("Spell") if one_shot && card.spell.is_none() => {
                card.spell = Some(spell(args(a))?);
            }
            other => return Err(shape(&format!("ability {}", other.unwrap_or("?")))),
        }
    }
    if printed_mana > 1 {
        return Err(shape("more than one printed mana ability"));
    }
    if one_shot && card.spell.is_none() {
        return Err(shape("one-shot without a spell ability"));
    }
    if !(creature || land || one_shot) {
        // A noncreature artifact or enchantment: only a mana rock lowers.
        if card.taps_for.is_empty() || card.types.contains(&CardType::Enchantment) {
            return Err(shape("noncreature permanent"));
        }
    }
    if land && card.cost.is_some() {
        return Err(shape("land with a cost"));
    }
    Ok(card)
}

/// One lowered pool card.
pub struct Lowered {
    /// The card's Oracle id (for ordering; not card text).
    pub oracle_id: String,
    /// The face's name: for gitignored deck lists only, never tracked.
    pub name: String,
    /// The card.
    pub card: Card,
}

/// Walks every pool face, lowers what it can and counts the rest by kind.
/// Cards come back in Oracle-id order.
pub fn census(rel: &Release) -> Result<(Census, Vec<Lowered>), crate::ogram::Error> {
    let schema = Schema::new(&rel.schema).ok_or(crate::ogram::Error::Pin("schema types"))?;
    // Oracle id to (faces seen, result, raw line).
    type Entry = (usize, Result<Lowered, Vec<Refusal>>, Vec<u8>);
    let mut by_card: BTreeMap<String, Entry> = BTreeMap::new();
    rel.faces(|f, line| {
        if !f.pool {
            return;
        }
        let e = by_card
            .entry(f.oracle_id.clone())
            .or_insert((0, Err(Vec::new()), Vec::new()));
        e.0 += 1;
        if e.0 > 1 {
            e.1 = Err(vec![format!("Layout::{}", f.layout)]);
            return;
        }
        e.1 = judge(&schema, f).map(|card| Lowered {
            oracle_id: f.oracle_id.clone(),
            name: f.name.clone(),
            card,
        });
        if e.1.is_ok() {
            e.2 = line.to_vec();
        }
    })?;
    let mut c = Census::default();
    let mut out = Vec::new();
    let mut raw = Vec::new();
    for (_, (_, r, line)) in by_card {
        c.cards += 1;
        match r {
            Ok(l) => {
                c.lowerable += 1;
                out.push(l);
                raw.extend_from_slice(&line);
                raw.push(b'\n');
            }
            Err(ks) if ks.len() == 1 && ks[0].starts_with("shape:") => {
                c.refused_by_shape += 1;
                *c.shapes.entry(ks[0].clone()).or_default() += 1;
            }
            Err(ks) => {
                c.refused_by_kind += 1;
                if let [one] = ks.as_slice() {
                    *c.sole.entry(one.clone()).or_default() += 1;
                }
                let fam = |k: &String| k.split("::").next().unwrap_or("").to_owned();
                if let Some(f) = ks.first().map(fam)
                    && ks.iter().all(|k| fam(k) == f)
                {
                    *c.sole_family.entry(f).or_default() += 1;
                }
                for k in ks {
                    *c.refusing.entry(k).or_default() += 1;
                }
            }
        }
    }
    // The lowerable faces' raw lines, for [`cached`] (ignored directory).
    let _ = std::fs::write(cache_path(rel.dir()), raw);
    Ok((c, out))
}

/// The lowerable-faces cache of this lowering in a release directory: its
/// name carries the faces hash and a hash of [`LOWERED`], so a changed
/// lowering never reads a stale cache.
fn cache_path(dir: &std::path::Path) -> std::path::PathBuf {
    let key = crate::sha256::hex(
        format!(
            "{}|{:?}|{:?}",
            crate::ogram::FACES_SHA256,
            LOWERED,
            LOWERED_MORE
        )
        .as_bytes(),
    );
    dir.join(format!("lowered-{}.jsonl", &key[..16]))
}

/// The lowerable pool cards, from the cache [`census`] writes, else by
/// running the census. Cards come back in Oracle-id order.
pub fn cached(rel: &Release) -> Result<Vec<Lowered>, crate::ogram::Error> {
    if let Ok(bytes) = std::fs::read(cache_path(rel.dir())) {
        let mut out = Vec::new();
        for line in bytes.split(|&c| c == b'\n').filter(|l| !l.is_empty()) {
            let v = crate::json::parse(line)
                .map_err(|e| crate::ogram::Error::Json("lowered cache", e))?;
            let f = FaceRec::of(v);
            if let Ok(card) = lower(&f) {
                out.push(Lowered {
                    oracle_id: f.oracle_id,
                    name: f.name,
                    card,
                });
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }
    census(rel).map(|(_, v)| v)
}

/// The kinds that refuse one face, else its lowering.
fn judge(schema: &Schema, f: &FaceRec) -> Result<Card, Vec<Refusal>> {
    if f.status != "unique" || f.readings != 1 {
        return Err(vec![format!("Status::{}", f.status)]);
    }
    if f.layout != "normal" {
        return Err(vec![format!("Layout::{}", f.layout)]);
    }
    let mut kinds = BTreeSet::new();
    for a in f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
        schema.ability(a, &mut kinds);
    }
    let mut missing: Vec<Refusal> = kinds
        .into_iter()
        .filter(|k| !lowered(k) && !schema.is_vocabulary(k))
        .collect();
    // Characteristics refuse by their own kind names, beside the abilities'.
    if let Err(r) = characteristics(&f.card, &f.printed_pt)
        && !r.starts_with("shape:")
    {
        missing.push(r);
    }
    if !missing.is_empty() {
        return Err(missing);
    }
    lower(f).map_err(|r| vec![r])
}
