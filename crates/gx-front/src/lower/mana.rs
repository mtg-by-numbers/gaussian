//! `gx-front::lower::mana`: the mana lowering family: mana productions beyond the fixed ones, and restrictions on spending mana (CR 106.1, 106.6, 106.6a).
//!
//! [`production`] lowers a repeated production ("add three mana of any one
//! colour", "add two mana in any combination of colours") when its count is
//! a constant: one type, or one choice of type made once for all the units
//! (`Once`), is the existing `AddMana` or `AddManaChoice` with the product
//! as its amount (CR 106.1, 106.4). A choice made for each unit
//! (`EachUnit`) needs one choice per unit and is refused `shape:mana each unit`;
//! a count of objects is `AddManaCounted` (read on resolution, CR 106.4; one choice of the five colours
//! for the whole count is its `Mana::Any`; a pick for each unit of a count is `AddManaCountedEach`,
//! one loop in a routine that keeps its registers, so the compile refuses it in a mana ability); any other non-`Fixed` `filter::number` expression lowers the same way and unsupported shapes are refused at compile time.
//!
//! "Two mana of different colours" (`DifferentColors`) is `Effect::AddManaDifferent`
//! for two or three, one pick among the sets of that many colours; four or five
//! is a choice among the sets (`Effect::ChooseAmong`, CR 106.1). Two or three
//! with a spending restriction [`restriction`] lowers is `Effect::AddManaDifferentMore`.
//!
//! [`restriction`] lowers a fixed production of mana that may be spent only
//! to cast spells of a card type, to cast spells of one creature subtype, or
//! to activate abilities of sources of one (CR 106.6, 106.6a) to
//! `AddManaMore`. The card-type restriction is the closed set of
//! `gx_ir::mana::Use`, the corpus's most printed kinds; a lone `Subtype`
//! filter is the subtype its units carry, and `AllOf[CardType Creature,
//! Subtype S]` is a creature spell of that subtype (`spell` `Creature`, both
//! conditions: CR 106.6, 205.3). One mana of any colour is `Mana::Any`,
//! which the compile splits into one ability per colour (CR 106.1, 605.1a).
//! A card-type restriction outside that set, riders on spending (`shape:mana when spent`), mana that
//! lasts past its step (`shape:mana persists`) and a choice of other than the five colours are each
//! refused by their own name; the creature type its source chose is `ManaMore::of_chosen`
//! (`chosen`); the colour its source chose is one member of a choice beside fixed types (CR 607.2:
//! "add {B} or one mana of the chosen colour"), once; a fixed colour lowers with any restriction,
//! since the colour identity reads the production (`gx-compile` `layout::produced`).
//!
//! [`could::could_produce`] lowers "one mana of any colour (or type) that a permanent could produce"
//! (CR 106.7) to a choice of types whose activated ability is gated by `ActCond::CouldProduce` of
//! the permanents read; only an activated ability of one such mana body lowers ([`could::CouldGuard`]).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{number, player_set};
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use commander::shares_commander_type;
use gx_ir::effect::{Effect, Mana};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::mana::{ManaMore, ManaRider, ManaWhenSpent, RiderUntil, SpentOn, Use};
use gx_ir::value::Value as Num;

mod chosen;
mod commander;
mod could;
mod different;
mod persist;
mod prohibit;
mod prop;

pub use could::{CouldGuard, could_scope};

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The five colours in W U B R G order.
const FIVE: [Mana; 5] = [Mana::W, Mana::U, Mana::B, Mana::R, Mana::G];

/// A production's parts: fixed amounts per type, one choice of type,
/// per-unit choices of colour, or a counted amount.
enum Prod {
    Fixed(Vec<(Mana, u8)>),
    Choice(Vec<Mana>, u8),
    /// `n` independent choices of 1 mana of any of the five colours (CR 106.1).
    EachUnit(u8),
    /// One type, `per` units for each of a counted number (CR 106.4).
    Counted(Mana, u8, Num),
    /// One unit for each of a counted number, each of a type picked among
    /// the colours (CR 106.1, 106.4).
    CountedEach(Vec<Mana>, Num),
}

/// One `Amount` of a mana type: its type and its constant count.
fn amount(x: &Value) -> Result<(Mana, u8), Refusal> {
    let am = x.get("Amount").ok_or_else(|| shape("mana production"))?;
    let n = match number(field(am, "amount"))? {
        Num::Fixed(n) => u8::try_from(n).map_err(|_| shape("mana amount"))?,
        _ => return Err(shape("mana amount")),
    };
    let color = am.get("color").and_then(Value::str);
    // CR 607.2, 106.1: the colour its source's controller chose as it entered.
    let c = if color == Some("Chosen") {
        Mana::Chosen
    } else {
        super::ability::mana(color).ok_or_else(|| shape("mana colour"))?
    };
    Ok((c, n))
}

/// The count of a `Repeat`, a constant of 1 to 255.
fn count(r: &Value) -> Result<u8, Refusal> {
    match number(field(r, "amount")) {
        Ok(Num::Fixed(n)) => u8::try_from(n)
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| shape("mana repeat amount")),
        _ => Err(shape("mana repeat amount")),
    }
}

/// CR 106.1, 106.4: one type among at least two distinct types, each for the
/// same positive amount, scaled by `times`.
fn choose_one(xs: &[Value], times: u8) -> Result<(Vec<Mana>, u8), Refusal> {
    let alts = xs.iter().map(amount).collect::<Result<Vec<_>, _>>()?;
    // CR 607.2, 106.1: the colour its source chose may be one member, once,
    // beside fixed types ("add {B} or one mana of the chosen colour").
    if alts.iter().filter(|a| a.0 == Mana::Chosen).count() > 1 {
        return Err(shape("mana choice"));
    }
    let n = alts.first().map_or(0, |a| a.1);
    if alts.iter().any(|a| a.1 != n) {
        return Err(shape("mana choice"));
    }
    let scaled = n.checked_mul(times).ok_or_else(|| shape("mana amount"))?;
    let mut colours: Vec<Mana> = alts.into_iter().map(|a| a.0).collect();
    colours.sort_unstable();
    colours.dedup();
    if scaled == 0 || colours.len() < 2 {
        return Err(shape("mana choice"));
    }
    Ok((colours, scaled))
}

/// CR 106.1: a choice among bundles ("two of A, one each of A and B, or two
/// of B"): each member one fixed amount or a list of them, none the colour
/// its source chose. One `AddMana` per bundle, in printed order, as the arms
/// of `Effect::ChooseAmong` (the compile splits it into one ability per
/// bundle, CR 605.1a). `None` for any other shape, so `choose_one`'s refusal
/// stands.
fn bundles(xs: &[Value]) -> Option<Effect> {
    if xs.len() < 2 {
        return None;
    }
    let mut arms = Vec::with_capacity(xs.len());
    for x in xs {
        let list: Vec<(Mana, u8)> = match x.get("All").and_then(Value::arr) {
            Some(ys) => ys.iter().map(amount).collect::<Result<_, _>>().ok()?,
            None => vec![amount(x).ok()?],
        };
        if list.is_empty() || list.iter().any(|(m, n)| *m == Mana::Chosen || *n == 0) {
            return None;
        }
        arms.push(vec![Effect::AddMana(list)]);
    }
    // A choice among equal bundles is no choice (CR 106.1).
    let distinct = arms.iter().enumerate().all(|(i, a)| !arms[..i].contains(a));
    distinct.then_some(Effect::ChooseAmong(arms))
}

/// A production of one type or a choice of types, its units scaled by
/// `times` (the count of a `Repeat` made once, CR 106.4).
fn prod(m: &Value, times: u8) -> Result<Prod, Refusal> {
    let scale = |n: u8| n.checked_mul(times).ok_or_else(|| shape("mana amount"));
    if m.get("Amount").is_some() {
        let (c, n) = amount(m)?;
        return Ok(Prod::Fixed(vec![(c, scale(n)?)]));
    }
    if let Some(xs) = m.get("All").and_then(Value::arr) {
        let mut out = Vec::new();
        for x in xs {
            let (c, n) = amount(x)?;
            out.push((c, scale(n)?));
        }
        return Ok(Prod::Fixed(out));
    }
    if let Some(xs) = m.get("ChooseOne").and_then(Value::arr) {
        let (colours, n) = choose_one(xs, times)?;
        return Ok(Prod::Choice(colours, n));
    }
    if let Some(r) = m.get("Repeat") {
        return repeat(r, times);
    }
    Err(shape("mana production"))
}

/// A `Repeat` whose count is `c`, a number of objects (CR 106.4): its one
/// fixed production, each unit repeated for each of the count. A choice of one
/// of the five colours made once for the whole count is `Mana::Any` in the
/// counted production, split into one ability per colour by the compile
/// (CR 106.1, 605.1a); a choice for each unit, of other types, or of the
/// colour its source chose, is `shape:mana counted choice`.
fn counted(r: &Value, c: Num, times: u8) -> Result<Prod, Refusal> {
    let once = r.get("choice").and_then(Value::str) == Some("Once");
    let v = match prod(field(r, "production"), 1)? {
        Prod::Fixed(v) => v,
        Prod::Choice(colours, n) if once && colours == FIVE => {
            let per = n.checked_mul(times).ok_or_else(|| shape("mana amount"))?;
            return Ok(Prod::Counted(Mana::Any, per, c));
        }
        // A pick for each unit, one unit each (CR 106.1, 106.4); a colour its
        // source chose, or more than one unit a pick, keeps the refusal.
        Prod::Choice(colours, 1) if !once && times == 1 && !colours.contains(&Mana::Chosen) => {
            return Ok(Prod::CountedEach(colours, c));
        }
        _ => return Err(shape("mana counted choice")),
    };
    match v.as_slice() {
        [(m, n)] if *m != Mana::Chosen && *n > 0 => {
            let per = n.checked_mul(times).ok_or_else(|| shape("mana amount"))?;
            Ok(Prod::Counted(*m, per, c))
        }
        [(Mana::Chosen, _)] => Err(shape("mana counted choice")),
        _ => Err(shape("mana repeat amount")),
    }
}

/// A `Repeat` (CR 106.1): its production made `count` times, the choice of a
/// type, if any, made once. Any non-constant expression `filter::number` lowers
/// compiles as a counted production read on resolution (CR 106.4, 605.3b).
fn repeat(r: &Value, times: u8) -> Result<Prod, Refusal> {
    if let Ok(c) = number(field(r, "amount"))
        && !matches!(c, Num::Fixed(_))
    {
        if !matches!(
            r.get("choice").and_then(Value::str),
            Some("Once" | "EachUnit")
        ) {
            return Err(shape("mana repeat choice"));
        }
        return counted(r, c, times);
    }
    let n = count(r)?;
    let once = match r.get("choice").and_then(Value::str) {
        Some("Once") => true,
        Some("EachUnit") => false,
        _ => return Err(shape("mana repeat choice")),
    };
    let times = n.checked_mul(times).ok_or_else(|| shape("mana amount"))?;
    let p = prod(field(r, "production"), times)?;
    // A choice for each unit (CR 106.1): `n` independent choices of 1 mana of
    // any of the five colours (`EachUnit`, 2..=10); any other per-unit choice
    // keeps its refusal.
    if let Prod::Choice(ref colours, total) = p
        && !once
        && n > 1
    {
        if *colours == FIVE && total == n && n <= 10 {
            return Ok(Prod::EachUnit(n));
        }
        return Err(shape("mana each unit"));
    }
    Ok(p)
}

/// The effect a `ManaProduction` `m` that no other arm takes lowers to, or `None` for today's `ManaProduction::` refusal (`add_mana`, before the commander-identity family).
pub fn production(m: &Value) -> Option<Result<Effect, Refusal>> {
    let r = m.get("Repeat")?;
    Some(repeat(r, 1).map(|p| match p {
        Prod::Fixed(v) => Effect::AddMana(v),
        Prod::Choice(colours, amount) => Effect::AddManaChoice {
            colours,
            amount,
            identity: false,
        },
        Prod::EachUnit(n) => Effect::AddManaMore(Box::new(ManaMore {
            mana: vec![(Mana::Any, 1); usize::from(n)],
            spell: Use::Any,
            ability: Use::Any,
            spell_subtype: None,
            ability_subtype: None,
            ability_any_zone: false,
            prohibition: false,
            of_chosen: None,
            spell_prop: None,
        })),
        Prod::Counted(mana, per, count) => Effect::AddManaCounted { mana, per, count },
        Prod::CountedEach(colours, count) => Effect::AddManaCountedEach { colours, count },
    }))
}

/// A `CardType` name as the use it names, when the set has one.
pub(super) fn card_type(name: &str) -> Option<Use> {
    Some(match name {
        "Creature" => Use::Creature,
        "Artifact" => Use::Artifact,
        "Planeswalker" => Use::Planeswalker,
        "Land" => Use::Land,
        _ => return None,
    })
}

/// A filter of spells or sources as a use of the closed set.
fn filter_use(f: &Value) -> Result<Use, Refusal> {
    let out = match kind(f) {
        Some("Any") => Some(Use::Any),
        Some("CardType") => args(f).str().and_then(card_type),
        Some("Not") if kind(args(f)) == Some("CardType") => {
            (args(args(f)).str() == Some("Creature")).then_some(Use::NonCreature)
        }
        // CR 106.6: the set has one union, of exactly these two. Every
        // alternative is matched, so one that cannot be read is not dropped.
        Some("AnyOf") => {
            let is = |x: &Value, t| kind(x) == Some("CardType") && args(x).str() == Some(t);
            let both = matches!(
                args(f).arr(),
                Some([a, b]) if (is(a, "Instant") && is(b, "Sorcery"))
                    || (is(a, "Sorcery") && is(b, "Instant"))
            );
            both.then_some(Use::InstantOrSorcery)
        }
        _ => None,
    };
    out.ok_or_else(|| shape("mana restriction filter"))
}

/// The subtype of a creature spell of one subtype, `AllOf[CardType Creature,
/// Subtype S]` in either order (CR 106.6, 205.3); the creature type its
/// source chose is refused by name, any other `AllOf` is not one.
fn creature_of(f: &Value) -> Result<Option<&str>, Refusal> {
    let Some([a, b]) = (kind(f) == Some("AllOf")).then(|| args(f).arr()).flatten() else {
        return Ok(None);
    };
    let creature = |x: &Value| kind(x) == Some("CardType") && args(x).str() == Some("Creature");
    let other = match (creature(a), creature(b)) {
        (true, false) => b,
        (false, true) => a,
        _ => return Ok(None),
    };
    match kind(other) {
        Some("Subtype") => Ok(args(other).str()),
        Some("Chosen") => Err(shape("mana restriction chosen type")),
        _ => Ok(None),
    }
}

/// The (spell, ability, subtype) uses one restriction clause allows. A lone
/// `Subtype` filter on `CastSpell` is the subtype the units may pay (CR
/// 205.3, 106.6): any spell of it, so `spell` becomes `Use::Any`; a creature
/// spell of one subtype ([`creature_of`]) keeps `Use::Creature` beside it.
fn clause(
    c: &Value,
    spell: &mut Use,
    ability: &mut Use,
    subtype: &mut Option<String>,
    ability_sub: &mut Option<String>,
    any_zone: &mut Option<bool>,
) -> Result<(), Refusal> {
    let Some([(k, a)]) = c.obj() else {
        return Err(shape("mana restriction"));
    };
    // "an ability of an artifact" reads `permanents_only`: true is the
    // battlefield's permanents, false a source in any zone (CR 109.2c, 113.7,
    // 602.2b), which `Use::Any` of an `Any` source is. Clauses that disagree refuse.
    if k.as_str() == "ActivateAbility" {
        let here = matches!(field(a, "permanents_only"), Value::Bool(false));
        let any = kind(field(a, "sources")) == Some("Any");
        if (any && !here) || (!any && any_zone.is_some_and(|z| z != here)) {
            return Err(shape("mana restriction"));
        }
        *any_zone = if any { *any_zone } else { Some(here) };
    }
    let (slot, u) = match k.as_str() {
        "CastSpell" if kind(a) == Some("Subtype") => {
            let Some(name) = args(a).str() else {
                return Err(shape("mana restriction filter"));
            };
            *subtype = Some(super::filter::subtype(name).to_owned());
            (&mut *spell, Use::Any)
        }
        "CastSpell" => match creature_of(a)? {
            Some(name) => {
                *subtype = Some(super::filter::subtype(name).to_owned());
                (&mut *spell, Use::Creature)
            }
            None => (&mut *spell, filter_use(a)?),
        },
        // "activate an ability of an Angel" (CR 205.3, 106.6): the source's
        // subtype, valid only beside the same subtype's spells (`restriction`).
        "ActivateAbility" if kind(field(a, "sources")) == Some("Subtype") => {
            let Some(name) = args(field(a, "sources")).str() else {
                return Err(shape("mana restriction filter"));
            };
            if ability_sub.is_some() {
                return Err(shape("mana restriction"));
            }
            *ability_sub = Some(super::filter::subtype(name).to_owned());
            return Ok(());
        }
        "ActivateAbility" => (&mut *ability, filter_use(field(a, "sources"))?),
        "Persists" => return Err(shape("mana persists")),
        "WhenSpent" | "SpentOn" | "SpentGives" => return Err(shape("mana when spent")),
        "SpendAs" => return Err(shape("spend as")),
        "Purpose" => return Err(shape("mana purpose")),
        "Not" => return Err(shape("mana restriction not")),
        _ => return Err(shape("mana restriction")),
    };
    // Two clauses of one kind are a union the set has no member for.
    if *slot != Use::None {
        return Err(shape("mana restriction"));
    }
    *slot = u;
    Ok(())
}

/// The spells a rider's trigger is made for (CR 106.6, 205.3): a creature spell
/// of one subtype, a creature spell that shares a creature type with a
/// commander of its controller (CR 903.3, 205.3m), or a spell of a mana value
/// or more (CR 202.3). Any other filter is
/// `shape:mana rider filter`.
fn spent_on(f: &Value) -> Result<SpentOn, Refusal> {
    if let Some([a, b]) = (kind(f) == Some("AllOf")).then(|| args(f).arr()).flatten() {
        let creature = |x: &Value| kind(x) == Some("CardType") && args(x).str() == Some("Creature");
        if (creature(a) && shares_commander_type(b)) || (creature(b) && shares_commander_type(a)) {
            return Ok(SpentOn::SharesCommanderType);
        }
    }
    if let Some(n) = mana_value_at_least(f) {
        return Ok(SpentOn::ManaValueAtLeast(n));
    }
    match creature_of(f)? {
        Some(name) => Ok(SpentOn::CreatureSubtype(
            super::filter::subtype(name).to_owned(),
        )),
        None => Err(shape("mana rider filter")),
    }
}

/// The `n` of the spell filter "a spell of mana value n or more" (CR 202.3, 106.6): a
/// `ManaValue` property tested `GreaterOrEqual` against a constant. Any other
/// comparison, property or operand is not it.
fn mana_value_at_least(f: &Value) -> Option<u8> {
    let a = args(f);
    if kind(f) != Some("Property") || a.get("property").and_then(Value::str) != Some("ManaValue") {
        return None;
    }
    let t = field(a, "test");
    let (c, v) = (args(t), field(args(t), "value"));
    let ok = kind(t) == Some("Compare")
        && c.get("comparison").and_then(Value::str) == Some("GreaterOrEqual")
        && kind(v) == Some("Constant");
    ok.then(|| args(v).uint())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
}

/// Whether `e` is an effect a rider's trigger may run: it reads its controller
/// only, never the spell, the mana's source or a target (CR 603.7a).
fn controller_only(e: &Effect) -> bool {
    use gx_ir::library::Library;
    let you = |p: &PlayerSet| matches!(p, PlayerSet::One(PlayerRef::You));
    match e {
        Effect::Draw(p, _) | Effect::GainLife(p, _) | Effect::LoseLife(p, _) => you(p),
        Effect::Library(l) => matches!(
            **l,
            Library::Scry(PlayerRef::You, _) | Library::Surveil(PlayerRef::You, _)
        ),
        _ => false,
    }
}

/// Lowers `AddMana` with a `WhenSpent` rider `w` (CR 106.6, 603.7a): a fixed
/// production whose units make the trigger `body` when spent on a spell `spent_on`
/// names. A rider for abilities or this turn only, a body that reads more than
/// its controller, and any other production are refused by name.
fn when_spent(a: &Value, w: &Value) -> Result<Effect, Refusal> {
    let flag = |k: &str| match w.get(k) {
        Some(Value::Bool(b)) => Ok(*b),
        _ => Err(shape("mana when spent")),
    };
    if flag("abilities")? || flag("this_turn")? {
        return Err(shape("mana when spent"));
    }
    let program = w.get("body").filter(|b| kind(b) == Some("Program"));
    let program = program.ok_or_else(|| shape("mana when spent"))?;
    let body = super::ability::body(Some(args(program)), Vec::new())?;
    if !body.targets.is_empty() || !body.effects.iter().all(controller_only) {
        return Err(shape("mana when spent"));
    }
    let spells = spent_on(field(w, "spells"))?;
    // CR 903.4f: one mana of the commander's identity, which the compile splits by colour.
    let identity = field(a, "mana").str() == Some("CommanderIdentity");
    let mana = if identity {
        vec![(Mana::Any, 1)]
    } else {
        mana_of(field(a, "mana"))?
    };
    if !identity
        && mana
            .iter()
            .any(|(m, _)| matches!(m, Mana::Any | Mana::Chosen))
    {
        return Err(shape("mana rider colour"));
    }
    Ok(Effect::AddManaWhenSpent(Box::new(ManaWhenSpent {
        mana,
        spells,
        body,
        identity,
    })))
}

/// Lowers `AddMana` with a `SpentOn` rider `r` (CR 106.6, 702.10, 611.2a): a fixed
/// production whose units give haste to the creature spell they are spent on, for
/// the turn or with no end; the spell is any creature spell or one of a subtype.
/// Any other change, spell filter or end is refused by name.
fn haste_rider(a: &Value, r: &Value) -> Result<Effect, Refusal> {
    let haste = matches!(
        field(r, "changes").arr(),
        Some([c]) if kind(c) == Some("GrantKeyword") && kind(args(c)) == Some("Haste")
    );
    let until = match field(r, "until").str() {
        Some("EndOfTurn") => RiderUntil::EndOfTurn,
        Some("Indefinite") => RiderUntil::Indefinite,
        _ => return Err(shape("mana when spent")),
    };
    if !haste {
        return Err(shape("mana when spent"));
    }
    let spells = field(r, "spells");
    let spell_subtype = match creature_of(spells)? {
        Some(name) => Some(super::filter::subtype(name).to_owned()),
        None if kind(spells) == Some("CardType") && args(spells).str() == Some("Creature") => None,
        None => return Err(shape("mana rider filter")),
    };
    let mana = mana_of(field(a, "mana"))?;
    Ok(Effect::AddManaRider(Box::new(ManaRider {
        mana,
        spell: Use::Creature,
        spell_subtype,
        keyword: Keyword::Haste,
        until,
    })))
}

/// The effect an `AddMana` operation's arguments `a` with a non-null `restriction` (`ManaUse`, `SpendAs`) lower to, or `None` for today's `shape:add mana` refusal (`add_mana`).
pub fn restriction(a: &Value) -> Option<Result<Effect, Refusal>> {
    // Only the controller's own mana (CR 106.3); else today's refusal.
    if !matches!(
        player_set(field(a, "players")),
        Ok(PlayerSet::One(PlayerRef::You))
    ) {
        return None;
    }
    let r = field(a, "restriction");
    if r.get("Not").is_some() {
        return Some(prohibit::lower(a, r));
    }
    if let Some(e) = chosen::lower(a, r).or_else(|| prop::lower(a, r)) {
        return Some(e);
    }
    if let Some(w) = r.get("WhenSpent") {
        return Some(when_spent(a, w));
    }
    if let Some(x) = r.get("SpentOn") {
        return Some(haste_rider(a, x));
    }
    // A restriction of no kind this family knows keeps today's refusal.
    let known = [
        "CastSpell",
        "ActivateAbility",
        "Either",
        "Persists",
        "WhenSpent",
        "SpentOn",
        "SpentGives",
        "SpendAs",
        "Purpose",
    ];
    if r.obj()
        .and_then(<[_]>::first)
        .is_none_or(|(k, _)| !known.contains(&k.as_str()))
    {
        return None;
    }
    let (mut spell, mut ability) = (Use::None, Use::None);
    let (mut subtype, mut ability_sub, mut any_zone) = (None, None, None);
    let clauses = match r.get("Either").and_then(Value::arr) {
        Some(cs) => cs,
        None => std::slice::from_ref(r),
    };
    let lowered = clauses
        .iter()
        .try_for_each(|c| {
            clause(
                c,
                &mut spell,
                &mut ability,
                &mut subtype,
                &mut ability_sub,
                &mut any_zone,
            )
        })
        .and_then(|()| restricted_units(field(a, "mana")))
        .and_then(|mana| {
            uses_ok(spell, ability, &subtype, &ability_sub)?;
            let x = ManaMore {
                mana,
                spell,
                ability,
                spell_subtype: subtype,
                ability_subtype: ability_sub,
                ability_any_zone: any_zone == Some(true),
                prohibition: false,
                of_chosen: None,
                spell_prop: None,
            };
            Ok(different::wrap(a, x))
        });
    Some(lowered)
}

/// Whether the uses one restricted unit's class carries are a set it can
/// code, else `shape:mana restriction`.
fn uses_ok(
    spell: Use,
    ability: Use,
    subtype: &Option<String>,
    ability_sub: &Option<String>,
) -> Result<(), Refusal> {
    // A subtype class and an ability class are two restrictions: the
    // compiled unit's one class word cannot carry both (CR 106.6a).
    let both = subtype.is_some() && ability != Use::None;
    // An ability of a subtype's sources goes with the spells of that
    // same subtype alone: any spell of it, no other use (CR 106.6).
    let sources = ability_sub.is_some()
        && (ability_sub != subtype || spell != Use::Any || ability != Use::None);
    // Nothing allowed is mana no spell or ability could use.
    let none = spell == Use::None && ability == Use::None;
    if both || sources || none {
        return Err(shape("mana restriction"));
    }
    Ok(())
}

/// The units of a production `m` under a spending restriction: 2 or 3 of any
/// colour for "mana of different colours" (`different::count`, CR 106.1), else
/// [`mana_of`].
fn restricted_units(m: &Value) -> Result<Vec<(Mana, u8)>, Refusal> {
    match different::count(m) {
        Some(n) => n.map(|n| vec![(Mana::Any, 1); usize::from(n)]),
        None => mana_of(m),
    }
}

/// "An amount of {C} equal to" a counted number: one unit for each (CR 106.4). `None` for a
/// constant, and for what no counted production adds.
fn counted_amount(am: &Value) -> Option<Effect> {
    let count = number(field(am, "amount"))
        .ok()
        .filter(|n| !matches!(n, Num::Fixed(_)))?;
    let mana = super::ability::mana(am.get("color").and_then(Value::str))?;
    Some(Effect::AddManaCounted {
        mana,
        per: 1,
        count,
    })
}

/// "That player adds {G}": the same production for `who`, who also chooses its type (CR 106.4). Only mana
/// whose types and restriction say nothing about the ability's controller.
fn for_player(a: &Value, who: PlayerRef) -> Result<Effect, Refusal> {
    let made = made(a)?;
    let plain = |e: &Effect| match e {
        Effect::AddMana(v) => v.iter().all(|(m, _)| *m != Mana::Chosen),
        Effect::AddManaChoice { identity, .. } => !identity,
        Effect::AddManaCounted { mana, .. } => !matches!(mana, Mana::Any | Mana::Chosen),
        _ => false,
    };
    let ok = match &made {
        Effect::AddManaPersists(inner, _) => plain(inner),
        other => plain(other),
    };
    if !ok {
        return Err(shape("add mana"));
    }
    Ok(Effect::AddManaFor(who, Box::new(made)))
}

/// Lower an `AddMana` operation's arguments (`super::ability::effect`).
pub(super) fn add_mana(a: &Value) -> Result<Effect, Refusal> {
    match player_set(field(a, "players"))? {
        PlayerSet::One(PlayerRef::You) => made(a),
        PlayerSet::One(who) => for_player(a, who),
        _ => Err(shape("add mana")),
    }
}

/// What an `AddMana` of the arguments `a` adds, whoever gets it.
fn made(a: &Value) -> Result<Effect, Refusal> {
    if let Some(r) = persist::lower(a) {
        return r;
    }
    if !null(a.get("restriction")) {
        // A restriction on spending the mana: the mana family, else today's
        // refusal.
        return restriction(a).unwrap_or_else(|| Err(shape("add mana")));
    }
    let m = field(a, "mana");
    let list = if let Some(am) = m.get("Amount") {
        if let Some(e) = counted_amount(am) {
            return Ok(e);
        }
        vec![amount(m)?]
    } else if let Some(xs) = m.get("All").and_then(Value::arr) {
        xs.iter().map(amount).collect::<Result<_, _>>()?
    } else if let Some(xs) = m.get("ChooseOne").and_then(Value::arr) {
        // CR 106.1, 106.4: one type among several, each the same amount; else
        // a choice among bundles of fixed mana.
        return match choose_one(xs, 1) {
            Ok((colours, amount)) => Ok(Effect::AddManaChoice {
                colours,
                amount,
                identity: false,
            }),
            Err(e) => bundles(xs).ok_or(e),
        };
    } else {
        if let Some(r) = production(m)
            .or_else(|| different::colours(m))
            .or_else(|| could::could_produce(m))
            .or_else(|| super::cmdr::mana(m))
        {
            return r;
        }
        return Err(format!(
            "ManaProduction::{}",
            m.obj()
                .and_then(|o| o.first())
                .map_or("?", |(k, _)| k.as_str())
        ));
    };
    Ok(Effect::AddMana(list))
}

/// The units a restricted production adds. A choice of one of the five
/// colours is `Mana::Any`, which the compile splits into one ability per
/// colour (CR 106.1, 605.1a); any other choice is refused. A colour is
/// refused; a fixed colour lowers with any restriction (CR 106.6): it is a
/// printed symbol its card's colour identity reads (CR 903.4), which
/// `gx-compile` `layout::produced` reads from `AddManaMore`; "any colour"
/// prints none. The colour its source chose is refused.
pub(super) fn mana_of(m: &Value) -> Result<Vec<(Mana, u8)>, Refusal> {
    match prod(m, 1)? {
        Prod::Choice(colours, n) if colours == FIVE => Ok(vec![(Mana::Any, n)]),
        Prod::Choice(..) => Err(shape("mana restricted choice")),
        Prod::EachUnit(n) => Ok(vec![(Mana::Any, 1); usize::from(n)]),
        Prod::Counted(..) | Prod::CountedEach(..) => Err(shape("mana counted restriction")),
        Prod::Fixed(v) if v.iter().any(|(c, _)| *c == Mana::Chosen) => {
            Err(shape("mana restricted colour"))
        }
        Prod::Fixed(v) => Ok(v),
    }
}
