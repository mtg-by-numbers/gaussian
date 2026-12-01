//! `gx-front::lower`: oracle-grammar IR to the designed `gx-ir` types, and
//! the pool census that refuses every other card by kind name.
//!
//! A pool card lowers when it is one face, every kind its abilities use is
//! in [`LOWERED`] (or is vocabulary), its characteristics are in range
//! (card types, supertypes, mana symbols, printed power and toughness), and
//! every node lowers ([`filter`] for references, sets, filters and numbers;
//! [`ability`] for abilities, costs, targets and effects). Every refusal is
//! counted under a kind name or a `shape:` reason; no card text leaves this
//! module except the face's name, which the caller keeps out of tracked
//! files. What the engine can run is decided later, by `gx-compile`.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

pub mod ability;
pub mod effects;
pub mod families;
pub mod filter;
pub mod mech;
pub mod statics;
pub mod tokens;

// The lowering families (`families`): each owns its kinds, version and
// hooks; with every hook `None` the lowering is today's.
pub mod anyof;
pub mod arith;
pub mod cmdr;
pub mod costred;
pub mod enter;
pub mod flow;
pub mod library;
pub mod modal;
// Wave 11.
pub mod casting;
pub mod cda;
pub mod cycling;
pub mod discard;
pub mod dmgtrig;
pub mod mana;
pub mod pay;
pub mod players;
pub mod rule;

use crate::census::{Census, Schema};
use crate::json::Value;
use crate::ogram::{FaceRec, Release};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::CardType;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The kinds the lowering has a case for (a case may still refuse the
/// node's arrangement by shape).
pub const LOWERED: &[&str] = &[
    // Abilities and presentation (CR 113, 207.2c).
    "Ability::Keyword",
    "Ability::Spell",
    "Ability::Activated",
    "Ability::WithPresentation",
    "Ability::Triggered",
    // Trigger events (CR 603.1, 603.6, 500.1).
    "EventSpec::ZoneChange",
    "EventSpec::Turn",
    "EventSpec::Object",
    "EventSpec::Player",
    "EventSpec::Spell",
    "TurnPoint::UpkeepBegins",
    "TurnPoint::DrawStepBegins",
    "TurnPoint::FirstMainPhaseBegins",
    "TurnPoint::CombatBegins",
    "TurnPoint::SecondMainPhaseBegins",
    "TurnPoint::PostcombatMainPhaseBegins",
    "TurnPoint::EndStepBegins",
    "ObjectEvent::Attacks",
    "ObjectEvent::Blocks",
    "ObjectEvent::BecomesTapped",
    "ObjectEvent::LeavesBattlefield",
    "PlayerEvent::GainsLife",
    "PlayerEvent::LosesLife",
    "PlayerEvent::Draws",
    "PlayerEvent::EntersUnderControl",
    "SpellEvent::Cast",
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
    "ActivationOrigin::Ordinary",
    "Instruction::Effect",
    // Costs (CR 118, 602.1a).
    "CostPart::TapSymbol",
    "CostPart::Mana",
    "CostPart::ChangeTapState",
    "CostPart::Sacrifice",
    "CostPart::Discard",
    "CostPart::Life",
    "ManaSymbol::Generic",
    "ManaSymbol::Color",
    "ManaSymbol::X",
    "ManaSymbol::Hybrid",
    "ManaSymbol::MonocoloredHybrid",
    "ManaSymbol::Phyrexian",
    // Numbers (CR 107).
    "Expr::Constant",
    "Expr::AnnouncedX",
    "Expr::CountObjects",
    "Count::Exactly",
    "NumberTest::Compare",
    // References and sets (CR 109, 113.7, 113.8, 115).
    "PlayerRef::AbilityController",
    "PlayerRef::Target",
    "PlayerRef::ControllerOf",
    "PlayerRef::OwnerOf",
    "PlayerSet::One",
    "PlayerSet::All",
    "PlayerSet::OpponentsOf",
    "PlayerSet::Targets",
    "ObjectRef::Source",
    "ObjectRef::Target",
    "ObjectSet::One",
    "ObjectSet::Targets",
    "ObjectSet::Zone",
    "ObjectSet::Union",
    "ZoneScope::Shared",
    "ZoneScope::Players",
    "ObjectKind::Any",
    "ObjectKind::Permanent",
    "ObjectKind::Card",
    "TargetKind::Player",
    "TargetKind::DamageRecipient",
    "TargetKind::Object",
    "Recipients::Targets",
    "Recipients::Target",
    "Recipients::Objects",
    "Recipients::Players",
    "Recipients::Union",
    // Filters (CR 109.2, 109.5, 115.1).
    "ObjectFilter::Any",
    "ObjectFilter::AllOf",
    "ObjectFilter::AnyOf",
    "ObjectFilter::Not",
    "ObjectFilter::CardType",
    "ObjectFilter::Supertype",
    "ObjectFilter::Subtype",
    "ObjectFilter::Color",
    "ObjectFilter::Colorless",
    "ObjectFilter::HasKeyword",
    "ObjectFilter::ControlledBy",
    "ObjectFilter::OwnedBy",
    "ObjectFilter::SameObject",
    "ObjectFilter::Property",
    "ObjectFilter::Token",
    "ObjectFilter::Tapped",
    "ObjectFilter::Attacking",
    "ObjectFilter::Blocking",
    "ObjectFilter::IsCard",
    "ObjectFilter::InZone",
    // Effects (CR 701, 119, 120, 121, 122).
    "Operation::DealDamage",
    "Operation::DealDamageParts",
    "Operation::Destroy",
    "Operation::SetTapped",
    "Operation::Move",
    "Operation::PutCounters",
    "Operation::Draw",
    "Operation::GainLife",
    "Operation::LoseLife",
    "Operation::Mill",
    "Operation::AddMana",
    "ManaProduction::Amount",
    "ManaProduction::All",
    "ManaProduction::ChooseOne",
    "CounterKind::PowerToughness",
    "MovementDestination::OwnersHand",
    "MovementDestination::OwnersGraveyard",
    "MovementDestination::Exile",
    "MovementDestination::Library",
];

/// Prefixes of kinds that are always table entries (excluding `::Custom`
/// escape variants, which carry a structured payload and are refused).
const LOWERED_PREFIX: [&str; 13] = [
    "ManaColor::",
    "CardType::",
    "SuperType::",
    "EventZone::",
    "Comparison::",
    "Property::",
    "LibraryPosition::",
    "MovementOrder::",
    "ExileVisibility::",
    "SubType::",
    "CreatureType::",
    "Supertype::",
    "Color::",
];

/// This file's own text: the shared lowering's code is hashed into the cache
/// key, so editing it never needs a hand-bumped constant. A family's file is
/// covered by its own `VERSION` ([`families::key`]).
const SOURCE: &str = include_str!("lower.rs");

fn lowered(kind: &str) -> bool {
    if kind.ends_with("::Custom") {
        return false;
    }
    LOWERED.contains(&kind)
        || statics::KINDS.contains(&kind)
        || tokens::KINDS.contains(&kind)
        || effects::KINDS.contains(&kind)
        || mech::LOWERED.contains(&kind)
        || families::lowered(kind)
        || LOWERED_PREFIX.iter().any(|p| kind.starts_with(p))
}

/// A refusal: the kind name (or shape reason) that stops a card.
pub type Refusal = String;

pub(crate) fn kind(v: &Value) -> Option<&str> {
    v.get("kind").and_then(Value::str)
}

pub(crate) fn args(v: &Value) -> &Value {
    v.get("args").unwrap_or(&Value::Null)
}

pub(crate) fn is_false(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(false)))
}

pub(crate) fn empty(v: Option<&Value>) -> bool {
    v.is_none_or(|v| v.is_null() || v.arr().is_some_and(<[_]>::is_empty))
}

pub(crate) fn null(v: Option<&Value>) -> bool {
    v.is_none_or(Value::is_null)
}

pub(crate) fn shape(why: &str) -> Refusal {
    format!("shape:{why}")
}

fn characteristics(c: &Value, printed_pt: &str) -> Result<Card, Refusal> {
    let ch = c.get("characteristics").unwrap_or(&Value::Null);
    let mut card = Card::default();
    for t in ch.get("card_types").and_then(Value::arr).unwrap_or(&[]) {
        card.types.push(filter::card_type(t.str().unwrap_or("?"))?);
    }
    for s in ch.get("supertypes").and_then(Value::arr).unwrap_or(&[]) {
        card.supertypes
            .push(filter::supertype(s.str().unwrap_or("?"))?);
    }
    for s in ch.get("subtypes").and_then(Value::arr).unwrap_or(&[]) {
        card.subtypes.push(s.str().unwrap_or("?").to_owned());
    }
    if !empty(ch.get("color_indicator")) {
        return Err("ColorIndicator".into());
    }
    card.cost = match ch.get("mana_cost") {
        None | Some(Value::Null) => None,
        Some(m) => Some(ability::mana_cost(m)?),
    };
    if card.is(CardType::Creature) {
        if printed_pt != "Known" {
            return Err(format!("PrintedPowerToughness::{printed_pt}"));
        }
        let n = |x: &Value| x.int().and_then(|x| i16::try_from(x).ok());
        card.pt = match ch.get("power_toughness").and_then(Value::arr) {
            Some([p, t]) => Some((
                n(p).ok_or_else(|| shape("power"))?,
                n(t).ok_or_else(|| shape("toughness"))?,
            )),
            _ => return Err(shape("power and toughness")),
        };
    }
    Ok(card)
}

/// CR 305.6: each basic land type grants `{T}: Add` its colour.
fn intrinsic(card: &mut Card) {
    if !card.is(CardType::Land) {
        return;
    }
    let mut adds = Vec::new();
    for s in &card.subtypes {
        adds.push(match s.as_str() {
            "Plains" => Mana::W,
            "Island" => Mana::U,
            "Swamp" => Mana::B,
            "Mountain" => Mana::R,
            "Forest" => Mana::G,
            _ => continue,
        });
    }
    for m in adds {
        card.abilities.push(Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::AddMana(vec![(m, 1)])],
            },
        });
    }
}

/// Lowers one face whose kinds all lower.
pub fn lower(f: &FaceRec) -> Result<Card, Refusal> {
    let mut card = characteristics(&f.card, &f.printed_pt)?;
    let one_shot = card.is(CardType::Instant) || card.is(CardType::Sorcery);
    for a in f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
        // A family that splits one printed ability into several (CR 603.2).
        if let Some(abs) = anyof::abilities(a) {
            card.abilities.extend(abs?);
            continue;
        }
        let ab = mech::ability(a).unwrap_or_else(|| ability::ability(a))?;
        match &ab {
            Ability::Spell(_) if !one_shot => return Err(shape("spell ability on a permanent")),
            Ability::Spell(_)
                if card
                    .abilities
                    .iter()
                    .any(|a| matches!(a, Ability::Spell(_))) =>
            {
                return Err(shape("two spell abilities"));
            }
            Ability::Keyword(k) if card.abilities.contains(&ab) => {
                // CR 702.9b and the like: a second instance is redundant.
                let _ = k;
                continue;
            }
            _ => {}
        }
        card.abilities.push(ab);
    }
    if one_shot
        && !card
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Spell(_)))
    {
        return Err(shape("one-shot without a spell ability"));
    }
    if card.is(CardType::Land) && card.cost.is_some() {
        return Err(shape("land with a cost"));
    }
    intrinsic(&mut card);
    Ok(card)
}

/// One lowered pool card.
#[derive(Clone)]
pub struct Lowered {
    /// The card's Oracle id (for ordering; not card text).
    pub oracle_id: String,
    /// The face's name: for gitignored deck lists only, never tracked.
    pub name: String,
    /// The parser kinds its abilities use (kind names, not text).
    pub kinds: BTreeSet<String>,
    /// The card.
    pub card: Card,
}

/// Per-card front-end refusal kinds by Oracle id (empty when lowered).
pub type Verdicts = BTreeMap<String, Vec<Refusal>>;

/// Full output of one pass over the release's pool faces.
pub struct CensusRun {
    /// Aggregate census counts and refusing kinds.
    pub census: Census,
    /// Every lowered pool card, in Oracle-id order.
    pub cards: Vec<Lowered>,
    /// Every pool card's refusal kinds by Oracle id (empty when lowered).
    pub verdicts: Verdicts,
    /// Non-empty token-making profiles per pool face: `(oracle_id, profiles)`.
    pub token_faces: Vec<(String, Vec<String>)>,
}

type LoweredMemo = Vec<(PathBuf, Arc<Vec<Lowered>>)>;
type VerdictsMemo = Vec<(PathBuf, Arc<Verdicts>)>;

static MEMO_LOWERED: Mutex<LoweredMemo> = Mutex::new(Vec::new());
static MEMO_VERDICTS: Mutex<VerdictsMemo> = Mutex::new(Vec::new());
static MEMO_INIT: Mutex<()> = Mutex::new(());

fn memo_get<T>(memo: &Mutex<Vec<(PathBuf, Arc<T>)>>, dir: &Path) -> Option<Arc<T>> {
    memo.lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(d, _)| d == dir)
        .map(|(_, v)| Arc::clone(v))
}

fn memo_put<T>(memo: &Mutex<Vec<(PathBuf, Arc<T>)>>, dir: &Path, val: Arc<T>) {
    let mut m = memo.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, slot)) = m.iter_mut().find(|(d, _)| d == dir) {
        *slot = val;
    } else {
        m.push((dir.to_path_buf(), val));
    }
}

fn format_verdicts(verdicts: &Verdicts) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for (id, ks) in verdicts {
        if id.contains(['\t', '\n']) || ks.iter().any(|k| k.contains(['\t', '\n'])) {
            return None;
        }
        out.extend_from_slice(id.as_bytes());
        for k in ks {
            out.push(b'\t');
            out.extend_from_slice(k.as_bytes());
        }
        out.push(b'\n');
    }
    Some(out)
}

fn parse_verdicts(bytes: &[u8]) -> Option<Verdicts> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut out = BTreeMap::new();
    for line in text.lines().filter(|l| !l.is_empty()) {
        let mut parts = line.split('\t');
        let id = parts.next()?.to_owned();
        let ks: Vec<Refusal> = parts.map(str::to_owned).collect();
        out.insert(id, ks);
    }
    (!out.is_empty()).then_some(out)
}

fn census_inner(rel: &Release, collect_tokens: bool) -> Result<CensusRun, crate::ogram::Error> {
    let schema = Schema::new(&rel.schema).ok_or(crate::ogram::Error::Pin("schema types"))?;
    type Entry = (usize, Result<Lowered, Vec<Refusal>>, Vec<u8>);
    let mut by_card: BTreeMap<String, Entry> = BTreeMap::new();
    let mut token_faces = Vec::new();
    rel.faces(|f, line| {
        if !f.pool {
            return;
        }
        if collect_tokens {
            let profs = tokens::face_profiles(&f.card);
            if !profs.is_empty() {
                token_faces.push((f.oracle_id.clone(), profs));
            }
        }
        let e = by_card
            .entry(f.oracle_id.clone())
            .or_insert((0, Err(Vec::new()), Vec::new()));
        e.0 += 1;
        if e.0 > 1 {
            e.1 = Err(vec![format!("Layout::{}", f.layout)]);
            return;
        }
        e.1 = judge(&schema, f).map(|(card, kinds)| Lowered {
            oracle_id: f.oracle_id.clone(),
            name: f.name.clone(),
            kinds,
            card,
        });
        if e.1.is_ok() {
            e.2 = line.to_vec();
        }
    })?;
    let mut c = Census::default();
    let mut cards = Vec::new();
    let mut verdicts = BTreeMap::new();
    let mut raw = Vec::new();
    for (id, (_, r, line)) in by_card {
        match r {
            Ok(l) => {
                c.count(Ok(()));
                cards.push(l);
                verdicts.insert(id, Vec::new());
                raw.extend_from_slice(&line);
                raw.push(b'\n');
            }
            Err(ks) => {
                verdicts.insert(id, ks.clone());
                c.count(Err(ks));
            }
        }
    }
    write_cache(&cache_path(rel.dir()), &raw);
    if let Some(vraw) = format_verdicts(&verdicts) {
        write_cache(&verdicts_cache_path(rel.dir()), &vraw);
    }
    memo_put(&MEMO_LOWERED, rel.dir(), Arc::new(cards.clone()));
    memo_put(&MEMO_VERDICTS, rel.dir(), Arc::new(verdicts.clone()));
    Ok(CensusRun {
        census: c,
        cards,
        verdicts,
        token_faces,
    })
}

/// Walks every pool face, lowers what it can and counts the rest by kind.
/// Cards come back in Oracle-id order.
pub fn census(rel: &Release) -> Result<(Census, Vec<Lowered>), crate::ogram::Error> {
    let run = census_inner(rel, false)?;
    Ok((run.census, run.cards))
}

/// Walks every pool face once, returning the census, lowered cards, per-card
/// verdicts and token-making profiles together.
pub fn census_with_tokens(rel: &Release) -> Result<CensusRun, crate::ogram::Error> {
    census_inner(rel, true)
}

/// Writes the cache through a per-process temporary file and a rename, so a
/// concurrent [`cached`] never reads a half-written file. A directory that
/// cannot be written (a Bazel test sandbox mounts it read-only) leaves no
/// cache and fails nothing: the caller already holds the cards in memory.
fn write_cache(path: &Path, raw: &[u8]) {
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    if std::fs::write(&tmp, raw).is_ok() && std::fs::rename(&tmp, path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Every pool card's refusal kinds by Oracle id, empty when it lowers: the
/// same verdicts as [`census`], per card, for the per-card status writer
/// (`tools/analytics`, gitignored output; ids and kind names only).
pub fn verdicts(rel: &Release) -> Result<Verdicts, crate::ogram::Error> {
    if let Some(v) = memo_get(&MEMO_VERDICTS, rel.dir()) {
        return Ok((*v).clone());
    }
    let _guard = MEMO_INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = memo_get(&MEMO_VERDICTS, rel.dir()) {
        return Ok((*v).clone());
    }
    if let Ok(bytes) = std::fs::read(verdicts_cache_path(rel.dir()))
        && let Some(out) = parse_verdicts(&bytes)
    {
        memo_put(&MEMO_VERDICTS, rel.dir(), Arc::new(out.clone()));
        return Ok(out);
    }
    Ok(census_inner(rel, false)?.verdicts)
}

/// The lowerable-faces cache of this lowering in a release directory: its
/// name carries the faces hash and a hash of [`LOWERED`], this file's text
/// ([`SOURCE`]) and every family's name, version and kinds
/// ([`families::key`]), so a changed lowering never reads a stale cache.
fn cache_path(dir: &Path) -> PathBuf {
    let key = cache_key(SOURCE);
    dir.join(format!("lowered-{}.jsonl", &key[..16]))
}

/// The per-card verdicts cache matching [`cache_path`].
fn verdicts_cache_path(dir: &Path) -> PathBuf {
    let key = cache_key(SOURCE);
    dir.join(format!("verdicts-{}.tsv", &key[..16]))
}

/// The cache key for a given text of this file.
fn cache_key(source: &str) -> String {
    crate::sha256::hex(
        format!(
            "{}|{}|{LOWERED:?}|{LOWERED_PREFIX:?}|{}",
            crate::ogram::FACES_SHA256,
            crate::sha256::hex(source.as_bytes()),
            families::key()
        )
        .as_bytes(),
    )
}

fn read_lowered_cache(rel: &Release) -> Result<Option<Vec<Lowered>>, crate::ogram::Error> {
    let Ok(bytes) = std::fs::read(cache_path(rel.dir())) else {
        return Ok(None);
    };
    let schema = Schema::new(&rel.schema).ok_or(crate::ogram::Error::Pin("schema types"))?;
    let mut out = Vec::new();
    for line in bytes.split(|&c| c == b'\n').filter(|l| !l.is_empty()) {
        let v =
            crate::json::parse(line).map_err(|e| crate::ogram::Error::Json("lowered cache", e))?;
        let f = FaceRec::of(v);
        if let Ok((card, kinds)) = judge(&schema, &f) {
            out.push(Lowered {
                oracle_id: f.oracle_id,
                name: f.name,
                kinds,
                card,
            });
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

/// The lowerable pool cards, from the cache [`census`] writes, else by
/// running the census. Cards come back in Oracle-id order.
pub fn cached(rel: &Release) -> Result<Vec<Lowered>, crate::ogram::Error> {
    if let Some(v) = memo_get(&MEMO_LOWERED, rel.dir()) {
        return Ok((*v).clone());
    }
    let _guard = MEMO_INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = memo_get(&MEMO_LOWERED, rel.dir()) {
        return Ok((*v).clone());
    }
    if let Some(out) = read_lowered_cache(rel)? {
        memo_put(&MEMO_LOWERED, rel.dir(), Arc::new(out.clone()));
        return Ok(out);
    }
    Ok(census_inner(rel, false)?.cards)
}

/// Lowered cards and per-card verdicts together: uses the caches when both
/// are present, else computes both in one [`census`] pass so a cold release
/// directory never decodes `faces.jsonl.gz` twice.
pub fn cached_with_verdicts(
    rel: &Release,
) -> Result<(Vec<Lowered>, Verdicts), crate::ogram::Error> {
    if let (Some(c), Some(v)) = (
        memo_get(&MEMO_LOWERED, rel.dir()),
        memo_get(&MEMO_VERDICTS, rel.dir()),
    ) {
        return Ok(((*c).clone(), (*v).clone()));
    }
    let _guard = MEMO_INIT.lock().unwrap_or_else(|e| e.into_inner());
    let have_c = memo_get(&MEMO_LOWERED, rel.dir()).map(|v| (*v).clone());
    let have_v = memo_get(&MEMO_VERDICTS, rel.dir()).map(|v| (*v).clone());
    if let (Some(c), Some(v)) = (&have_c, &have_v) {
        return Ok((c.clone(), v.clone()));
    }
    let disk_v = have_v.or_else(|| {
        std::fs::read(verdicts_cache_path(rel.dir()))
            .ok()
            .and_then(|b| parse_verdicts(&b))
    });
    if let Some(v) = disk_v {
        memo_put(&MEMO_VERDICTS, rel.dir(), Arc::new(v.clone()));
        let c = match have_c {
            Some(c) => c,
            None => match read_lowered_cache(rel)? {
                Some(c) => {
                    memo_put(&MEMO_LOWERED, rel.dir(), Arc::new(c.clone()));
                    c
                }
                None => return census_inner(rel, false).map(|r| (r.cards, r.verdicts)),
            },
        };
        return Ok((c, v));
    }
    let run = census_inner(rel, false)?;
    Ok((run.cards, run.verdicts))
}

/// The kinds that refuse one face, else its lowering and the kinds it uses.
pub fn judge(schema: &Schema, f: &FaceRec) -> Result<(Card, BTreeSet<String>), Vec<Refusal>> {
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
    let attached_ok = !kinds.contains("ObjectRef::AttachedTo")
        || !statics::has_non_scope_attached(schema, f.card.get("abilities"));
    let mut missing: Vec<Refusal> = kinds
        .iter()
        .filter(|k| {
            !(lowered(k) || (attached_ok && k.as_str() == "ObjectRef::AttachedTo"))
                && !schema.is_vocabulary(k)
        })
        .cloned()
        .collect();
    missing.extend(mech::missing(&kinds));
    // Characteristics refuse by their own kind names, beside the abilities'.
    if let Err(r) = characteristics(&f.card, &f.printed_pt)
        && !r.starts_with("shape:")
    {
        missing.push(r);
    }
    if !missing.is_empty() {
        return Err(missing);
    }
    lower(f).map(|c| (c, kinds)).map_err(|r| vec![r])
}

#[cfg(test)]
mod key_tests {
    use super::*;

    #[test]
    fn a_lowering_source_change_changes_the_cache_key() {
        assert_eq!(cache_key(SOURCE), cache_key(SOURCE));
        assert_ne!(cache_key(SOURCE), cache_key(&format!("{SOURCE}\n// edit")));
    }

    #[test]
    fn creature_types_lower_but_custom_variants_refuse() {
        assert!(lowered("CreatureType::Stub"));
        assert!(lowered("SubType::Stub"));
        assert!(!lowered("CreatureType::Custom"));
        assert!(!lowered("SubType::Custom"));
        assert!(!lowered("CounterName::Custom"));
        let custom = crate::json::parse(
            br#"{"kind":"Subtype","args":{"Custom":{"domain":"Creature","name":"Stub"}}}"#,
        )
        .expect("json");
        assert_eq!(filter::filter(&custom), Err("SubType::Custom".into()));
    }
}
