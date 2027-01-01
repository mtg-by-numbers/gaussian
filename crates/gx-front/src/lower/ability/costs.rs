//! `gx-front::lower::ability::costs`: mana symbols, mana costs and cost parts,
//! lowered to `gx-ir::cost`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{field, tapcost};
use crate::json::Value;
use crate::lower::filter::{filter, number, set, subtype};
use crate::lower::lanes::paid_cast::ANY_NUMBER;
use crate::lower::{Refusal, args, empty, kind, shape};
use gx_ir::cost::{Cost, CostPart, FlexPip, ManaCost, Many};
use gx_ir::effect::{Destination, Mana};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerSet, Relation, Zone};

/// A mana type name, colourless included.
pub fn mana(n: Option<&str>) -> Option<Mana> {
    Some(match n? {
        "White" => Mana::W,
        "Blue" => Mana::U,
        "Black" => Mana::B,
        "Red" => Mana::R,
        "Green" => Mana::G,
        "Colorless" => Mana::C,
        _ => return None,
    })
}

/// A list of mana symbols (a mana cost or a cost's mana part, CR 107.4).
pub fn mana_cost(syms: &Value) -> Result<ManaCost, Refusal> {
    let colour = |s: Option<&str>| -> Option<Colour> {
        Some(match s? {
            "White" => Colour::W,
            "Blue" => Colour::U,
            "Black" => Colour::B,
            "Red" => Colour::R,
            "Green" => Colour::G,
            _ => return None,
        })
    };
    let mut k = ManaCost::default();
    for sym in syms.arr().unwrap_or(&[]) {
        if let Some(n) = sym.get("Generic").and_then(Value::int) {
            k.generic = k.generic.saturating_add(u8::try_from(n).unwrap_or(u8::MAX));
        } else if let Some(c) = mana(sym.get("Color").and_then(Value::str)) {
            let i = c as usize;
            if let Some(p) = k.pips.get_mut(i) {
                *p = p.saturating_add(1);
            }
        } else if sym.str() == Some("X") {
            k.x = k.x.saturating_add(1);
        } else if sym.str() == Some("Snow") {
            k.snow = k.snow.saturating_add(1);
        } else if let Some([a, b]) = sym.get("Hybrid").and_then(Value::arr)
            && let (Some(a), Some(b)) = (colour(a.str()), colour(b.str()))
        {
            if !k.flex.push(FlexPip::Hybrid(a, b)) {
                return Err(shape("flex pips"));
            }
        } else if let Some(c) = sym
            .get("MonocoloredHybrid")
            .and_then(Value::str)
            .and_then(|s| colour(Some(s)))
        {
            if !k.flex.push(FlexPip::TwoGeneric(c)) {
                return Err(shape("flex pips"));
            }
        } else if let Some(arr) = sym.get("Phyrexian").and_then(Value::arr) {
            let pip = match arr {
                [c] => colour(c.str()).map(FlexPip::Phyrexian),
                [a, b] => colour(a.str())
                    .zip(colour(b.str()))
                    .map(|(a, b)| FlexPip::HybridPhyrexian(a, b)),
                _ => None,
            };
            let Some(pip) = pip else {
                return Err("ManaSymbol::Phyrexian".into());
            };
            if !k.flex.push(pip) {
                return Err(shape("flex pips"));
            }
        } else {
            let name = match sym {
                Value::Str(s) => s.clone(),
                Value::Obj(m) => m.first().map(|(k, _)| k.clone()).unwrap_or_default(),
                _ => String::new(),
            };
            return Err(format!("ManaSymbol::{name}"));
        }
    }
    Ok(k)
}

pub(in crate::lower) fn count_one(c: &Value) -> Result<u8, Refusal> {
    let n = c.get("Exactly").and_then(|e| {
        (kind(e) == Some("Constant"))
            .then(|| args(e).int())
            .flatten()
    });
    match n.and_then(|n| u8::try_from(n).ok()) {
        Some(n) => Ok(n),
        None if c.is_null() => Ok(1),
        None => Err(shape("cost count")),
    }
}

fn source_only(sel: &[Value]) -> bool {
    matches!(sel, [s] if kind(field(s, "objects")) == Some("One")
        && kind(args(field(s, "objects"))) == Some("Source"))
}

/// `part` any number of times, `least` at the least: the number is announced as an X is (CR 601.2b), and is read as one only
/// on a card with no X and no second such number.
pub(in crate::lower) fn own_number(least: u8, part: CostPart) -> Result<CostPart, Refusal> {
    if !crate::lower::lanes::paid_cast::one_number() {
        return Err("engine:announced cost count".into());
    }
    Ok(CostPart::Announced {
        many: Many::Least(least),
        part: Box::new(part),
    })
}

/// A `Sacrifice` cost part: of the announced X (CR 107.3a), of every permanent
/// of a set when no number is written over one ("sacrifice all lands you
/// control", CR 602.2b), else of a count.
fn sacrifice_part(a: &Value) -> Result<CostPart, Refusal> {
    let (objects, choose) = (field(a, "objects"), field(a, "choose"));
    let set = set(objects)?;
    Ok(
        if choose.get("Exactly").and_then(kind) == Some("AnnouncedX") {
            CostPart::times_x(CostPart::Sacrifice { set, count: 1 })
        } else if choose.str() == Some(ANY_NUMBER) {
            own_number(0, CostPart::Sacrifice { set, count: 1 })?
        } else if let Some(n) = choose.get("AtLeast") {
            let least = crate::lower::constant(n).and_then(|n| u8::try_from(n).ok());
            let least = least.ok_or_else(|| shape("cost count"))?;
            own_number(least, CostPart::Sacrifice { set, count: 1 })?
        } else if choose.is_null() && kind(objects) == Some("Zone") {
            CostPart::SacrificeAll { set }
        } else {
            CostPart::Sacrifice {
                set,
                count: count_one(choose)?,
            }
        },
    )
}

/// Whether `a` is the `PlayerAction` cost part "reveal your hand" (CR 118.3,
/// 118.9, 601.2b, 701.16a): the ability controller performs a single `Reveal`
/// effect on every card in their hand.
pub(in crate::lower) fn is_reveal_hand_action(a: &Value) -> bool {
    let you = |v: &Value| kind(v) == Some("AbilityController");
    if !you(field(a, "player")) {
        return false;
    }
    let Some([ins]) = field(field(a, "body"), "instructions").arr() else {
        return false;
    };
    if kind(ins) != Some("Effect") {
        return false;
    }
    let _ = args(ins).get("result");
    let op = field(args(ins), "operation");
    if kind(op) != Some("Reveal") {
        return false;
    }
    let objs = field(args(op), "objects");
    if kind(objs) != Some("Zone") {
        return false;
    }
    let z = args(objs);
    if kind(z) != Some("Card") || kind(field(z, "filter")) != Some("Any") {
        return false;
    }
    let Some(pl) = field(z, "scope").get("Players") else {
        return false;
    };
    let one = field(pl, "players");
    field(pl, "zone").str() == Some("Hand") && kind(one) == Some("One") && you(args(one))
}

/// Whether `a` is the `PlayerAction` cost part "forage" (CR 701.61a): the
/// ability controller does the one `Keyword(Forage)` action, nothing else.
fn is_forage_action(a: &Value) -> bool {
    let you = |v: &Value| kind(v) == Some("AbilityController");
    let Some([ins]) = field(field(a, "body"), "instructions").arr() else {
        return false;
    };
    let op = field(args(ins), "operation");
    let who = field(args(op), "actor");
    you(field(a, "player"))
        && kind(ins) == Some("Effect")
        && kind(op) == Some("Keyword")
        && field(args(op), "action").str() == Some("Forage")
        && kind(who) == Some("One")
        && you(args(who))
}

/// Whether `a` is the `PlayerAction` cost part "put a card from your hand on
/// top of your library" (CR 118.3, 400.3, 602.2b): the ability controller
/// chooses one card from their own hand and moves it to the top of its owner's
/// library, plain.
fn is_put_hand_top_action(a: &Value) -> bool {
    let you = |v: &Value| kind(v) == Some("AbilityController");
    let one_you = |v: &Value| kind(v) == Some("One") && you(args(v));
    if !you(field(a, "player")) {
        return false;
    }
    let Some([pick, put]) = field(field(a, "body"), "instructions").arr() else {
        return false;
    };
    if kind(pick) != Some("Effect") || kind(put) != Some("Effect") {
        return false;
    }
    let (p, m) = (
        field(args(pick), "operation"),
        field(args(put), "operation"),
    );
    let (pa, ma) = (args(p), args(m));
    let res = field(args(pick), "result");
    let _ = args(put).get("result");
    let one = |c: &Value| {
        c.get("AsManyAsCan")
            .or_else(|| c.get("Exactly"))
            .is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1))
    };
    let objs = field(pa, "objects");
    let z = args(objs);
    let own_hand = kind(objs) == Some("Zone")
        && kind(z) == Some("Card")
        && kind(field(z, "filter")) == Some("Any")
        && field(z, "scope").get("Players").is_some_and(|pl| {
            field(pl, "zone").str() == Some("Hand") && one_you(field(pl, "players"))
        });
    let Some(lib) = field(ma, "destination").get("Library") else {
        return false;
    };
    let arr = field(lib, "arrival");
    let plain = crate::lower::empty(arr.get("counters")) && crate::lower::empty(arr.get("states"));
    let top = field(lib, "position").str() == Some("Top")
        && field(lib, "order").str() == Some("DestinationDefault")
        && plain;
    kind(p) == Some("ChooseObjects")
        && you(field(pa, "player"))
        && crate::lower::empty(pa.get("constraints"))
        && one(field(pa, "count"))
        && own_hand
        && matches!(res, Value::Int(n) if *n != i64::from(u32::MAX))
        && kind(m) == Some("Move")
        && kind(field(ma, "objects")) == Some("Selected")
        && args(field(ma, "objects")) == res
        && crate::lower::empty(ma.get("qualifiers"))
        && top
}

/// "Reveal this card from your hand", forecast's cost (CR 702.57b): the behold of the source
/// itself, which reveals a card of the payer's hand and moves nothing. Nothing keeps it revealed
/// after the cost is paid.
fn reveals_itself(a: &Value) -> bool {
    let one = field(a, "count")
        .get("Exactly")
        .is_some_and(|e| kind(e) == Some("Constant") && args(e).int() == Some(1));
    let f = field(a, "filter");
    one && kind(f) == Some("SameObject")
        && kind(args(f)) == Some("Source")
        && matches!(a.get("random"), Some(Value::Bool(false)))
}

/// "Reveal so many cards, or any number of cards, of a kind from your hand" (CR 118.3, 701.20a).
pub(in crate::lower) fn reveal(a: &Value) -> Result<CostPart, Refusal> {
    let count = match field(a, "count") {
        c if c.str() == Some("AnyNumber") => None,
        c => {
            let n = c.get("Exactly").and_then(crate::lower::constant);
            let n = n.and_then(|n| u8::try_from(n).ok()).filter(|&n| n >= 1);
            Some(n.ok_or_else(|| "CostPart::Reveal".to_owned())?)
        }
    };
    if matches!(a.get("random"), Some(Value::Bool(true))) {
        return Err("CostPart::Reveal".to_owned());
    }
    Ok(CostPart::RevealCards {
        count,
        filter: filter(field(a, "filter"))?,
    })
}

/// What a cost shows: its source, or one card of a kind from a hand (CR 701.20a).
fn revealed(a: &Value) -> Result<CostPart, Refusal> {
    if reveals_itself(a) {
        return Ok(CostPart::Behold(Filter::SameObject(ObjRef::Source), 1));
    }
    match reveal(a)? {
        // CR 107.3a, 601.2b: how many are shown is the X of the text ([`one_x`]).
        CostPart::RevealCards {
            count: None,
            filter,
        } => Ok(CostPart::times_x(CostPart::RevealCards {
            count: Some(1),
            filter,
        })),
        one => Ok(one),
    }
}

pub(in crate::lower) fn cost_part(p: &Value) -> Result<CostPart, Refusal> {
    if p.str() == Some("TapSymbol") {
        return Ok(CostPart::Tap);
    }
    // CR 118.3, 701.9a: "discard your hand" as a cost; no choice, no count.
    if p.str() == Some("DiscardHand") {
        return Ok(CostPart::DiscardHand);
    }
    let Some([(k, a)]) = p.obj() else {
        return Err(format!("CostPart::{}", p.str().unwrap_or("?")));
    };
    crate::fields::read(a);
    // A cost that taps other permanents (CR 602.2b, 702.122a) is the tap
    // cost module's, before "untap this" and the by-kind refusal.
    if let Some(r) = tapcost::part(k, a) {
        return r;
    }
    if let Some(r) = crate::lower::counter::cost_part(k, a) {
        return r;
    }
    Ok(match k.as_str() {
        "Mana" => CostPart::Mana(mana_cost(a)?),
        // CR 107.6, 302.6: `{Q}` untaps the source, and as a symbol it holds a
        // creature's ability to the summoning-sickness rule, as the engine's
        // untap leg does; "untap this" in words has no such limit (#6229).
        "ChangeTapState"
            if matches!(a.get("tapped"), Some(Value::Bool(false)))
                && source_only(field(a, "selections").arr().unwrap_or(&[])) =>
        {
            if !matches!(a.get("symbol"), Some(Value::Bool(true))) {
                return Err(shape("untap cost"));
            }
            CostPart::Untap
        }
        // CR 107.3a, 602.2b: "sacrifice X permanents" takes the announced X.
        // CR 701.43a: "exert this creature", the source alone.
        "Exert" if kind(a) == Some("Source") => CostPart::Exert,
        // CR 701.3d: "unattach" an Equipment, which stays where it is.
        "Unattach" => CostPart::Unattach(crate::lower::filter::obj_ref(a)?),
        "Reveal" => revealed(a)?,
        "Sacrifice" => sacrifice_part(a)?,
        "Discard" => CostPart::Discard {
            count: match number(field(a, "count"))? {
                gx_ir::value::Value::Fixed(n) => u8::try_from(n).map_err(|_| shape("discard"))?,
                _ => return Err(shape("discard count")),
            },
            filter: filter(field(a, "filter"))?,
            random: matches!(a.get("random"), Some(Value::Bool(true))),
        },
        "Life" => CostPart::PayLife(number(a)?),
        // CR 107.14: `{E}` symbols, a fixed count of one to 255.
        "Energy" => match number(a)? {
            gx_ir::value::Value::Fixed(n) if (1..=255).contains(&n) => CostPart::PayEnergy(n as u8),
            gx_ir::value::Value::Fixed(_) => return Err(shape("energy cost amount")),
            gx_ir::value::Value::X => CostPart::times_x(CostPart::PayEnergy(1)),
            v => CostPart::PayEnergyValue(v),
        },
        // CR 701.59a, 701.61a, 701.68a: evidence, forage and blight as parts of a cost.
        "Keyword" => crate::lower::keyword_act::cost_part(a)?,
        // CR 118.3, 118.9, 601.2b, 701.16a: "reveal your hand" as a cost.
        "PlayerAction" if is_reveal_hand_action(a) => CostPart::RevealHand,
        // CR 701.61a: "you may forage" is a payment whose one action is the keyword.
        "PlayerAction" if is_forage_action(a) => crate::lower::keyword_act::forage_cost(),
        // CR 118.3, 400.3, 602.2b: "put a card from your hand on top of your library" as a cost.
        "PlayerAction" if is_put_hand_top_action(a) => CostPart::Move {
            set: gx_ir::filter::ObjSet::Zone {
                zone: gx_ir::filter::Zone::Hand,
                players: Some(gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You)),
                filter: gx_ir::filter::Filter::Any,
            },
            count: 1,
            to: gx_ir::effect::Destination::LibraryTop,
        },
        // CR 118.6, 202.1, 602.1a: "pay this object's mana cost"; another
        // object's mana cost keeps the by-kind refusal.
        "ManaCostOf" if kind(a) == Some("Source") => {
            CostPart::ManaCostOf(gx_ir::filter::ObjRef::Source)
        }
        "RemoveCounters" => return Err("CostPart::RemoveCounters".into()),
        "Move" => moved(a)?,
        "Behold" => behold(a)?,
        "BeholdAndExile" => behold_and_exile(a)?,
        // CR 701.67a: an untapped artifact or creature for each generic mana.
        "Waterbend" => CostPart::Helped {
            mana: mana_cost(a)?,
            by: Filter::AllOf(vec![
                Filter::AnyOf(vec![
                    Filter::Type(CardType::Artifact),
                    Filter::Type(CardType::Creature),
                ]),
                Filter::Controller(Relation::You),
            ]),
        },
        // CR 107.1c: "pay any amount of {R}", the symbols paid once per unit.
        "ManaAnyNumberOfTimes" => CostPart::ManaAnyNumberOfTimes(mana_cost(a)?),
        "Choice" => one_of(a)?,
        "Loyalty" => loyalty(a)?,
        other => return Err(format!("CostPart::{other}")),
    })
}

/// The options of a `Choice`, each a `Cost`; fewer than two refuse.
fn one_of(a: &Value) -> Result<CostPart, Refusal> {
    let opts = a
        .arr()
        .filter(|o| o.len() >= 2)
        .ok_or_else(|| shape("cost choice"))?;
    let opts = opts.iter().map(cost).collect::<Result<Vec<Cost>, _>>()?;
    Ok(CostPart::OneOf(opts))
}

/// The loyalty cost amount `a`: a constant `+N`, `0` or `-N`, or `-X`.
fn loyalty(a: &Value) -> Result<CostPart, Refusal> {
    match kind(a) {
        Some("Constant") => args(a)
            .int()
            .and_then(|n| i8::try_from(n).ok())
            .map(CostPart::Loyalty)
            .ok_or_else(|| shape("loyalty cost")),
        Some("Multiply") => match args(a).arr() {
            Some([l, r])
                if kind(l) == Some("Constant")
                    && args(l).int() == Some(-1)
                    && kind(r) == Some("AnnouncedX") =>
            {
                Ok(CostPart::LoyaltyX)
            }
            _ => Err(shape("loyalty cost")),
        },
        _ => Err(shape("loyalty cost")),
    }
}

/// A `Move` as a cost part (CR 118.3, 602.2b): a move of the objects of one set to their owners'
/// hands (CR 400.3) or to exile (CR 406.2), the payer choosing which. Any other destination, an
/// arrival that carries counters or states, a number that is not a constant and a second
/// selection are refused.
fn moved(a: &Value) -> Result<CostPart, Refusal> {
    let [sel] = field(a, "selections").arr().unwrap_or(&[]) else {
        return Err(shape("cost move selections"));
    };
    selection(a, sel)
}

/// The parts of `Move` cost `p` that takes the source and a second set at once ("exile this and two others", CR
/// 118.3): one for each. `None` for any other part. What reads the objects of a cost counts its parts as
/// they are written, so nothing may follow it (`last`).
fn moved_together(p: &Value, last: bool) -> Option<Result<Vec<CostPart>, Refusal>> {
    let a = p.get("Move")?;
    let [own, more] = field(a, "selections").arr()? else {
        return None;
    };
    let source = source_only(field(a, "selections").arr().and_then(|s| s.get(..1))?);
    if !(last && source) {
        return None;
    }
    crate::fields::read(a);
    Some(selection(a, own).and_then(|own| Ok(vec![own, selection(a, more)?])))
}

/// The selection `sel` of the `Move` cost `a`.
fn selection(a: &Value, sel: &Value) -> Result<CostPart, Refusal> {
    let (objects, choose) = (field(sel, "objects"), field(sel, "choose"));
    // CR 118.3: with no number chosen the cost moves every object of the set: all of one player's
    // graveyard is read, and a set that is one object.
    if choose.is_null() && !one_object(objects) {
        let set = set(objects)?;
        let to = moved_to(field(a, "destination"))?;
        return match &set {
            ObjSet::Zone {
                zone: Zone::Graveyard,
                players: Some(PlayerSet::One(_)),
                ..
            } => Ok(CostPart::MoveAll { set, to }),
            _ => Err(shape("cost move all")),
        };
    }
    let any = choose.str() == Some(ANY_NUMBER);
    let to = moved_to(field(a, "destination"))?;
    // The bottom of a library is where the source alone goes: other cards are picked, and put in an order.
    if to == Destination::LibraryBottom && !source_only(core::slice::from_ref(sel)) {
        return Err("MovementDestination::Library".into());
    }
    // CR 107.3a: X cards are exiled; X moved elsewhere is `moved_count`'s refusal.
    let x = to == Destination::Exile && kind(field(choose, "Exactly")) == Some("AnnouncedX");
    // CR 601.2b: "one or more" cards are exiled.
    let some = to == Destination::Exile
        && choose.get("AtLeast").and_then(crate::lower::constant) == Some(1);
    let part = CostPart::Move {
        set: set(objects)?,
        count: if any || x || some {
            1
        } else {
            moved_count(choose)?
        },
        to,
    };
    match (x, any) {
        (true, _) => Ok(CostPart::times_x(part)),
        (_, true) => own_number(0, part),
        _ if some => own_number(1, part),
        _ => Ok(part),
    }
}

/// Whether `set` is one object by its form: a reference to one, or one card taken off a
/// zone's top.
fn one_object(set: &Value) -> bool {
    match kind(set) {
        Some("One") => true,
        Some("Take") => {
            let n = field(args(set), "count");
            kind(n) == Some("Constant") && args(n).int() == Some(1)
        }
        _ => false,
    }
}

/// The number of objects: one when nothing is chosen, else an exact constant
/// of 1 to 255.
fn moved_count(c: &Value) -> Result<u8, Refusal> {
    if c.is_null() {
        return Ok(1);
    }
    let n = c.get("Exactly").and_then(|e| {
        (kind(e) == Some("Constant"))
            .then(|| args(e).int())
            .flatten()
    });
    n.and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n >= 1)
        .ok_or_else(|| shape("cost move count"))
}

/// An owner's hand, the bottom of a library or face-up exile, arriving plain.
fn moved_to(d: &Value) -> Result<Destination, Refusal> {
    let Some([(k, a)]) = d.obj() else {
        return Err(format!("MovementDestination::{}", d.str().unwrap_or("?")));
    };
    crate::fields::read(a);
    let arrival = a.get("arrival").unwrap_or(a);
    if !(empty(arrival.get("counters")) && empty(arrival.get("states"))) {
        return Err(shape("cost move arrival"));
    }
    match k.as_str() {
        "OwnersHand" => Ok(Destination::Hand),
        "Library"
            if field(a, "position").str() == Some("Bottom")
                && field(a, "order").str() == Some("DestinationDefault") =>
        {
            Ok(Destination::LibraryBottom)
        }
        "Exile" if field(a, "visibility").str() == Some("FaceUp") => Ok(Destination::Exile),
        other => Err(format!("MovementDestination::{other}")),
    }
}

/// `Behold { count, what }` to `CostPart::Behold` (CR 701.4a, 205.3m).
fn behold(a: &Value) -> Result<CostPart, Refusal> {
    let count = a.get("count").unwrap_or(&Value::Null);
    let n = args(count)
        .int()
        .filter(|_| kind(count) == Some("Constant"));
    let n = n.and_then(|n| u8::try_from(n).ok()).filter(|&n| n > 0);
    let what = beheld(a.get("what").unwrap_or(&Value::Null))?;
    Ok(CostPart::Behold(
        what,
        n.ok_or_else(|| shape("behold count"))?,
    ))
}

/// "Behold a [quality] and exile it" (CR 701.4a, 406.2): one permanent the payer controls or one card of
/// their hand, exiled.
fn behold_and_exile(a: &Value) -> Result<CostPart, Refusal> {
    let f = beheld(a)?;
    let of = |zone| ObjSet::Zone {
        zone,
        players: Some(PlayerSet::One(gx_ir::filter::PlayerRef::You)),
        filter: f.clone(),
    };
    Ok(CostPart::Move {
        set: ObjSet::Union(vec![of(Zone::Battlefield), of(Zone::Hand)]),
        count: 1,
        to: Destination::Exile,
    })
}

/// The quality `what` of what is beheld: a `Filter`, or a term for the cards in hand of one creature type.
fn beheld(what: &Value) -> Result<Filter, Refusal> {
    if kind(what) == Some("Filter") {
        return filter(args(what));
    }
    let t = args(what);
    let term = kind(what) == Some("Term")
        && t.get("family").and_then(Value::str) == Some("CardsInHand")
        && t.get("form").and_then(Value::str) == Some("IsCreatureType");
    let [op] = t.get("operands").and_then(Value::arr).unwrap_or(&[]) else {
        return Err(shape("behold quality"));
    };
    let o = args(op);
    let name = (term
        && kind(op) == Some("Vocabulary")
        && o.get("family").and_then(Value::str) == Some("CreatureType"))
    .then(|| o.get("form").and_then(Value::str))
    .flatten()
    .ok_or_else(|| shape("behold quality"))?;
    Ok(Filter::Subtype(subtype(name).to_owned()))
}

/// A `Cost`.
pub fn cost(c: &Value) -> Result<Cost, Refusal> {
    let written = field(c, "parts").arr().unwrap_or(&[]);
    let mut parts = Vec::new();
    for (i, p) in written.iter().enumerate() {
        match moved_together(p, i + 1 == written.len()) {
            Some(both) => parts.extend(both?),
            None => parts.push(cost_part(p)?),
        }
    }
    one_x(c, &parts)?;
    Ok(Cost { parts })
}

/// "Reveal X cards" is written as any number of them, and the text says X for that number: a cost with another X
/// or another such number is refused (CR 107.3a).
fn one_x(c: &Value, parts: &[CostPart]) -> Result<(), Refusal> {
    let shows = |p: &CostPart| matches!(p, CostPart::Announced { part, .. } if matches!(**part, CostPart::RevealCards { .. }));
    if parts.iter().any(shows) && crate::lower::lanes::paid_cast::numbers(c, true) != (1, 0) {
        return Err("CostPart::Reveal".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Value {
        crate::json::parse(s.as_bytes()).expect("json")
    }

    #[test]
    fn constant_costs_lower_with_their_sign() {
        for (s, n) in [("1", 1), ("0", 0), ("-7", -7)] {
            let v = parse(&format!(r#"{{"args":{s},"kind":"Constant"}}"#));
            assert_eq!(loyalty(&v), Ok(CostPart::Loyalty(n)));
        }
    }

    #[test]
    fn minus_x_lowers_and_other_shapes_refuse() {
        let x = parse(
            r#"{"args":[{"args":-1,"kind":"Constant"},{"kind":"AnnouncedX"}],"kind":"Multiply"}"#,
        );
        assert_eq!(loyalty(&x), Ok(CostPart::LoyaltyX));
        let big = parse(r#"{"args":300,"kind":"Constant"}"#);
        assert_eq!(loyalty(&big), Err("shape:loyalty cost".into()));
    }
}
