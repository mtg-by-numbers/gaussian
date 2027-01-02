//! `gx-front::lower`: oracle-grammar IR to the designed `gx-ir` types, and
//! the pool census that refuses every other card by kind name.
//!
//! A pool card lowers when it is one face, every kind its abilities use is
//! read by the reader that meets it, its characteristics are in range
//! (card types, supertypes, mana symbols, printed power and toughness), and
//! every node lowers ([`filter`] for references, sets, filters and numbers;
//! [`ability`] for abilities, costs, targets and effects). Every refusal is
//! counted under a kind name or a `shape:` reason; no card text leaves this
//! module except the face's name, which the caller keeps out of tracked
//! files. What the engine can run is decided later, by `gx-compile`.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

pub mod ability;
mod act_cond;
pub(crate) mod activators;
mod attraction;
mod backup;
pub mod cache;
pub mod case;
mod census;
pub mod census_out;
mod choose_value;
pub(crate) mod clash;
pub mod class;
pub mod dedup;
pub mod dungeon;
pub mod effects;
pub mod evict;
pub mod faces;
mod family_filter;
pub mod filter;
mod host_filter;
pub mod index;
mod keyword_act;
pub mod mech;
pub mod meld;
pub mod misread;
pub mod opening;
mod paragraphs;
pub mod play;
pub mod predefined;
pub mod proto;
mod result_set;
mod results;
pub mod saga;
mod shares;
pub mod split;
mod spree;
pub mod stages;
pub mod statics;
mod sticker;
pub mod tokens;
pub mod transform;

// The lowering families: each owns its hooks; with every hook `None` the lowering is today's.
pub mod again;
pub mod anyof;
pub mod arith;
mod arrived;
pub mod atkdef;
pub mod attach;
pub mod chosen;
pub mod cmdr;
pub mod costred;
pub(crate) mod dice;
mod each_object;
mod effect_on;
pub mod enter;
pub mod evsubj;
mod excess;
pub(crate) mod exile_read;
pub mod flow;
pub(crate) mod found_read;
pub mod gift;
pub mod grant;
mod held;
pub(crate) mod history;
pub mod kicker_branch;
pub mod lanes;
pub mod library;
pub mod lossactive;
pub mod modal;
mod modeword;
pub mod mostlife;
mod pick_together;
pub(crate) mod picks;
pub(crate) mod thisway_lki;
mod token_entry;
mod token_may;
mod total_word;
mod xrun;
// Wave 11.
pub mod cast_filter;
pub mod casting;
pub mod cda;
pub mod counter;
pub mod cycling;
pub mod discard;
pub mod dmgtrig;
pub mod mana;
mod other_made;
pub mod owners;
pub mod pay;
mod period;
pub mod player_rule;
pub mod players;
pub mod rule;
pub mod sacrifice;
pub mod untap_next;
// M1L.
pub mod replace;
mod replace_body;
mod replace_counter;
mod replace_dies;
mod replace_draw;
mod replace_from;
mod replace_less;
mod replace_made;
mod replace_put_counters;
mod replace_then;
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
pub(crate) use dedup::push_printed as push_ability;
pub use faces::judge_card;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::{Card, Layout};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::CardType;
pub use index::cached_shared;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

/// A refusal: the kind name (or shape reason) that stops a card.
pub type Refusal = String;

pub(crate) fn kind(v: &Value) -> Option<&str> {
    v.get("kind").and_then(Value::str)
}

pub(crate) fn args(v: &Value) -> &Value {
    v.get("args").unwrap_or(&Value::Null)
}

/// The member `k` of the object `v`, null when it is absent.
pub(crate) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The result number a `Selected` read names.
pub(crate) fn selected_id(v: &Value) -> Option<i64> {
    (kind(v) == Some("Selected"))
        .then(|| args(v).int())
        .flatten()
}

/// The ability `a` without the presentations around it.
pub(crate) fn presented(mut a: &Value) -> &Value {
    while kind(a) == Some("WithPresentation") {
        a = field(args(a), "ability");
    }
    a
}

/// The arguments of the printed mechanic `name` that `a` is, through its presentation.
pub(crate) fn mechanic_named<'a>(a: &'a Value, name: &str) -> Option<&'a Value> {
    let a = presented(a);
    let x = args(a);
    let named = kind(a) == Some("Mechanic") && x.get("mechanic").and_then(Value::str) == Some(name);
    named.then_some(x)
}

/// Whether `is` holds of `v` or of a node anywhere in it: asked of a node before what it holds,
/// members and elements in their order, ending at the first yes.
pub(crate) fn any_node(v: &Value, is: &dyn Fn(&Value) -> bool) -> bool {
    is(v)
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| any_node(x, is)),
            Value::Arr(xs) => xs.iter().any(|x| any_node(x, is)),
            _ => false,
        }
}

/// Whether a node of kind `k` is anywhere in `v`.
pub(crate) fn holds(v: &Value, k: &str) -> bool {
    any_node(v, &|v| kind(v) == Some(k))
}

/// The key of a one-entry object, and its value.
pub(crate) fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k.as_str(), x)),
        _ => None,
    }
}

/// Whether the object `v` has exactly the members `want`, so that an unknown member refuses.
pub(crate) fn keys(v: &Value, want: &[&str]) -> bool {
    v.obj().is_some_and(|m| {
        m.len() == want.len() && want.iter().all(|k| m.iter().any(|(n, _)| n == k))
    })
}

/// Whether `v` is the one player who is the ability's controller.
pub(crate) fn one_you(v: &Value) -> bool {
    kind(v) == Some("One") && is_you(args(v))
}

/// Whether `v` is the ability's controller.
pub(crate) fn is_you(v: &Value) -> bool {
    kind(v) == Some("AbilityController")
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
pub(crate) fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

/// An object of raw card data with the members `members`, in that order.
pub(crate) fn obj(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(
        members
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect(),
    )
}

/// `v` with every node `f` answers for replaced by its answer, the outermost first: what `f`
/// puts in is not walked again, and a node it leaves is copied with its members walked. It
/// records no read of its own.
pub(crate) fn replace_nodes(v: &Value, f: &mut dyn FnMut(&Value) -> Option<Value>) -> Value {
    if let Some(new) = f(v) {
        return new;
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace_nodes(x, f)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace_nodes(x, f)).collect()),
        _ => v.clone(),
    }
}

/// What a lazy rewrite answers: the new value, `None` when nothing changed, or a refusal.
type Swapped<E> = Result<Option<Value>, E>;

/// `v` with each member or element `each` answers for replaced by the answer; `each` is told a
/// member's name (`""` for an element). `None` when it answers for none, so nothing is copied.
/// A refusal of `each` ends the walk. It records no read of its own.
pub(crate) fn try_replace_members<E>(
    v: &Value,
    each: &mut dyn FnMut(&str, &Value) -> Swapped<E>,
) -> Swapped<E> {
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (k, x)) in m.iter().enumerate() {
                if let Some(new) = each(k, x)? {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = each("", x)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}

/// [`try_replace_members`] where `each` can't refuse.
pub(crate) fn replace_members(
    v: &Value,
    each: &mut dyn FnMut(&str, &Value) -> Option<Value>,
) -> Option<Value> {
    let Ok(new) = try_replace_members::<core::convert::Infallible>(v, &mut |k, x| Ok(each(k, x)));
    new
}

/// A `{"kind": k, "args": a}` node of raw card data, in that order.
pub(crate) fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![
        ("kind".into(), Value::Str(k.into())),
        ("args".into(), a),
    ])
}

/// The number `v` is, when it is a plain one (`Constant`, CR 107.1).
pub(crate) fn constant(v: &Value) -> Option<i64> {
    (kind(v) == Some("Constant")).then(|| args(v).int())?
}

/// Whether the arguments `a` of a read of a result name the objects as they were `Before` the
/// instruction or `After` it (CR 608.2h), `None` for any other word. A read with no such word is of
/// what the instruction left.
pub(crate) fn before(a: &Value) -> Option<bool> {
    match a.get("phase") {
        None => Some(false),
        Some(p) => match p.str()? {
            "Before" => Some(true),
            "After" => Some(false),
            _ => None,
        },
    }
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

fn characteristics(
    c: &Value,
    printed_pt: &str,
    cda_size: cda::Sized,
) -> Result<(Card, bool), Refusal> {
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
        card.subtypes
            .push(filter::subtype(s.str().unwrap_or("?")).to_owned());
    }
    card.lights = lights(c, &card)?;
    // CR 204.2: a colour indicator lowers in `lower_face_in`; refuse a bad one here.
    faces::indicator_bits(c)?;
    card.cost = match ch.get("mana_cost") {
        None | Some(Value::Null) => None,
        Some(m) => Some(ability::mana_cost(m)?),
    };
    // CR 301.7b: a Vehicle has a printed size it takes on once it becomes a
    // creature, though as an artifact it has none (CR 208.3); without it the
    // crewed Vehicle is a 0/0 and dies (CR 704.5f). A Vehicle printed `*/N`
    // keeps N too (CR 208.2a, 604.3), as a creature printed so does.
    let vehicle =
        card.subtypes.iter().any(|s| s == "Vehicle") && !crate::toggle::on("vehicle-size-dropped");
    let mut var_pt = false;
    if card.is(CardType::Creature) || (vehicle && matches!(printed_pt, "Known" | "Variable")) {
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
            // CR 208.2b, 614.12: a `*/*` with no CDA is 0/0 off the battlefield when an
            // entry replacement defines its size (`lower_face_in` verifies one lowers).
            "Variable"
                if cda_size == cda::Sized::No && sides.is_some_and(cda::plain_star_sides) =>
            {
                card.pt = Some((0, 0));
                var_pt = true;
            }
            other => return Err(format!("PrintedPowerToughness::{other}")),
        }
    }
    // CR 903.3, 721.2: a Spacecraft has no size until its station bands give one;
    // the box its face prints is the one its counter stages state, and a face that
    // prints none (`printed_pt` not `Known`) has none.
    if card.subtypes.iter().any(|s| s == "Spacecraft")
        && printed_pt == "Known"
        && !crate::toggle::on("vehicle-size-dropped")
    {
        card.pt = station_box(c);
    }
    Ok((card, var_pt))
}

/// The lit numbers of the Attraction `card` (CR 718.1), number `n` at bit `n - 1`. One whose lights the data does not
/// say is refused: it is no Attraction that nothing visits.
fn lights(c: &Value, card: &Card) -> Result<u8, Refusal> {
    if !card.subtypes.iter().any(|s| s == "Attraction") {
        return Ok(0);
    }
    let lit = c.get("attraction_lights").and_then(Value::arr);
    let bits = lit
        .unwrap_or(&[])
        .iter()
        .try_fold(0u8, |b, n| match n.int() {
            Some(n @ 1..=6) => Some(b | 1 << (n - 1)),
            _ => None,
        });
    bits.filter(|&b| b != 0)
        .ok_or_else(|| shape("attraction lights"))
}

/// The power and toughness a Spacecraft's counter stages print: the first
/// stage that states a size (CR 721.2).
fn station_box(c: &Value) -> Option<(i16, i16)> {
    let n = |x: &Value| x.int().and_then(|x| i16::try_from(x).ok());
    c.get("abilities")?.arr()?.iter().find_map(|a| {
        a.get("args")?.get("stages")?.arr()?.iter().find_map(|st| {
            match st.get("power_toughness")?.arr()? {
                [p, t] => Some((n(p)?, n(t)?)),
                _ => None,
            }
        })
    })
}

/// CR 305.6: each basic land type grants `{T}: Add` its colour, emitted in
/// canonical WUBRG order (`Plains`, `Island`, `Swamp`, `Mountain`, `Forest`).
/// The one function a card ([`intrinsic`]) and a token face
/// (`tokens::face`) both call: `is_land` and the subtypes are the face's.
pub(super) fn basic_land_abilities(is_land: bool, subtypes: &[String]) -> Vec<Ability> {
    const BASICS: [(&str, Mana); 5] = [
        ("Plains", Mana::W),
        ("Island", Mana::U),
        ("Swamp", Mana::B),
        ("Mountain", Mana::R),
        ("Forest", Mana::G),
    ];
    if !is_land {
        return Vec::new();
    }
    BASICS
        .iter()
        .filter(|(subtype, _)| subtypes.iter().any(|s| s == subtype))
        .map(|&(_, mana)| Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::AddMana(vec![(mana, 1)])],
                ..Default::default()
            },
        })
        .collect()
}

fn intrinsic(card: &mut Card) {
    let granted = basic_land_abilities(card.is(CardType::Land), &card.subtypes);
    card.abilities.extend(granted);
}

/// A lowered face: the card, its layout, its Class levels and its Case marks.
type Face = (Card, Layout, Vec<ClassLevel>, Option<CaseMarks>);

fn lower_face(f: &FaceRec) -> Result<Face, Refusal> {
    held::check(&f.oracle_id)?;
    // The `CardMisreadKept` wrong engine: the data's old readings are put back.
    if let Some(old) = misread::fix(f) {
        return lower_face(&old);
    }
    // The cards whose text the data misreads, read back from the original (#3536).
    let right = misread::corrected(f);
    // "This card's other abilities" are the face's own, written out where they are given (CR 113.10).
    let given = statics::other_abilities(&right.as_ref().unwrap_or(f).card);
    let given = given.map(|card| FaceRec { card, ..f.clone() });
    if let Some(right) = given.or(right) {
        let since = crate::fields::mark();
        let out = lower_face_as(&right)?;
        crate::fields::read_rewritten(since, &f.card, &right.card);
        return Ok(out);
    }
    lower_face_as(f)
}

/// [`lower_face`] of the data as it stands.
fn lower_face_as(f: &FaceRec) -> Result<Face, Refusal> {
    if sticker::is_sheet(&f.card) {
        return Ok((sticker::sheet(&f.card)?, Layout::Normal, Vec::new(), None));
    }
    let spoiled = misread::spoil(f);
    let f = spoiled.as_ref().unwrap_or(f);
    let abs = f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]);
    mech::kw3::kick_bits(abs)?;
    // CR 607.2f, 607.2m: an ability anchored to a word is lowered against the
    // words of its own face's entry choice (CORE-3, `lanes::core_word`).
    let words = lanes::core_word::face_words(abs);
    let ch = f.card.get("characteristics");
    let mana = ch.and_then(|c| c.get("mana_cost"));
    lanes::core_word::with_words(words, || {
        lanes::paid_cast::with_additional(abs, mana, || {
            flow::with_kickers(mech::kicker_costs(abs), || lower_face_in(f))
        })
    })
}

/// Lowers the abilities of a normal-layout face, handling paired Haunt faces (CR 702.55a-c) first.
fn lower_normal_abilities(card: &mut Card, one_shot: bool, abs: &[Value]) -> Result<(), Refusal> {
    if let Some(res) = mech::kw3::kw4::returns::haunt_face(card, one_shot, abs) {
        return res;
    }
    for a in abs {
        push_ability(card, one_shot, a)?;
    }
    Ok(())
}

/// [`lower_face`] with the face's kicker costs known to the flow family, its
/// card types known to the statics lowering (CR 205.2).
fn lower_face_in(f: &FaceRec) -> Result<Face, Refusal> {
    let (mut card, var_pt) = characteristics(&f.card, &f.printed_pt, cda::cda_size(f))?;
    let one_shot = card.is(CardType::Instant) || card.is(CardType::Sorcery);
    let abs = f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]);
    let self_types = card.types.clone();
    let lowered: Result<(Layout, Vec<ClassLevel>, Option<CaseMarks>), Refusal> =
        statics::with_self(self_types, &f.name, || {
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
                lower_normal_abilities(&mut card, one_shot, abs)?;
                // CR 603.11: a static and the triggers after it share a paragraph.
                card.paragraphs = paragraphs::of(&card.abilities);
                Ok((mech::kw3::bestow::layout(&card), Vec::new(), None))
            }
        });
    let has_becomes = card
        .abilities
        .iter()
        .any(|a| matches!(a, Ability::Enter(e) if e.becomes_choice.is_some()));
    let (layout, levels, case) = match lowered {
        Ok(v) if !var_pt || has_becomes => v,
        Ok(_) => return Err("PrintedPowerToughness::Variable".into()),
        Err(_) if var_pt && !has_becomes => return Err("PrintedPowerToughness::Variable".into()),
        Err(e) => return Err(e),
    };
    players::chosen::check_face(abs)?;
    players::chosen::keep_object(&mut card.abilities, abs)?;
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
    // CR 601.2i: what is noted beside no cost.
    if let (false, Some(k)) = (
        lanes::paid_cast::has_additional(),
        casting::as_cast::noted(),
    ) {
        let note = gx_ir::casting::Casting::Noted(Box::new(k));
        card.abilities.push(Ability::Casting(Box::new(note)));
    }
    intrinsic(&mut card);
    lanes::m1p_loyalty::intrinsic(&mut card, &f.card)?;
    lanes::m1p_loyalty::intrinsic_defense(&mut card, &f.card)?;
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
    /// The printed name of each of `faces` (CR 201.4b, 201.4d, 201.4f).
    pub face_names: Vec<String>,
    /// Class levels beyond level 1 (`levels[0]` is level 2, CR 717.2a).
    pub levels: Vec<ClassLevel>,
    /// Where a Case's to-solve trigger and solved abilities sit in
    /// `card.abilities` (CR 720.3a, 720.3c); `None` for any other layout.
    pub case: Option<CaseMarks>,
    /// A meld card's partner and the card the pair makes, by name (CR 701.42b, 712.1);
    /// `None` for any other card and for the melded card itself.
    pub meld: Option<(String, String)>,
}

impl Lowered {
    /// Whether this card exists only as the result of a meld: a `meld`-layout
    /// record that names no partner (CR 701.42a, 712.1). It is never a card of a
    /// deck or a pool; every list of cards to deal, pick or count leaves it out
    /// through this one test.
    #[must_use]
    pub fn is_meld_result(&self) -> bool {
        self.layout == Layout::Meld && self.meld.is_none()
    }

    /// Whether a deck picker may fill a deck with this card: no melded card, and no Attraction, which is in a deck of
    /// its own and does not count toward the deck's size (CR 718.2).
    #[must_use]
    pub fn fills_a_deck(&self) -> bool {
        !self.is_meld_result() && self.card.lights == 0
    }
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
    /// Every lowered card's members present and not read by its lowering,
    /// by Oracle id: JSON paths into the card IR, a later face's under
    /// `faces[i].` (#3536, [`crate::fields::tallied`]); filled by
    /// [`census_with_tokens`] only, empty from [`census`].
    pub unread: BTreeMap<String, Vec<String>>,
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

/// [`CensusRun`] as the process's one shared pass (the cards and verdicts are
/// the same allocations [`cached_shared`] and [`verdicts_shared`] return).
pub struct SharedRun {
    /// Aggregate census counts and refusing kinds.
    pub census: Census,
    /// Every lowered pool card, in Oracle-id order.
    pub cards: Arc<Vec<Lowered>>,
    /// Every pool card's refusal kinds by Oracle id (empty when lowered).
    pub verdicts: Arc<Verdicts>,
    /// Non-empty token-making profiles per pool face: `(oracle_id, profiles)`.
    pub token_faces: Vec<(String, Vec<String>)>,
    /// Every lowered card's members present and not read by its lowering,
    /// by Oracle id: JSON paths into the card IR, a later face's under
    /// `faces[i].` (#3536, [`crate::fields::tallied`]); filled by
    /// [`census_with_tokens`] only, empty from [`census`].
    pub unread: BTreeMap<String, Vec<String>>,
}

/// [`census_with_tokens`] once per process, release directory and pool: the first
/// call walks the pool faces, later calls (concurrent ones wait for it) return
/// the same run, so a test program holds one census, not one per test.
pub fn census_with_tokens_shared(rel: &Release) -> Result<Arc<SharedRun>, crate::ogram::Error> {
    type Memo = Vec<(census::MemoKey, Arc<SharedRun>)>;
    static RUNS: Mutex<Memo> = Mutex::new(Vec::new());
    let find = || memo_get(&RUNS, rel);
    if let Some(r) = find() {
        return Ok(r);
    }
    let _guard = RUNS_INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(r) = find() {
        return Ok(r);
    }
    let run = census_with_tokens(rel)?;
    let cards = memo_get(&MEMO_LOWERED, rel).unwrap_or_else(|| Arc::new(run.cards));
    let verdicts = memo_get(&MEMO_VERDICTS, rel).unwrap_or_else(|| Arc::new(run.verdicts));
    let shared = Arc::new(SharedRun {
        census: run.census,
        cards,
        verdicts,
        token_faces: run.token_faces,
        unread: run.unread,
    });
    memo_put(&RUNS, rel, Arc::clone(&shared));
    Ok(shared)
}
static RUNS_INIT: Mutex<()> = Mutex::new(());

/// Every pool card's refusal kinds by Oracle id, empty when it lowers: the
/// same verdicts as [`census`], per card, for the per-card status writer
/// (`tools/analytics`, gitignored output; ids and kind names only).
///
/// A deep copy of the process's one table; a caller that only reads it takes
/// [`verdicts_shared`].
pub fn verdicts(rel: &Release) -> Result<Verdicts, crate::ogram::Error> {
    Ok((*verdicts_shared(rel)?).clone())
}

/// [`verdicts`] as the process's one shared table: every call for one release
/// directory returns the same allocation (a caller that changes its copy clones
/// it, `Arc::make_mut`).
pub fn verdicts_shared(rel: &Release) -> Result<Arc<Verdicts>, crate::ogram::Error> {
    if let Some(v) = memo_get(&MEMO_VERDICTS, rel) {
        return Ok(v);
    }
    let _guard = MEMO_INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = memo_get(&MEMO_VERDICTS, rel) {
        return Ok(v);
    }
    if let Some(Ok(bytes)) = verdicts_cache_path(rel).map(std::fs::read)
        && let Some(out) = cache::parse_verdicts(&bytes)
    {
        let arc = Arc::new(out);
        memo_put(&MEMO_VERDICTS, rel, Arc::clone(&arc));
        return Ok(arc);
    }
    let run = census_beside(rel, false)?;
    Ok(memo_get(&MEMO_VERDICTS, rel).unwrap_or_else(|| Arc::new(run.verdicts)))
}

/// The lowerable pool cards, from the cache [`census`] writes, else by
/// running the census. Cards come back in Oracle-id order.
///
/// A deep copy of the process's one table; a caller that only reads it takes
/// [`cached_shared`].
pub fn cached(rel: &Release) -> Result<Vec<Lowered>, crate::ogram::Error> {
    Ok((*cached_shared(rel)?).clone())
}

/// Lowered cards and per-card verdicts together: uses the caches when both
/// are present, else computes both in one [`census`] pass so a cold release
/// directory never decodes `faces.jsonl.gz` twice. Deep copies; see
/// [`cached_with_verdicts_shared`].
pub fn cached_with_verdicts(
    rel: &Release,
) -> Result<(Vec<Lowered>, Verdicts), crate::ogram::Error> {
    let (c, v) = cached_with_verdicts_shared(rel)?;
    Ok(((*c).clone(), (*v).clone()))
}

/// [`cached_with_verdicts`] as the process's shared tables (no copy). The cards
/// come first: a cold directory's census fills both memos, so the verdicts
/// never run a second census.
pub fn cached_with_verdicts_shared(
    rel: &Release,
) -> Result<(Arc<Vec<Lowered>>, Arc<Verdicts>), crate::ogram::Error> {
    let c = cached_shared(rel)?;
    let v = verdicts_shared(rel)?;
    Ok((c, v))
}

/// The kinds that refuse one face, else its lowering (`Lowered`, with its
/// layout, Class level ranges and kinds).
pub fn judge(schema: &Schema, f: &FaceRec) -> Result<Lowered, Vec<Refusal>> {
    judge_as(schema, f, false)
}

/// The face gates of [`judge_as`], before any ability is judged: one unique
/// reading and a layout that lowers (`dfc_face` lifts the
/// last, CR 712.1).
fn face_gate(f: &FaceRec, dfc_face: bool) -> Result<(), Vec<Refusal>> {
    if f.status != "unique" || f.readings != 1 {
        return Err(vec![format!("Status::{}", f.status)]);
    }
    if !(dfc_face
        || f.layout == "normal"
        || (f.layout == "class" && class::is_class_face(&f.card))
        || (f.layout == "case" && case::is_case_face(&f.card))
        || (f.layout == "prototype" && proto::is_prototype_face(&f.card))
        || f.layout == "leveler"
        || f.layout == "mutate"
        || f.layout == "saga"
        || (f.layout == "double_faced_token" && dungeon::is_dungeon(&f.card)))
    {
        return Err(vec![format!("Layout::{}", f.layout)]);
    }
    Ok(())
}

/// [`judge`], with `dfc_face` set when the face is one side of a transforming
/// or modal double-faced card judged as a whole (`faces::judge_card`), which
/// lifts the layout gate (CR 712.1).
pub(crate) fn judge_as(
    schema: &Schema,
    f: &FaceRec,
    dfc_face: bool,
) -> Result<Lowered, Vec<Refusal>> {
    face_gate(f, dfc_face)?;
    let mut kinds = BTreeSet::new();
    for a in f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
        schema.ability(a, &mut kinds);
    }
    sticker::kinds(schema, f, &mut kinds);
    let mut missing: Vec<Refusal> = mech::missing(&kinds).collect();
    // Characteristics refuse by their own kind names, beside the abilities'.
    if let Err(r) = characteristics(&f.card, &f.printed_pt, cda::cda_size(f))
        && !r.starts_with("shape:")
    {
        missing.push(r);
    }
    if !missing.is_empty() {
        return Err(missing);
    }
    // #3536: the census's full pass keeps the face's unread members (`fields::face`).
    crate::fields::face(&f.oracle_id, f.face_index, &f.card, || lower_face(f))
        .map(|(card, layout, levels, case)| Lowered {
            oracle_id: f.oracle_id.clone(),
            name: f.name.clone(),
            kinds,
            card,
            layout,
            faces: Vec::new(),
            face_names: Vec::new(),
            levels,
            case,
            meld: None,
        })
        .map_err(|r| vec![r])
}

#[cfg(test)]
mod key_tests;
