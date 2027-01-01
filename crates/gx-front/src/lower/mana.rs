//! `gx-front::lower::mana`: the mana lowering family: mana productions beyond the fixed ones, and restrictions on spending mana (CR 106.1, 106.6, 106.6a).
//!
//! [`production`] lowers a repeated production ("add three mana of any one
//! colour", "add two mana in any combination of colours") when its count is
//! a constant: one type, or one choice of type made once for all the units
//! (`Once`), is the existing `AddMana` or `AddManaChoice` with the product
//! as its amount (CR 106.1, 106.4). A choice made for each unit
//! (`EachUnit`) is the choice among the bundles its units make where those are few, else refused
//! `shape:mana each unit`;
//! a count of objects is `AddManaCounted` (read on resolution, CR 106.4; one choice of the five colours
//! for the whole count is its `Mana::Any`; a pick for each unit of a count is `AddManaCountedEach`,
//! one loop in a routine that keeps its registers, so the compile refuses it in a mana ability); any other non-`Fixed` `filter::number` expression lowers the same way and unsupported shapes are refused at compile time.
//!
//! "Two mana of different colours" (`DifferentColors`) is `Effect::AddManaDifferent`
//! for two or three, one pick among the sets of that many colours; four or five
//! is a choice among the sets (`Effect::ChooseAmong`, CR 106.1). Two or three
//! with a spending restriction [`restriction`] lowers is `Effect::AddManaDifferentMore`.
//!
//! [`restriction`] lowers a production of mana with a restriction on how it is
//! spent (CR 106.6, 106.6a) to `AddManaMore`: the units and one
//! `gx_ir::mana::Only` ([`only`]), which the compile codes or refuses. One mana
//! of any colour is `Mana::Any`, split there into one ability per colour (CR
//! 106.1, 605.1a). Riders on spending (`shape:mana when spent`), mana that
//! lasts past its step (`shape:mana persists`) and a choice of other than the
//! five colours are each refused by their own name; the colour its source chose
//! is one member of a choice beside fixed types (CR 607.2: "add {B} or one mana
//! of the chosen colour"), once.
//!
//! [`could::could_produce`] lowers "one mana of any colour (or type) that a permanent could produce"
//! (CR 106.7) to a choice of types whose activated ability is gated by `ActCond::CouldProduce` of
//! the permanents read; only an activated ability of one such mana body lowers ([`could::CouldGuard`]).
//!
//! [`among::colours`] lowers "one mana of any colour among" some objects the same way (`ActCond::ColourAmong`),
//! and "for each colour among" them to `Effect::AddManaEachColour`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{number, player_set};
use super::tokens::SYNTHETIC_BINDING;
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use commander::{command_casts, shares_commander_type};
use gx_ir::effect::{Body, Counter, Effect, Mana};
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_ir::mana::{Gives, ManaMore, Mark, RiderUntil, SpentOn};
use gx_ir::players::Seats;
use gx_ir::value::Value as Num;

pub(super) mod among;
mod commander;
mod could;
mod different;
mod only;
mod persist;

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
    /// The bundles a choice for each unit among a few types makes ([`each_unit`], CR 106.1).
    Bundles(Vec<Vec<(Mana, u8)>>),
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

/// The most bundles that a choice for each unit is split into: a face has no more abilities.
const BUNDLES: usize = 8;

/// "`n` mana in any combination of" `types` (CR 106.1): the bundles of `n` units, the first types first, each an arm
/// of the choice; `None` for more than [`BUNDLES`].
fn each_unit(types: &[Mana], n: u8) -> Option<Prod> {
    let mut arms: Vec<Vec<(Mana, u8)>> = vec![Vec::new()];
    for (i, &m) in types.iter().enumerate() {
        let last = i + 1 == types.len();
        let mut next = Vec::new();
        for arm in arms {
            let left = n - arm.iter().map(|a| a.1).sum::<u8>();
            let least = if last { left } else { 0 };
            for k in (least..=left).rev() {
                let mut one = arm.clone();
                one.extend((k > 0).then_some((m, k)));
                next.push(one);
            }
        }
        arms = next;
        if arms.len() > BUNDLES {
            return None;
        }
    }
    Some(Prod::Bundles(arms))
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
        // Each unit one of a few types: a choice among the bundles those make.
        return each_unit(colours, n)
            .filter(|_| total == n && !colours.contains(&Mana::Chosen))
            .ok_or_else(|| shape("mana each unit"));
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
        Prod::Bundles(arms) => {
            Effect::ChooseAmong(arms.into_iter().map(|a| vec![Effect::AddMana(a)]).collect())
        }
        Prod::EachUnit(n) => Effect::AddManaMore(Box::new(ManaMore {
            mana: vec![(Mana::Any, 1); usize::from(n)],
            only: None,
        })),
        Prod::Counted(mana, per, count) => Effect::AddManaCounted { mana, per, count },
        Prod::CountedEach(colours, count) => Effect::AddManaCountedEach { colours, count },
    }))
}

/// The spells `f` that marked mana does something to (CR 106.6).
fn spent_on(f: &Value) -> Result<SpentOn, Refusal> {
    if let Some([a, b]) = (kind(f) == Some("AllOf")).then(|| args(f).arr()).flatten() {
        let creature = |x: &Value| kind(x) == Some("CardType") && args(x).str() == Some("Creature");
        if (creature(a) && shares_commander_type(b)) || (creature(b) && shares_commander_type(a)) {
            return Ok(SpentOn::SharesCommanderType);
        }
    }
    super::filter::filter(f).map(SpentOn::Passes)
}

/// Whether `e` is an effect the trigger of marked mana may have: it reads its controller, or copies the spell the mana
/// was spent on, and never the mana's source or a target (CR 603.7a, 707.10).
fn of_the_spell(e: &Effect) -> bool {
    use gx_ir::library::Library;
    let you = |p: &PlayerSet| matches!(p, PlayerSet::One(PlayerRef::You));
    match e {
        Effect::Draw(p, _) | Effect::GainLife(p, _) | Effect::LoseLife(p, _) => you(p),
        Effect::Library(l) => matches!(
            **l,
            Library::Scry(PlayerRef::You, _) | Library::Surveil(PlayerRef::You, _)
        ),
        Effect::CopySpell(c) => c.spell == ObjRef::EventSubject,
        Effect::SpellEntersWith(ObjRef::EventSubject, _, _) => true,
        Effect::Continuous(c) => {
            c.on == gx_ir::effect::Recipient::Objects(gx_ir::filter::ObjSet::One(
                ObjRef::EventSubject,
            ))
        }
        _ => false,
    }
}

/// Lowers `AddMana` whose restriction marks the mana (CR 106.6): the production as it is without it, and what a unit
/// does to a spell it is spent on. `None` for any other restriction.
fn marked(a: &Value, r: &Value) -> Option<Result<Effect, Refusal>> {
    let mark = if let Some(w) = r.get("WhenSpent") {
        trigger(w).map(|body| (w, Gives::Trigger(Box::new(body))))
    } else if let Some(x) = r.get("SpentOn") {
        haste(x).map(|until| (x, Gives::Haste(until)))
    } else {
        let x = r.get("SpentGives")?;
        given(x).map(|gives| (x, gives))
    };
    let whole = |(x, gives)| {
        let mark = Mark {
            spells: spent_on(field(x, "spells"))?,
            gives,
        };
        let plain = persist::unrestricted(a).ok_or_else(|| shape("mana when spent"))?;
        Ok(Effect::AddManaMarked(
            Box::new(made(&plain)?),
            Box::new(mark),
        ))
    };
    Some(mark.and_then(whole))
}

/// The trigger of the `WhenSpent` mark `w` (CR 603.7a). One for abilities, or for this turn alone, is refused by name.
fn trigger(w: &Value) -> Result<Body, Refusal> {
    let no = |k: &str| matches!(w.get(k), Some(Value::Bool(false)));
    let program = w.get("body").filter(|b| kind(b) == Some("Program"));
    let program = program.filter(|_| no("abilities") && no("this_turn"));
    let program = program.ok_or_else(|| shape("mana when spent"))?;
    let prog_val = args(program);
    let body = if let Some(ins) = prog_val.get("instructions").and_then(Value::arr)
        && let Some(expanded) = super::effect_on::split_effects(ins)
    {
        let copy = Value::Obj(vec![("instructions".into(), Value::Arr(expanded))]);
        let since = crate::fields::mark();
        let b = super::ability::body(Some(&copy), Vec::new())?;
        crate::fields::read_rewritten(since, prog_val, &copy);
        b
    } else {
        super::ability::body(Some(prog_val), Vec::new())?
    };
    if !body.targets.is_empty() || !body.effects.iter().all(of_the_spell) {
        return Err(shape("mana when spent"));
    }
    Ok(body)
}

/// How long the haste of the `SpentOn` mark `x` lasts (CR 702.10, 611.2a); any other change is refused by name.
fn haste(x: &Value) -> Result<RiderUntil, Refusal> {
    let haste = matches!(
        field(x, "changes").arr(),
        Some([c]) if kind(c) == Some("GrantKeyword") && kind(args(c)) == Some("Haste")
    );
    match field(x, "until").str().filter(|_| haste) {
        Some("EndOfTurn") => Ok(RiderUntil::EndOfTurn),
        Some("Indefinite") => Ok(RiderUntil::Indefinite),
        _ => Err(shape("mana when spent")),
    }
}

/// What the `SpentGives` mark `x` gives the spell: a +1/+1 counter to enter with, one for each time it was cast from
/// the command zone, or that it can't be countered (CR 614.1c, 903.8, 101.2).
fn given(x: &Value) -> Result<Gives, Refusal> {
    let bad = || shape("mana when spent");
    let t = match field(x, "effects").arr() {
        Some([t]) if kind(t) == Some("Term") => args(t),
        _ => return Err(bad()),
    };
    let form = (field(t, "family").str(), field(t, "form").str());
    let of = field(t, "operands").arr();
    let plus = |c: &Value| super::enter::counter(c).is_ok_and(|c| c == Counter::PlusOne);
    match (form, of) {
        ((Some("SpellEffect"), Some("CantBeCountered")), Some([])) => Ok(Gives::CantBeCountered),
        ((Some("EnterFlag"), Some("EntersWithACounter")), Some([c])) if plus(c) => {
            Ok(Gives::Counter)
        }
        ((Some("EnterFlag"), Some("EntersWithNumberCounters")), Some([n, c]))
            if plus(c) && command_casts(n) =>
        {
            Ok(Gives::CounterPerCommandCast)
        }
        _ => Err(bad()),
    }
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
    if let Some(x) = marked(a, r) {
        return Some(x);
    }
    Some(only::read(r)?.and_then(|only| {
        if let Some(e) = only::wrapped(a, &only) {
            return e;
        }
        let x = ManaMore {
            mana: restricted_units(field(a, "mana"))?,
            only: Some(only),
        };
        Ok(different::wrap(a, x))
    }))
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
        Effect::AddManaOfTap => true,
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
        // CR 106.4: each player gets the mana, in their own pool.
        PlayerSet::All => {
            let each = for_player(a, PlayerRef::Bound(SYNTHETIC_BINDING))?;
            let one = super::tokens::by_makers(Some(Seats::All), vec![each]);
            one.into_iter().next().ok_or_else(|| shape("add mana"))
        }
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
    // CR 106.12a: "one mana of any type that land produced".
    if m.str() == Some("SameTypeAsProduced") {
        return Ok(Effect::AddManaOfTap);
    }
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
            .or_else(|| among::colours(m))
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
/// colour (CR 106.1, 605.1a); a fixed colour is a printed symbol its card's
/// colour identity reads (CR 903.4) and "any colour" prints none. Any other
/// choice and a count are no list of units ([`only::wrapped`]).
pub(super) fn mana_of(m: &Value) -> Result<Vec<(Mana, u8)>, Refusal> {
    match prod(m, 1)? {
        Prod::Choice(colours, n) if colours == FIVE => Ok(vec![(Mana::Any, n)]),
        Prod::Choice(..) | Prod::Bundles(_) => Err(shape("mana restricted choice")),
        Prod::EachUnit(n) => Ok(vec![(Mana::Any, 1); usize::from(n)]),
        Prod::Counted(..) | Prod::CountedEach(..) => Err(shape("mana counted restriction")),
        Prod::Fixed(v) => Ok(v),
    }
}
