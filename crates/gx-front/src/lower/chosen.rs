//! `gx-front::lower::chosen`: one value of a short list, chosen as the ability resolves and named
//! by the instructions after it (CR 608.2d): a list of effects for each value.
//!
//! | `ChooseValue` of one value (result unused) | The lists, in this order | Read as |
//! |---|---|---|
//! | `Color`, any | W U B R G (CR 105.1) | `Chosen(Color)`, a `ChosenColor` change (CR 613.1e), mana of the chosen colour and mana symbols counted of it (CR 106.1, 700.5) |
//! | `ColorOrColorless`, any | W U B R G, colourless (CR 105.2c) | `Chosen(Color)` |
//! | the action `ChooseProtection` | W U B R G, artifacts (CR 702.16a) | `Chosen(Color)` |
//! | `Color`, `AtLeast` 1, no options | [`Effect::ChooseSubset`]: one list for each set of the five but the empty one (CR 105.3) | a `ChosenColor` change only |
//! | `Ability`, listed | the options | a `ChosenAbility` change, "the chosen ability" lost (CR 113.10, 613.1f) |
//! | `BasicLandType` | Plains, Island, Swamp, Mountain, Forest (CR 305.6) | a `ChosenType` change, `Chosen(LandType)` |
//! | `LandType`, listed | the options | the same |
//! | `PermanentType` | the six permanent types (CR 110.4) | `Chosen(CardType)` |
//! | `CardType`, listed or any | the options, or the nine a card can have (CR 205.2a) | `Chosen(CardType)` |
//! | `Filter`, listed | the options, "land or nonland" | `ChosenFilter` |
//! | `Parity` | odd, even (CR 107.1) | `ChosenParity` |
//!
//! Each list is the instructions after the choice with the value named, up to the last that names
//! it or reads a result made in between; the rest stays outside. The controller's choice is
//! [`Effect::ChooseAmong`], another player's [`Effect::ChooseAmongBy`] (CR 608.2d). It is one
//! decision on resolution, not a mode chosen on casting (CR 700.2). A choice nothing names, a list
//! of more than [`MAX_LISTS`], a nested choice and any other `Chosen` read in the range, but for the
//! creature type the source chose as it entered, keep the refusal of the `ChooseValue`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, args, kind};
use crate::json::Value;
use gx_ir::effect::{Effect, MAX_LISTS};
use gx_ir::filter::PlayerRef;

/// The colours in the order the choice poses them (CR 105.1).
const COLOURS: [&str; 5] = ["White", "Blue", "Black", "Red", "Green"];

/// The basic land types (CR 305.6).
pub const BASIC_LANDS: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

/// The permanent types (CR 110.4).
pub const PERMANENTS: [&str; 6] = [
    "Artifact",
    "Battle",
    "Creature",
    "Enchantment",
    "Land",
    "Planeswalker",
];

/// The card types that a card can have and a text lists when any may be chosen (CR 205.2a).
pub const CARD_TYPES: [&str; 9] = [
    "Artifact",
    "Battle",
    "Creature",
    "Enchantment",
    "Instant",
    "Kindred",
    "Land",
    "Planeswalker",
    "Sorcery",
];

/// The two qualities a number has (CR 107.1), in the order the choice poses them.
pub const PARITY: [&str; 2] = ["Odd", "Even"];

/// A result number at or above this is not read by a later instruction.
const UNUSED: u64 = 0x8000_0000;

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is absent, `null`, `false` or the empty array.
fn empty(v: &Value) -> bool {
    matches!(v, Value::Null | Value::Bool(false)) || v.arr().is_some_and(<[Value]>::is_empty)
}

/// `v` as the number of a result.
fn number(v: &Value) -> Option<u64> {
    v.uint()
        .or_else(|| v.int().and_then(|i| u64::try_from(i).ok()))
}

/// The sort of value chosen, by the words that name it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Colour,
    Ability,
    LandType,
    CardType,
    Filter,
    Parity,
}

/// One value of the choice, as the instructions of its list name it.
enum Named<'a> {
    /// These colours.
    Colours(Vec<&'a str>),
    /// Colourless, where the text names the chosen colour.
    Colourless,
    /// Artifacts, where the text names the chosen colour.
    Artifact,
    /// This option of a choice of an ability.
    Ability(&'a Value),
    /// This land type.
    Land(&'a str),
    /// This card type.
    Card(&'a str),
    /// The objects this filter matches.
    Filter(&'a Value),
    /// Odd, or even.
    Odd(bool),
}

/// A choice of one value, or of one or more colours.
struct Choice<'a> {
    sort: Sort,
    who: PlayerRef,
    values: Vec<Named<'a>>,
    /// "The colour or colours of your choice": at least one.
    many: bool,
}

/// The choice that instruction `inst` is, whose result no instruction reads (module docs).
fn choice(inst: &Value) -> Option<Choice<'_>> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = at(a, "operation");
    let protection = protection_choice(op);
    if kind(op) != Some("ChooseValue") && !protection {
        return None;
    }
    if number(at(a, "result")).is_none_or(|r| r < UNUSED) {
        return None;
    }
    let colours = || COLOURS.iter().map(|&c| Named::Colours(vec![c]));
    if protection {
        return Some(Choice {
            sort: Sort::Colour,
            who: PlayerRef::You,
            values: colours().chain([Named::Artifact]).collect(),
            many: false,
        });
    }
    let o = args(op);
    let t = at(o, "terms");
    let options = at(t, "options");
    let count = |k: &str| {
        let n = at(at(t, "count"), k);
        kind(n) == Some("Constant") && at(n, "args").int() == Some(1)
    };
    let many = at(o, "kind").str() == Some("Color") && empty(options) && count("AtLeast");
    let (sort, values) = match at(o, "kind").str()? {
        "Color" if many => (Sort::Colour, Vec::new()),
        "Color" if any_colour(options) => (Sort::Colour, colours().collect()),
        "ColorOrColorless" if any_colour(options) => {
            (Sort::Colour, colours().chain([Named::Colourless]).collect())
        }
        k => listed(k, options)?,
    };
    let single = many || count("Exactly") && (2..=MAX_LISTS).contains(&values.len());
    let plain = ["except", "ordered", "random", "secret", "unchosen"]
        .iter()
        .all(|k| empty(at(t, k)));
    let chooser = at(o, "choosers");
    let who = (kind(chooser) == Some("One"))
        .then(|| super::filter::player_ref(args(chooser)).ok())
        .flatten()?;
    (single && plain && (!many || who == PlayerRef::You)).then_some(Choice {
        sort,
        who,
        values,
        many,
    })
}

/// The values of a choice of kind `k` among `options`, but for colours.
fn listed<'a>(k: &str, options: &'a Value) -> Option<(Sort, Vec<Named<'a>>)> {
    let all = options.arr().unwrap_or(&[]);
    Some(match (k, all) {
        ("Ability", _) => (Sort::Ability, all.iter().map(Named::Ability).collect()),
        ("BasicLandType", []) => {
            let types = BASIC_LANDS.iter().map(|w| Named::Land(w));
            (Sort::LandType, types.collect())
        }
        ("LandType", _) => {
            let types = words(all, "LandType")?.into_iter().map(Named::Land);
            (Sort::LandType, types.collect())
        }
        ("PermanentType", []) => {
            let types = PERMANENTS.iter().map(|w| Named::Card(w));
            (Sort::CardType, types.collect())
        }
        ("CardType", []) => {
            let types = CARD_TYPES.iter().map(|w| Named::Card(w));
            (Sort::CardType, types.collect())
        }
        ("CardType", _) => {
            let types = words(all, "CardType")?.into_iter().map(Named::Card);
            (Sort::CardType, types.collect())
        }
        ("Filter", _) => {
            let of: Option<Vec<_>> = all.iter().map(option_filter).collect();
            (Sort::Filter, of?.into_iter().map(Named::Filter).collect())
        }
        ("Parity", []) => (Sort::Parity, vec![Named::Odd(true), Named::Odd(false)]),
        _ => return None,
    })
}

/// The distinct words of `family` that `options` lists.
fn words<'a>(options: &'a [Value], family: &str) -> Option<Vec<&'a str>> {
    let mut out: Vec<&str> = Vec::with_capacity(options.len());
    for o in options {
        let a = (kind(o) == Some("Vocabulary")).then(|| args(o))?;
        let w = (at(a, "family").str() == Some(family)).then(|| at(a, "form").str())??;
        if out.contains(&w) {
            return None;
        }
        out.push(w);
    }
    Some(out)
}

/// The filter that option `o` names: its own, or that of the permanents on the battlefield.
fn option_filter(o: &Value) -> Option<&Value> {
    let a = args(o);
    match kind(o)? {
        "Filter" => Some(a),
        "Objects" => {
            let z = (kind(a) == Some("Zone")).then(|| args(a))?;
            let all = at(at(z, "scope"), "Shared").str() == Some("Battlefield")
                && kind(z) == Some("Permanent");
            all.then(|| z.get("filter"))?
        }
        _ => None,
    }
}

/// Whether `options` is any one colour (CR 105.1).
fn any_colour(options: &Value) -> bool {
    matches!(options.arr(), Some([x]) if kind(x) == Some("Term")
        && at(args(x), "family").str() == Some("ChoosableColor")
        && at(args(x), "form").str() == Some("AnyColor")
        && empty(at(args(x), "operands")))
}

/// Whether operation `op` is the controller's choice of artifacts or a colour (CR 702.16a).
fn protection_choice(op: &Value) -> bool {
    let actor = at(args(op), "actor");
    kind(op) == Some("Keyword")
        && at(args(op), "action").str() == Some("ChooseProtection")
        && kind(actor) == Some("One")
        && kind(args(actor)) == Some("AbilityController")
}

/// Whether `v` is the term "the chosen ability", which an effect takes away (CR 113.10).
fn ability_term(v: &Value) -> bool {
    kind(v) == Some("Term")
        && at(args(v), "family").str() == Some("CheckHasable")
        && at(args(v), "form").str() == Some("TheChosenAbility")
}

/// Whether `v` is the colour term naming the chosen colour (CR 105.3, 613.1e).
fn settable_colour(v: &Value) -> bool {
    kind(v) == Some("Term")
        && at(args(v), "family").str() == Some("SettableColor")
        && at(args(v), "form").str() == Some("TheChosenColor")
        && empty(at(args(v), "operands"))
}

/// The keyword that option `o` of a choice of an ability gives; `None` for another option.
fn keyword(o: &Value) -> Option<&Value> {
    let a = args(o);
    (kind(o) == Some("Ability") && kind(a) == Some("Keyword")).then(|| args(a))
}

/// Whether the field `k: v` is the colour of mana made, or of mana symbols counted, and is the
/// chosen one (CR 106.1, 700.5).
fn mana_field(k: &str, v: &Value) -> bool {
    match k {
        "color" => v.str() == Some("Chosen"),
        "colors" => matches!(v.arr(), Some([x]) if x.str() == Some("Chosen")),
        _ => false,
    }
}

/// The sort of value the node `v` itself names as the chosen one.
fn names(v: &Value) -> Option<Sort> {
    if ability_term(v) || kind(v) == Some("ChosenAbility") {
        return Some(Sort::Ability);
    }
    if settable_colour(v) {
        return Some(Sort::Colour);
    }
    if v.obj()?.iter().any(|(k, x)| mana_field(k, x)) {
        return Some(Sort::Colour);
    }
    match (kind(v)?, args(v)) {
        ("ChosenColor", _) => Some(Sort::Colour),
        ("ChosenFilter", _) => Some(Sort::Filter),
        ("ChosenParity", _) => Some(Sort::Parity),
        ("ChosenType", a) if at(a, "kind").str() == Some("LandType") => Some(Sort::LandType),
        ("Chosen", a) => match a.str()? {
            "Color" => Some(Sort::Colour),
            "LandType" => Some(Sort::LandType),
            "CardType" => Some(Sort::CardType),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `v` names a chosen value of sort `s` (`own`), or holds another sort's, another `Chosen`
/// read or a `ChooseValue` (`other`), at any depth. The creature type the source chose as it
/// entered is none of them.
fn reads(v: &Value, s: Sort, own: &mut bool, other: &mut bool) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| reads(x, s, own, other)),
        Value::Obj(kv) => {
            match names(v) {
                Some(of) if of == s || (of == Sort::Filter && s == Sort::CardType) => *own = true,
                Some(_) => *other = true,
                None => {
                    *other |= matches!(kind(v), Some("Chosen" | "ChooseValue"))
                        && !(kind(v) == Some("Chosen") && args(v).str() == Some("CreatureType"));
                }
            }
            kv.iter().for_each(|(_, x)| reads(x, s, own, other));
        }
        _ => {}
    }
}

/// Whether a node that `f` holds for is under `v`, at any depth.
fn holds(v: &Value, f: &dyn Fn(&Value) -> bool) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| holds(x, f)),
        Value::Obj(kv) => f(v) || kv.iter().any(|(_, x)| holds(x, f)),
        _ => false,
    }
}

/// Adds the results that instructions under `v` make for a later one to `out` (CR 608.2c).
fn made(v: &Value, out: &mut Vec<u64>) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| made(x, out)),
        Value::Obj(kv) => {
            if kind(v) == Some("Effect") {
                out.extend(number(at(args(v), "result")).filter(|&r| r < UNUSED));
            }
            kv.iter().for_each(|(_, x)| made(x, out));
        }
        _ => {}
    }
}

/// Whether node `v` reads one of the results `of`: what an earlier instruction showed or moved.
fn reads_result(v: &Value, of: &[u64]) -> bool {
    let r = match kind(v) {
        Some("Observed") => number(args(v)),
        Some("Effect") => None,
        _ => number(at(args(v), "result")),
    };
    r.is_some_and(|r| of.contains(&r))
}

/// The choice at `ins[at]` and how many instructions it takes: up to the last that names it or
/// reads a result made in between. A choice of more colours is read only by `ChosenColor` changes:
/// a `Chosen(Color)` read names one colour, so it keeps the refusal.
fn matched(ins: &[Value], at: usize) -> Option<(usize, Choice<'_>)> {
    let what = choice(ins.get(at)?)?;
    let one_colour = |v: &Value| names(v) == Some(Sort::Colour) && kind(v) != Some("ChosenColor");
    let mut last = None;
    for (i, x) in ins.iter().enumerate().skip(at + 1) {
        let (mut own, mut other) = (false, false);
        reads(x, what.sort, &mut own, &mut other);
        if other || (what.many && holds(x, &one_colour)) {
            return None;
        }
        if own {
            last = Some(i);
        }
    }
    let (mut last, mut from) = (last?, at + 1);
    let mut results = Vec::new();
    loop {
        ins[from..=last].iter().for_each(|x| made(x, &mut results));
        from = last + 1;
        let reader = |x: &Value| holds(x, &|v| reads_result(v, &results));
        match ins[from..].iter().position(reader) {
            Some(i) => last = from + i,
            None => return Some((last - at + 1, what)),
        }
    }
}

fn tagged(k: &str, a: Value) -> Value {
    object([("args", a), ("kind", word(k))])
}

fn object<const N: usize>(xs: [(&str, Value); N]) -> Value {
    Value::Obj(xs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn word(w: &str) -> Value {
    Value::Str(w.to_owned())
}

fn list(ws: &[&str]) -> Value {
    Value::Arr(ws.iter().map(|w| word(w)).collect())
}

/// The `Term(SettableColor, SimpleColorList, [SimpleColor])` node for `cs[0]`.
fn settable_colour_node(cs: &[&str]) -> Value {
    let white = crate::toggle::on("chosen-colour-arm-white");
    let c = if white { "White" } else { cs[0] };
    let one = tagged(
        "Vocabulary",
        object([("family", word("SimpleColor")), ("form", word(c))]),
    );
    tagged(
        "Term",
        object([
            ("family", word("SettableColor")),
            ("form", word("SimpleColorList")),
            ("operands", Value::Arr(vec![one])),
        ]),
    )
}

/// The node `v` with the value `n` named, when `v` itself names the choice. What `n` can't name
/// stays, and is refused where it is read.
fn node(v: &Value, n: &Named<'_>) -> Option<Value> {
    let colour = || kind(v) == Some("Chosen") && args(v).str() == Some("Color");
    let mode = || at(args(v), "mode");
    Some(match n {
        Named::Colours(cs) if kind(v) == Some("ChosenColor") => {
            // Wrong on purpose (test-only): every list reads white.
            let white = crate::toggle::on("chosen-colour-arm-white");
            let cs: Vec<&str> = cs
                .iter()
                .map(|&c| if white { "White" } else { c })
                .collect();
            tagged(
                "Colors",
                object([("colors", list(&cs)), ("mode", mode().clone())]),
            )
        }
        Named::Colours(cs) if settable_colour(v) => settable_colour_node(cs),
        Named::Colours(cs) if colour() => tagged("Color", word(cs[0])),
        Named::Colourless if colour() => object([("kind", word("Colorless"))]),
        Named::Artifact if colour() => tagged("CardType", word("Artifact")),
        Named::Ability(o) if kind(v) == Some("ChosenAbility") => {
            tagged("GrantKeyword", keyword(o)?.clone())
        }
        Named::Ability(o) if ability_term(v) && keyword(o).is_none() => (*o).clone(),
        // CR 305.7: "becomes" that type replaces the land types; "in addition" adds it.
        Named::Land(t) if kind(v) == Some("ChosenType") => {
            let of = match mode().str()? {
                "Set" => object([("Replace", object([("Land", list(&[t]))]))]),
                "Add" => object([("Add", list(&[t]))]),
                _ => return None,
            };
            tagged("Subtypes", of)
        }
        Named::Land(t) if names(v) == Some(Sort::LandType) => tagged("Subtype", word(t)),
        Named::Card(t) if names(v) == Some(Sort::CardType) || kind(v) == Some("ChosenFilter") => {
            tagged("CardType", word(t))
        }
        Named::Filter(f) if kind(v) == Some("ChosenFilter") => (*f).clone(),
        Named::Odd(odd) if kind(v) == Some("ChosenParity") => {
            tagged("Constant", Value::Int(i64::from(*odd)))
        }
        _ => return None,
    })
}

/// `v` with the value `n` named wherever it names the choice.
fn named(v: &Value, n: &Named<'_>) -> Value {
    if let Some(x) = node(v, n) {
        return x;
    }
    match v {
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| named(x, n)).collect()),
        Value::Obj(kv) => {
            let sets = |v: &Value| kind(v) == Some("ChosenColor");
            let changes = v.get("changes").is_some_and(|x| holds(x, &sets));
            let field = |k: &str, x: &Value| match (n, x) {
                (Named::Colours(cs), Value::Arr(_)) if mana_field(k, x) => list(&cs[..1]),
                (Named::Colours(cs), _) if mana_field(k, x) => word(cs[0]),
                _ if changes => lasts(k, named(x, n)),
                _ => named(x, n),
            };
            Value::Obj(kv.iter().map(|(k, x)| (k.clone(), field(k, x))).collect())
        }
        x => x.clone(),
    }
}

/// The `duration` of an effect that sets the chosen colour, `x` under key `k`:
/// two test-only wrong lowerings (docs/hld/16-scenarios.md) drop the end of
/// "until end of turn" or end an indefinite one with the turn.
fn lasts(k: &str, x: Value) -> Value {
    let (wrong, to) = match x.str() {
        Some("EndOfTurn") => ("chosen-colour-duration-dropped", "Indefinite"),
        Some("Indefinite") => ("chosen-colour-indefinite-eot", "EndOfTurn"),
        _ => return x,
    };
    if k == "duration" && crate::toggle::on(wrong) {
        word(to)
    } else {
        x
    }
}

/// The colour sets a choice of "one or more colours" is, as one
/// [`Effect::ChooseSubset`] of the five colours W U B R G (CR 105.1, 105.3,
/// 608.2d): 31 lists, list `m - 1` for the set whose colour `i` is in it iff
/// bit `i` of `m` is set, so the empty set is never offered. Each is `rest`
/// with its colours named.
fn subsets(rest: &[Value]) -> Result<Effect, Refusal> {
    let leaf = |m: usize| -> Result<Vec<Effect>, Refusal> {
        // Wrong on purpose (test-only): the white, blue and black, or the red and green, are lost.
        let lost = if crate::toggle::on("chosen-colours-wub-dropped") {
            0b00111
        } else if crate::toggle::on("chosen-colours-rg-dropped") {
            0b11000
        } else {
            0
        };
        let cs = (0..5)
            .filter(|b| m >> b & 1 == 1 && lost >> b & 1 == 0)
            .map(|b| COLOURS[b])
            .collect();
        arm(rest, &Named::Colours(cs), m == 1)
    };
    let lists = (1..1usize << COLOURS.len())
        .map(leaf)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Effect::ChooseSubset(lists))
}

/// Whether instruction `j` falls inside a [`matched`] choice starting before it:
/// references inside the choice's arms are resolved inside each arm ([`arm`]),
/// where effect indexes start at 0 (CR 608.2c, 608.2d).
pub(in crate::lower) fn spans(ins: &[Value], j: usize) -> bool {
    (0..j).any(|at| matched(ins, at).is_some_and(|(used, _)| at + used > j))
}

/// Lowers `rest` with its reads of the choice naming `n`. #3536: on the
/// first arm (`credit`), each member of `rest` the naming changed is read
/// where that lowering read its named copy (one naming changes the same nodes
/// as any).
fn arm(rest: &[Value], n: &Named<'_>, credit: bool) -> Result<Vec<Effect>, Refusal> {
    let arm: Vec<Value> = rest.iter().map(|x| named(x, n)).collect();
    let marked = super::lanes::m1_thisway::rewrite(&arm)?;
    let run = marked.as_deref().unwrap_or(&arm);
    let since = crate::fields::mark();
    let lowered = crate::lower::ability::instructions(run);
    if credit && lowered.is_ok() {
        rest.iter()
            .zip(run)
            .for_each(|(x, c)| crate::fields::read_rewritten(since, x, c));
    }
    if let (Named::Ability(o) | Named::Filter(o), true) = (n, lowered.is_ok()) {
        crate::fields::read_rewritten(since, o, o);
    }
    lowered
}

/// Whether `add` is `AddMana(1, Chosen)` for the controller with no restriction.
fn adds_one_chosen(add: &Value) -> bool {
    let aa = args(add);
    let amt = at(at(aa, "mana"), "Amount");
    kind(add) == Some("AddMana")
        && kind(at(aa, "players")) == Some("One")
        && kind(args(at(aa, "players"))) == Some("AbilityController")
        && empty(at(aa, "restriction"))
        && at(amt, "color").str() == Some("Chosen")
        && kind(at(amt, "amount")) == Some("Constant")
        && at(at(amt, "amount"), "args").int() == Some(1)
}

/// The object set named by a `ChoosableColor` term `opt`, when it names cards in your graveyard or
/// permanents on the battlefield.
fn mana_among_set(opt: &Value) -> Option<Result<gx_ir::filter::ObjSet, Refusal>> {
    if kind(opt) != Some("Term") || at(args(opt), "family").str() != Some("ChoosableColor") {
        return None;
    }
    match (
        at(args(opt), "form").str()?,
        at(args(opt), "operands").arr()?,
    ) {
        ("ColorsOfCardsInPlayersGraveyard", [f, p])
            if kind(f) == Some("Filter")
                && kind(p) == Some("Player")
                && kind(args(p)) == Some("AbilityController") =>
        {
            Some(
                super::filter::filter(args(f)).map(|filter| gx_ir::filter::ObjSet::Zone {
                    zone: gx_ir::filter::Zone::Graveyard,
                    players: Some(gx_ir::filter::PlayerSet::One(PlayerRef::You)),
                    filter,
                }),
            )
        }
        ("ColorAmoungPermanents", [objs]) if kind(objs) == Some("Objects") => {
            Some(super::filter::set(args(objs)))
        }
        _ => None,
    }
}

/// A choice of a colour among a set of objects (`ColorsOfCardsInPlayersGraveyard`
/// or `ColorAmoungPermanents`) followed by `AddMana(1, Chosen)` for the controller
/// (CR 105.2, 106.1, 605.1a), delegated to `mana::among::one_of`.
fn mana_among(ins: &[Value], at_idx: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let (inst, next) = (ins.get(at_idx)?, ins.get(at_idx + 1)?);
    if kind(inst) != Some("Effect") || kind(next) != Some("Effect") {
        return None;
    }
    let (a, b) = (args(inst), args(next));
    let op = at(a, "operation");
    if kind(op) != Some("ChooseValue")
        || !adds_one_chosen(at(b, "operation"))
        || number(at(a, "result")).is_none_or(|r| r < UNUSED)
    {
        return None;
    }
    let o = args(op);
    let t = at(o, "terms");
    let n = at(at(t, "count"), "Exactly");
    let plain = ["except", "ordered", "random", "secret", "unchosen"]
        .iter()
        .all(|k| empty(at(t, k)));
    if at(o, "kind").str() != Some("Color")
        || kind(at(o, "choosers")) != Some("One")
        || kind(args(at(o, "choosers"))) != Some("AbilityController")
        || kind(n) != Some("Constant")
        || at(n, "args").int() != Some(1)
        || !plain
    {
        return None;
    }
    let [opt] = at(t, "options").arr()? else {
        return None;
    };
    Some((2, mana_among_set(opt)?.and_then(super::mana::among::one_of)))
}

/// Lowers the choice at `ins[at]` ([`matched`]); `None` for any other instruction.
pub(crate) fn split(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    if let Some(res) = mana_among(ins, at) {
        return Some(res);
    }
    let (used, what) = matched(ins, at)?;
    let rest = &ins[at + 1..at + used];
    if what.many {
        return Some((used, subsets(rest)));
    }
    // Wrong on purpose (test-only): every list is the first of the choice.
    let first = crate::toggle::on("chosen-ability-is-the-first");
    let lists: Result<Vec<_>, _> = (0..what.values.len())
        .map(|i| arm(rest, &what.values[if first { 0 } else { i }], i == 0))
        .collect();
    let effect = |lists| match what.who {
        PlayerRef::You => Effect::ChooseAmong(lists),
        who => Effect::ChooseAmongBy(who, lists),
    };
    Some((used, lists.map(effect)))
}
