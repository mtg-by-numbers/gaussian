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
pub(crate) mod activators;
mod backup;
pub mod cache;
pub mod case;
mod census;
pub mod census_out;
pub mod class;
pub mod dedup;
pub mod effects;
pub mod evict;
pub mod faces;
pub mod families;
pub mod filter;
pub mod index;
pub mod mech;
pub mod play;
pub mod proto;
pub mod saga;
pub mod split;
pub mod statics;
pub mod tokens;
pub mod transform;

// The lowering families (`families`): each owns its kinds, version and
// hooks; with every hook `None` the lowering is today's.
pub mod anyof;
pub mod arith;
pub mod atkdef;
pub mod attach;
pub mod cmdr;
pub mod costred;
pub mod enter;
pub mod evsubj;
pub mod flow;
pub mod gift;
pub mod grant;
pub mod kicker_branch;
pub mod lanes;
pub mod library;
pub mod modal;
// Wave 11.
pub mod casting;
pub mod cda;
pub mod counter;
pub mod cycling;
pub mod discard;
pub mod dmgtrig;
pub mod mana;
pub mod pay;
pub mod player_rule;
pub mod players;
pub mod rule;
pub mod sacrifice;
pub mod untap_next;
// M1L.
pub mod replace;
// Wave 12.
pub mod yard_cast;

use crate::census::{Census, Schema};
use crate::json::Value;
use crate::ogram::{FaceRec, Release};
use cache::verdicts_cache_path;
pub use case::CaseMarks;
use census::{MEMO_INIT, MEMO_LOWERED, MEMO_VERDICTS, census_beside, memo_get, memo_put};
pub use census_out::census_into;
pub use class::ClassLevel;
pub(crate) use dedup::{keyword_redundant, push_ability};
pub use faces::judge_card;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::{Card, Layout};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::CardType;
pub use index::cached_shared;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The kinds the lowering has a case for (a case may still refuse the
/// node's arrangement by shape).
pub const LOWERED: &[&str] = &[
    // Abilities and presentation (CR 113, 207.2c).
    "Ability::Keyword",
    "Ability::Spell",
    "Ability::Activated",
    "Ability::WithPresentation",
    "Ability::Triggered",
    "Ability::Class",
    "Ability::Saga",
    "Ability::Mystery",
    "Ability::Prototype",
    // Backup N (CR 702.165a), `lower::backup`.
    "Ability::Backup",
    // Trigger events (CR 603.1, 603.6, 500.1).
    "EventSpec::ZoneChange",
    "EventSpec::Turn",
    "EventSpec::Object",
    "EventSpec::Player",
    "EventSpec::Spell",
    "EventSpec::Batch",
    "EventSpec::FirstEachTurn",
    "EventSpec::NthEachTurn",
    "EventSpec::ClassLevel",
    "EventSpec::SagaChapter",
    // Lore counters (CR 122.1, 715.3), beside the lane's stun and page.
    "CounterName::LoreCounter",
    "BatchPer::Whole",
    "TurnPoint::UpkeepBegins",
    "TurnPoint::DrawStepBegins",
    "TurnPoint::FirstMainPhaseBegins",
    "TurnPoint::CombatBegins",
    "TurnPoint::SecondMainPhaseBegins",
    "TurnPoint::PostcombatMainPhaseBegins",
    // "Each of your main phases" (CR 505.1), `anyof`: both main phases.
    "TurnPoint::MainPhaseBegins",
    "TurnPoint::EndStepBegins",
    "ObjectEvent::Attacks",
    "ObjectEvent::Blocks",
    // "Becomes blocked" (CR 509.3c), `TriggerEvent::BecomesBlocked`.
    "ObjectEvent::BecomesBlocked",
    "ObjectEvent::BecomesTapped",
    "ObjectEvent::LeavesBattlefield",
    // "When this phases out" (CR 603.10b), `TriggerEvent::PhasesOut`.
    "ObjectEvent::PhasesOut",
    // Transform and convert (CR 701.27a, 701.28a, 712.6), `lower::transform`.
    "ObjectEvent::Transforms",
    "ObjectState::Transformed",
    "KeywordAction::Transform",
    "KeywordAction::Convert",
    "PlayerEvent::GainsLife",
    "PlayerEvent::LosesLife",
    // "Whenever a player loses the game" (CR 603.9), `TriggerEvent::PlayerLoses`.
    "PlayerEvent::LosesGame",
    // "Whenever you sacrifice a permanent" (CR 701.21a), `TriggerEvent::Sacrifices`.
    "PlayerEvent::Sacrifices",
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
    "Keyword::TrampleOverPlaneswalkers",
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
    "Keyword::Ward",
    "Keyword::Exalted",
    "Keyword::Flanking",
    "ActivationOrigin::Ordinary",
    // Crew is an activated ability like any other (CR 702.122a).
    "ActivationOrigin::Crew",
    "Instruction::Effect",
    // Costs (CR 118, 602.1a).
    "CostPart::TapSymbol",
    "CostPart::Mana",
    "CostPart::ChangeTapState",
    "CostPart::Sacrifice",
    "CostPart::Discard",
    "CostPart::Life",
    // A tap of other permanents (CR 602.2b) and crew's total-power tap
    // (CR 702.122a); the constraint is crew's own.
    "CostPart::Constrained",
    "SelectionConstraint::TotalProperty",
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
    "PlayerRef::GiftedPlayer",
    "PlayerRef::ActivePlayer",
    "PlayerSet::One",
    "PlayerSet::All",
    "PlayerSet::OpponentsOf",
    "PlayerSet::Targets",
    "ObjectRef::Source",
    "ObjectRef::Target",
    "ObjectRef::AttachedTo",
    // "Enchanted creature" read when the ability resolves: the source's host,
    // or, once the source left, the host it last had (CR 608.2h, 303.4).
    "ObjectRef::AttachedToCurrentOrLastKnown",
    // Lowered only as a set (`ObjectSet::One(EventSubject)` is the one-member
    // event group); `obj_ref` still refuses the bare reference (CR 603.2).
    "ObjectRef::EventSubject",
    // Lowered only inside the query "the card the source became": the self
    // zone-change trigger's target filter reads them as its source-card atom
    // (CR 400.7e, 603.6), and any other arrangement keeps its own refusal.
    "ObjectRef::Query",
    "ObjectRef::EventDestination",
    // Lowered only as a pump amount: "power and toughness each become twice
    // their current value" reads the object this effect affects (CR 613.4c,
    // 701.10a; `effects::pump_of_affected`), and `obj_ref` still refuses the
    // bare reference, as it does for `EventSubject`.
    "ObjectRef::Affected",
    "ObjectSet::InZone",
    "ObjectSet::One",
    "ObjectSet::Targets",
    "ObjectSet::Zone",
    "ObjectSet::Union",
    "ObjectSet::EventGroup",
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
    "DamageRider::ExcessTo",
    "Operation::Destroy",
    "Operation::SetTapped",
    "Operation::Move",
    "Operation::PutCounters",
    "Operation::Draw",
    "Operation::GainLife",
    "Operation::LoseLife",
    "Operation::Mill",
    "Operation::CreateRegenerationShields",
    "Operation::AddMana",
    "Operation::PlayCards",
    "PlayCost::Free",
    "Operation::Keyword",
    "KeywordAction::Investigate",
    "KeywordAction::BecomeMonarch",
    "KeywordAction::Explore",
    "KeywordAction::Amass",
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

fn characteristics(c: &Value, printed_pt: &str, cda_size: cda::Sized) -> Result<Card, Refusal> {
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
    // CR 204.2: a colour indicator lowers in `lower_face_in`; refuse a bad one here.
    faces::indicator_bits(c)?;
    card.cost = match ch.get("mana_cost") {
        None | Some(Value::Null) => None,
        Some(m) => Some(ability::mana_cost(m)?),
    };
    // CR 301.7b: a Vehicle has a printed size it takes on once it becomes a
    // creature, though as an artifact it has none (CR 208.3); without it the
    // crewed Vehicle is a 0/0 and dies (CR 704.5f).
    let vehicle =
        card.subtypes.iter().any(|s| s == "Vehicle") && !crate::toggle::on("vehicle-size-dropped");
    if card.is(CardType::Creature) || (vehicle && printed_pt == "Known") {
        let sides = ch.get("power_toughness").and_then(Value::arr);
        match printed_pt {
            "Known" => {
                let n = |x: &Value| x.int().and_then(|x| i16::try_from(x).ok());
                card.pt = match sides {
                    Some([p, t]) => Some((
                        n(p).ok_or_else(|| shape("power"))?,
                        n(t).ok_or_else(|| shape("toughness"))?,
                    )),
                    _ => return Err(shape("power and toughness")),
                };
            }
            // CR 208.2a, 604.3, 613.4a: base 0/0 until the counted CDA applies.
            // CR 208.2a, 604.3: a counted power alone (`*/N`) keeps N.
            "Variable" if sides.and_then(|s| cda_size.base(s)).is_some() => {
                card.pt = sides.and_then(|s| cda_size.base(s));
            }
            other => return Err(format!("PrintedPowerToughness::{other}")),
        }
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
                ..Default::default()
            },
        });
    }
}

/// A lowered face: the card, its layout, its Class levels and its Case marks.
type Face = (Card, Layout, Vec<ClassLevel>, Option<CaseMarks>);

fn lower_face(f: &FaceRec) -> Result<Face, Refusal> {
    let abs = f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]);
    // CR 607.2f, 607.2m: an ability anchored to a word is lowered against the
    // words of its own face's entry choice (CORE-3, `lanes::core_word`).
    let words = lanes::core_word::face_words(abs);
    lanes::core_word::with_words(words, || {
        flow::with_kickers(mech::kicker_costs(abs), || lower_face_in(f))
    })
}

/// [`lower_face`] with the face's kicker costs known to the flow family, its
/// card types known to the statics lowering (CR 205.2).
fn lower_face_in(f: &FaceRec) -> Result<Face, Refusal> {
    let mut card = characteristics(&f.card, &f.printed_pt, cda::cda_size(f))?;
    let one_shot = card.is(CardType::Instant) || card.is(CardType::Sorcery);
    let abs = f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]);
    let self_types = card.types.clone();
    let lowered: Result<(Layout, Vec<ClassLevel>, Option<CaseMarks>), Refusal> =
        statics::with_self_types(self_types, || {
            if f.layout == "class" {
                Ok((
                    Layout::Class,
                    class::flatten_face(&mut card, one_shot, abs)?,
                    None,
                ))
            } else if f.layout == "case" {
                let marks = case::flatten_face(&mut card, one_shot, abs)?;
                Ok((Layout::Case, Vec::new(), Some(marks)))
            } else if f.layout == "prototype" {
                for a in abs {
                    push_ability(&mut card, one_shot, a)?;
                }
                proto::check_lowered(&card)?;
                let normal = crate::toggle::on("prototype-lowers-as-normal");
                Ok((
                    if normal {
                        Layout::Normal
                    } else {
                        Layout::Prototype
                    },
                    Vec::new(),
                    None,
                ))
            } else {
                for a in abs {
                    push_ability(&mut card, one_shot, a)?;
                }
                Ok((mech::kw3::bestow::layout(&card), Vec::new(), None))
            }
        });
    let (layout, levels, case) = lowered?;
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
    if let Some(bits) = faces::indicator_bits(&f.card)? {
        card.abilities.push(Ability::ColourIndicator(bits));
    }
    intrinsic(&mut card);
    lanes::m1p_loyalty::intrinsic(&mut card, &f.card)?;
    Ok((card, layout, levels, case))
}

/// Lowers one face whose kinds all lower.
pub fn lower(f: &FaceRec) -> Result<Card, Refusal> {
    lower_face(f).map(|(card, ..)| card)
}

/// One lowered pool card.
#[derive(Clone, Debug, Default)]
pub struct Lowered {
    /// The card's Oracle id (for ordering; not card text).
    pub oracle_id: String,
    /// The face's name: for gitignored deck lists only, never tracked.
    pub name: String,
    /// The parser kinds its abilities use (kind names, not text).
    pub kinds: BTreeSet<String>,
    /// The card.
    pub card: Card,
    /// Card-frame layout (`Layout::Normal` unless Class, Case, Prototype, a
    /// double-faced, Adventure or split layout, CR 717.1, 719.1, 712.1, 716.1,
    /// 709).
    pub layout: Layout,
    /// The faces after `card` (face 0), in face order: a transforming or
    /// modal double-faced card's back face (CR 712.1, 712.6), an Adventurer's
    /// inset (CR 716.1), or a split card's two halves (CR 709.4, face 0 is
    /// their combination); empty otherwise.
    pub faces: Vec<Card>,
    /// Class levels beyond level 1 (`levels[0]` is level 2, CR 717.2a).
    pub levels: Vec<ClassLevel>,
    /// Where a Case's to-solve trigger and solved abilities sit in
    /// `card.abilities` (CR 720.3a, 720.3c); `None` for any other layout.
    pub case: Option<CaseMarks>,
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

/// Walks every pool face, lowers what it can and counts the rest by kind.
/// Cards come back in Oracle-id order.
pub fn census(rel: &Release) -> Result<(Census, Vec<Lowered>), crate::ogram::Error> {
    let run = census_beside(rel, false)?;
    Ok((run.census, run.cards))
}

/// Walks every pool face once, returning the census, lowered cards, per-card
/// verdicts and token-making profiles together.
pub fn census_with_tokens(rel: &Release) -> Result<CensusRun, crate::ogram::Error> {
    census_beside(rel, true)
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
        && let Some(out) = cache::parse_verdicts(&bytes)
    {
        memo_put(&MEMO_VERDICTS, rel.dir(), Arc::new(out.clone()));
        return Ok(out);
    }
    Ok(census_beside(rel, false)?.verdicts)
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
    if let Some(out) = cache::read_lowered_cache(rel)? {
        memo_put(&MEMO_LOWERED, rel.dir(), Arc::new(out.clone()));
        return Ok(out);
    }
    Ok(census_beside(rel, false)?.cards)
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
            .and_then(|b| cache::parse_verdicts(&b))
    });
    if let Some(v) = disk_v {
        memo_put(&MEMO_VERDICTS, rel.dir(), Arc::new(v.clone()));
        let c = match have_c {
            Some(c) => c,
            None => match cache::read_lowered_cache(rel)? {
                Some(c) => {
                    memo_put(&MEMO_LOWERED, rel.dir(), Arc::new(c.clone()));
                    c
                }
                None => return census_beside(rel, false).map(|r| (r.cards, r.verdicts)),
            },
        };
        return Ok((c, v));
    }
    let run = census_beside(rel, false)?;
    Ok((run.cards, run.verdicts))
}

/// The kinds that refuse one face, else its lowering (`Lowered`, with its
/// layout, Class level ranges and kinds).
pub fn judge(schema: &Schema, f: &FaceRec) -> Result<Lowered, Vec<Refusal>> {
    judge_as(schema, f, false)
}

/// [`judge`], with `dfc_face` set when the face is one side of a transforming
/// or modal double-faced card judged as a whole (`faces::judge_card`), which
/// lifts the layout gate (CR 712.1).
pub(crate) fn judge_as(
    schema: &Schema,
    f: &FaceRec,
    dfc_face: bool,
) -> Result<Lowered, Vec<Refusal>> {
    if f.status != "unique" || f.readings != 1 {
        return Err(vec![format!("Status::{}", f.status)]);
    }
    if !(dfc_face
        || f.layout == "normal"
        || (f.layout == "class" && class::is_class_face(&f.card))
        || (f.layout == "case" && case::is_case_face(&f.card))
        || (f.layout == "prototype" && proto::is_prototype_face(&f.card))
        || f.layout == "saga")
    {
        return Err(vec![format!("Layout::{}", f.layout)]);
    }
    let mut kinds = BTreeSet::new();
    let mut missing_set = BTreeSet::new();
    for a in f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
        let mut akinds = BTreeSet::new();
        schema.ability(a, &mut akinds);
        let grant_ok = enter::lowers_battlefield_grant(a);
        let replace_ok = replace::lowers_battlefield(a);
        // Crew's cost is the one position a count of "any number" lowers
        // (CR 702.122a), and a search's count (CR 701.23a); every other one
        // keeps the count's refusal.
        let tap_ok = ability::tapcost::handles(a) || library::search_any_number(a);
        let scrubbed_kinds = if library::look::has_chain_kind(&akinds)
            && let Some((scrubbed, filters)) = library::look::scrub_ability(a)
        {
            let mut sk = BTreeSet::new();
            schema.ability(&scrubbed, &mut sk);
            for flt in filters {
                schema.filter(flt, &mut sk);
            }
            Some(sk)
        } else {
            None
        };
        for k in scrubbed_kinds.as_ref().unwrap_or(&akinds) {
            if !lowered(k)
                && !schema.is_vocabulary(k)
                && !((grant_ok || replace_ok) && k == "ReplacementActive::Battlefield")
                && !(tap_ok && k == "Count::AnyNumber")
                && !lanes::exempt(a, k)
            {
                missing_set.insert(k.clone());
            }
        }
        kinds.extend(akinds);
    }
    let mut missing: Vec<Refusal> = missing_set.into_iter().collect();
    missing.extend(mech::missing(&kinds));
    // Characteristics refuse by their own kind names, beside the abilities'.
    if let Err(r) = characteristics(&f.card, &f.printed_pt, cda::cda_size(f))
        && !r.starts_with("shape:")
    {
        missing.push(r);
    }
    if !missing.is_empty() {
        return Err(missing);
    }
    lower_face(f)
        .map(|(card, layout, levels, case)| Lowered {
            oracle_id: f.oracle_id.clone(),
            name: f.name.clone(),
            kinds,
            card,
            layout,
            faces: Vec::new(),
            levels,
            case,
        })
        .map_err(|r| vec![r])
}

#[cfg(test)]
mod key_tests;
