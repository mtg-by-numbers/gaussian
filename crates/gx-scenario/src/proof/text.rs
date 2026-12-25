//! The typed text of one ability, read strictly into the few forms the rules evaluator knows.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".
//! The input is the release's own printed record, never the lowered card. Every field is read or
//! must be empty: a word this reader does not know makes the whole card "not this template", so
//! no case ever says less than the card does.

mod token;

use crate::template::face::{arr_at, at, str_at};
use gx_front::json::Value;

/// Players, as a text names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    You,
    Opponents,
    Others,
    All,
    /// The chosen player of target word `n`.
    Target(usize),
    /// The controller of the chosen object of target word `n`.
    ControllerOf(usize),
    /// Its owner.
    OwnerOf(usize),
}

/// A number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Num {
    Is(i64),
    X,
    Count(Box<Sel>),
    /// A measure of one object: `Power`, `Toughness` or `ManaValue`.
    Of(String, Box<Sel>),
    /// The largest (`true`) or the sum of a measure over objects.
    Over(bool, String, Box<Sel>),
    Times(Vec<Num>),
    Plus(Vec<Num>),
    Opponents,
}

/// Objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sel {
    /// Every object chosen for target word `n`.
    Target(usize),
    This,
    /// Permanents that match.
    Field(Filt),
    /// Cards that match in the graveyards of those players.
    Yard(Who, Filt),
    /// Cards in the hands of those players.
    Hand(Who, Filt),
}

/// What an object must be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filt {
    Any,
    All(Vec<Filt>),
    Some(Vec<Filt>),
    Not(Box<Filt>),
    Type(String),
    Subtype(String),
    Supertype(String),
    Colour(char),
    Colourless,
    Keyword(String),
    Controlled(Who),
    Owned(Who),
    Same(Box<Sel>),
    /// A measure compared with a number: `GreaterOrEqual`, `LessOrEqual`, `Equal`, ...
    Measure(String, String, Num),
    Tapped,
    Fighting,
    Token,
    YardOf(Who),
}

/// One thing a resolving ability does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Draw(Who, Num),
    Gain(Who, Num),
    Lose(Who, Num),
    Mill(Who, Num),
    /// The object that deals it, to whom, and how much.
    Damage(Sel, Aim, Num),
    Destroy(Sel),
    /// Counters these spells.
    Counter(Sel),
    /// Moves objects to `hand`, `exile`, `graveyard`, `top`, `bottom` or `battlefield`.
    Move(Sel, Place),
    Tap(Sel, bool),
    /// Until end of turn.
    Pump(Sel, Num, Num),
    Grant(Sel, String),
    Counters(Sel, String, Num),
    Tokens(Who, Num, Token),
    Discard(Who, Num),
    /// Those players each sacrifice that many of these, of their own choice.
    Edict(Who, Num, Filt),
    /// The source's controller sacrifices these.
    Sacrifice(Sel),
    /// Looks at the top cards and puts some on the bottom, or (`true`) into the graveyard.
    Sort(bool, Num),
    If(Cond, Vec<Op>, Vec<Op>),
    /// The next instructions are the controller's choice; the case says yes.
    May(Vec<Op>),
}

/// Something that is so or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    Compare(Num, String, Num),
    Is(Sel, Filt),
    Not(Box<Cond>),
    All(Vec<Cond>),
    Any(Vec<Cond>),
    YourTurn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Hand,
    Exile,
    Yard,
    Top,
    Bottom,
    /// Tapped or not, and whether its owner (not the ability's controller) controls it.
    Field(bool, bool),
}

/// What damage is dealt to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    Players(Who),
    Objects(Sel),
    /// Whatever target word `n` chose.
    Target(usize),
}

/// A token's characteristics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub types: Vec<String>,
    pub subtypes: Vec<String>,
    pub supertypes: Vec<String>,
    pub colours: Vec<char>,
    pub size: Option<(i64, i64)>,
    pub keywords: Vec<String>,
    pub tapped: bool,
    /// It has abilities besides its keywords (a way to use it later).
    pub more: bool,
}

/// What a target word may choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Permanent,
    YardCard,
    /// A spell on the stack.
    Spell,
    Player(Who),
    /// A creature, a planeswalker, a battle or a player.
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    pub filter: Filt,
    pub min: i64,
    pub max: i64,
}

/// The ways a modal text can be chosen: how many modes, and what each asks for and does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modes {
    pub min: usize,
    /// More modes could be chosen: the choice is ended by a word of its own.
    pub more: bool,
    pub each: Vec<Text>,
}

/// What an ability asks for and does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub targets: Vec<Target>,
    pub ops: Vec<Op>,
}

impl Text {
    /// The same text with its target words numbered from `by`; `None` when it reads its targets
    /// and is not the first.
    pub fn shifted(&self, by: usize) -> Option<Text> {
        (by == 0 || self.targets.is_empty() && !format!("{:?}", self.ops).contains("Target("))
            .then(|| self.clone())
    }
}

/// Whether a value says nothing: absent words are `null`, `false` or an empty list.
fn quiet(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => true,
        Value::Arr(a) => a.is_empty(),
        _ => false,
    }
}

/// `v` as an object whose fields besides `read` all say nothing.
pub fn only<'a>(v: &'a Value, read: &[&str]) -> Option<&'a Value> {
    v.obj()?
        .iter()
        .all(|(k, x)| read.contains(&k.as_str()) || quiet(x))
        .then_some(v)
}

/// The `kind` and `args` of a tagged value.
pub(super) fn tag(v: &Value) -> Option<(&str, &Value)> {
    only(v, &["kind", "args"])?;
    static NONE: Value = Value::Null;
    Some((str_at(v, &["kind"])?, v.get("args").unwrap_or(&NONE)))
}

/// The one key of an untagged variant (`{"OwnersHand": {..}}`), or a bare word.
pub(super) fn variant(v: &Value) -> Option<(&str, &Value)> {
    static NONE: Value = Value::Null;
    if let Some(s) = v.str() {
        return Some((s, &NONE));
    }
    match v.obj()? {
        [(k, x)] => Some((k, x)),
        _ => None,
    }
}

fn index(v: &Value) -> Option<usize> {
    usize::try_from(v.int()?).ok()
}

fn words(v: Option<&Value>) -> Option<Vec<String>> {
    v?.arr()?
        .iter()
        .map(|s| s.str().map(String::from))
        .collect()
}

pub fn colour(v: &Value) -> Option<char> {
    let all = ["White", "Blue", "Black", "Red", "Green"];
    let i = all.iter().position(|n| v.str() == Some(n))?;
    "WUBRG".chars().nth(i)
}

/// The player one player reference names.
fn player(v: &Value) -> Option<Who> {
    let (k, a) = tag(v)?;
    Some(match k {
        "AbilityController" => Who::You,
        "Target" => Who::Target(slot(a)?),
        "ControllerOf" | "OwnerOf" => {
            let ("Target", t) = tag(a)? else { return None };
            let n = slot(t)?;
            if k == "OwnerOf" {
                Who::OwnerOf(n)
            } else {
                Who::ControllerOf(n)
            }
        }
        _ => return None,
    })
}

/// The target word a `{slot, index}` reference reads: its first choice only.
fn slot(v: &Value) -> Option<usize> {
    (v.get("index")?.int()? == 0).then(|| index(v.get("slot")?))?
}

/// A set of players.
pub fn who(v: &Value) -> Option<Who> {
    let (k, a) = tag(v)?;
    let mine = |a: &Value| player(a) == Some(Who::You);
    match k {
        "All" => Some(Who::All),
        "One" => player(a),
        "OpponentsOf" if mine(a) => Some(Who::Opponents),
        "OthersThan" if mine(a) => Some(Who::Others),
        "Targets" => Some(Who::Target(index(a)?)),
        _ => None,
    }
}

pub fn num(v: &Value) -> Option<Num> {
    let (k, a) = tag(v)?;
    let list = |a: &Value| a.arr()?.iter().map(num).collect::<Option<Vec<_>>>();
    Some(match k {
        "Constant" => Num::Is(a.int()?),
        "AnnouncedX" => Num::X,
        "CountObjects" => Num::Count(Box::new(sel(a)?)),
        "ObjectProperty" => {
            only(a, &["information", "object", "property"])?;
            let p = measure(a.get("property")?)?;
            Num::Of(p, Box::new(object(a.get("object")?)?))
        }
        "Aggregate" => {
            only(a, &["aggregation", "objects", "property"])?;
            let most = match str_at(a, &["aggregation"])? {
                "Maximum" => true,
                "Sum" => false,
                _ => return None,
            };
            Num::Over(
                most,
                measure(a.get("property")?)?,
                Box::new(sel(a.get("objects")?)?),
            )
        }
        "Multiply" => Num::Times(list(a)?),
        "Add" => Num::Plus(list(a)?),
        "CountPlayers" if who(a)? == Who::Opponents => Num::Opponents,
        _ => return None,
    })
}

fn measure(v: &Value) -> Option<String> {
    let s = v.str()?;
    ["Power", "Toughness", "ManaValue"]
        .contains(&s)
        .then(|| s.into())
}

/// One object.
fn object(v: &Value) -> Option<Sel> {
    let (k, a) = tag(v)?;
    match k {
        "Source" => Some(Sel::This),
        "Target" => Some(Sel::Target(slot(a)?)),
        _ => None,
    }
}

/// A set of objects.
pub fn sel(v: &Value) -> Option<Sel> {
    let (k, a) = tag(v)?;
    match k {
        "One" => object(a),
        "Targets" => Some(Sel::Target(index(a)?)),
        "Zone" => {
            only(a, &["filter", "kind", "scope"])?;
            let f = filt(a.get("filter")?)?;
            let (s, x) = variant(a.get("scope")?)?;
            match (str_at(a, &["kind"])?, s) {
                ("Permanent", "Shared") if x.str() == Some("Battlefield") => Some(Sel::Field(f)),
                ("Permanent", "Players") => {
                    only(x, &["players", "zone"])?;
                    let w = who(x.get("players")?)?;
                    (str_at(x, &["zone"])? == "Battlefield")
                        .then(|| Sel::Field(Filt::All(vec![f, Filt::Controlled(w)])))
                }
                ("Card", "Players") => {
                    only(x, &["players", "zone"])?;
                    let w = who(x.get("players")?)?;
                    match str_at(x, &["zone"])? {
                        "Graveyard" => Some(Sel::Yard(w, f)),
                        "Hand" => Some(Sel::Hand(w, f)),
                        _ => None,
                    }
                }
                _ => None,
            }
        }
        _ => None,
    }
}

pub fn filt(v: &Value) -> Option<Filt> {
    let (k, a) = tag(v)?;
    let list = |a: &Value| a.arr()?.iter().map(filt).collect::<Option<Vec<_>>>();
    let word = |a: &Value| a.str().map(String::from);
    Some(match k {
        "Any" => Filt::Any,
        "AllOf" => Filt::All(list(a)?),
        "AnyOf" => Filt::Some(list(a)?),
        "Not" => Filt::Not(Box::new(filt(a)?)),
        "CardType" => Filt::Type(word(a)?),
        "Subtype" => Filt::Subtype(word(a)?),
        "Supertype" => Filt::Supertype(word(a)?),
        "Color" => Filt::Colour(colour(a)?),
        "Colorless" => Filt::Colourless,
        "HasKeyword" => Filt::Keyword(keyword(a)?),
        "ControlledBy" => Filt::Controlled(who(a)?),
        "OwnedBy" => Filt::Owned(who(a)?),
        "SameObject" => Filt::Same(Box::new(object(a)?)),
        "Tapped" => Filt::Tapped,
        "Attacking" | "Blocking" => Filt::Fighting,
        "Token" => Filt::Token,
        "Property" => {
            only(a, &["property", "test"])?;
            let ("Compare", t) = tag(a.get("test")?)? else {
                return None;
            };
            only(t, &["comparison", "value"])?;
            let c = str_at(t, &["comparison"])?.to_string();
            Filt::Measure(measure(a.get("property")?)?, c, num(t.get("value")?)?)
        }
        "InZone" => {
            let ("Players", x) = variant(a)? else {
                return None;
            };
            only(x, &["players", "zone"])?;
            (str_at(x, &["zone"])? == "Graveyard").then_some(())?;
            Filt::YardOf(who(x.get("players")?)?)
        }
        _ => return None,
    })
}

/// A keyword with no number or quality of its own.
pub fn keyword(v: &Value) -> Option<String> {
    only(v, &["kind"])?;
    str_at(v, &["kind"]).map(String::from)
}

fn target(v: &Value) -> Option<Target> {
    only(v, &["slot", "kind", "count", "filter", "players"])?;
    let (c, n) = variant(v.get("count")?)?;
    let Num::Is(n) = num(n)? else { return None };
    let min = match c {
        "Exactly" => n,
        "UpTo" => 0,
        _ => return None,
    };
    let of = |v: &Value| match v {
        Value::Null => Some(Who::All),
        v => who(v),
    };
    let players = of(v.get("players")?)?;
    let k = v.get("kind")?;
    let kind = match variant(k)? {
        ("Player", _) => Kind::Player(players),
        ("DamageRecipient", _) if players == Who::All => Kind::Any,
        ("Object", o) if players == Who::All => {
            only(o, &["kind", "zones"])?;
            let zone = match arr_at(o, &["zones"])? {
                [z] => z.str()?,
                _ => return None,
            };
            match (str_at(o, &["kind"])?, zone) {
                ("Permanent", "Battlefield") => Kind::Permanent,
                ("Spell", "Stack") => Kind::Spell,
                ("Card", "Graveyard") => Kind::YardCard,
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(Target {
        kind,
        filter: filt(v.get("filter")?)?,
        min,
        max: n,
    })
}

/// The modes of an ability: a fixed number of them, chosen once each as it is announced.
pub fn modes(v: &Value) -> Option<Modes> {
    let m = at(v, &["announcement", "modes"])?;
    only(m, &["count", "mechanism", "options", "rules"])?;
    (arr_at(v, &["body", "instructions"])?.is_empty()).then_some(())?;
    let n = |k: &str| match num(at(m, &["count", k])?)? {
        Num::Is(n) => usize::try_from(n).ok(),
        _ => None,
    };
    (n("minimum")? <= n("maximum")? && n("minimum")? > 0).then_some(())?;
    let rule = |k: &str, w: &str| (str_at(m, &["rules", k]) == Some(w)).then_some(());
    rule("acceptance", "Required")?;
    rule("availability", "Any")?;
    rule("repetition", "OnceEach")?;
    let how = |k: &str| str_at(m, &["mechanism", "Announced", k]);
    (how("chooser") == Some("Controller") && how("method") == Some("PlayerChoice")).then_some(())?;
    let each = arr_at(m, &["options"])?.iter().map(|o| {
        only(o, &["announcement", "body", "weight"])?;
        text(o)
    });
    Some(Modes {
        min: n("minimum")?,
        more: n("minimum")? < n("maximum")?,
        each: each.collect::<Option<_>>()?,
    })
}

/// The text of an ability with `announcement` and `body`: no modes, its target words in order.
pub fn text(v: &Value) -> Option<Text> {
    let ann = only(v.get("announcement")?, &["targets"])?;
    let targets = arr_at(ann, &["targets"])?;
    for (i, t) in targets.iter().enumerate() {
        (index(t.get("slot")?)? == i).then_some(())?;
    }
    Some(Text {
        targets: targets.iter().map(target).collect::<Option<_>>()?,
        ops: body(v.get("body")?)?,
    })
}

fn body(v: &Value) -> Option<Vec<Op>> {
    let mut ops = Vec::new();
    for i in arr_at(only(v, &["instructions"])?, &["instructions"])? {
        let (k, a) = tag(i)?;
        match k {
            "Effect" => ops.extend(op(only(a, &["operation", "result"])?.get("operation")?)?),
            "Optional" => {
                only(a, &["body", "decider"])?;
                (player(a.get("decider")?)? == Who::You).then_some(())?;
                ops.push(Op::May(body(a.get("body")?)?));
            }
            "If" => {
                only(a, &["condition", "then", "otherwise"])?;
                ops.push(Op::If(
                    cond(a.get("condition")?)?,
                    body(a.get("then")?)?,
                    body(a.get("otherwise")?)?,
                ));
            }
            _ => return None,
        }
    }
    Some(ops)
}

pub fn cond(v: &Value) -> Option<Cond> {
    let (k, a) = tag(v)?;
    let list = |a: &Value| a.arr()?.iter().map(cond).collect::<Option<Vec<_>>>();
    Some(match k {
        "Not" => Cond::Not(Box::new(cond(a)?)),
        "AllOf" => Cond::All(list(a)?),
        "AnyOf" => Cond::Any(list(a)?),
        "PlayerIsActive" if player(a)? == Who::You => Cond::YourTurn,
        "ObjectMatches" => {
            only(a, &["filter", "object"])?;
            Cond::Is(object(a.get("object")?)?, filt(a.get("filter")?)?)
        }
        "Compare" => {
            only(a, &["left", "test"])?;
            let ("Compare", t) = tag(a.get("test")?)? else {
                return None;
            };
            only(t, &["comparison", "value"])?;
            let c = str_at(t, &["comparison"])?.to_string();
            Cond::Compare(num(a.get("left")?)?, c, num(t.get("value")?)?)
        }
        _ => return None,
    })
}

/// The players and the amount of a plain player operation.
fn counted(a: &Value) -> Option<(Who, Num)> {
    only(a, &["players", "amount"])?;
    Some((who(a.get("players")?)?, num(a.get("amount")?)?))
}

fn taps(a: &Value) -> Option<Vec<Op>> {
    only(a, &["objects", "tapped"])?;
    let Value::Bool(t) = a.get("tapped")? else {
        return None;
    };
    Some(vec![Op::Tap(sel(a.get("objects")?)?, *t)])
}

fn deals(a: &Value) -> Option<Vec<Op>> {
    only(a, &["amount", "preventable", "recipients", "source"])?;
    (a.get("preventable")? == &Value::Bool(true)).then_some(())?;
    let from = object(a.get("source")?)?;
    let (r, x) = tag(a.get("recipients")?)?;
    let to = match r {
        "Targets" => Aim::Target(index(x)?),
        "Players" => Aim::Players(who(x)?),
        "Objects" => Aim::Objects(sel(x)?),
        _ => return None,
    };
    Some(vec![Op::Damage(from, to, num(a.get("amount")?)?)])
}

fn op(v: &Value) -> Option<Vec<Op>> {
    let (k, a) = tag(v)?;
    let one = |o: Op| Some(vec![o]);
    match k {
        "Draw" | "GainLife" | "LoseLife" | "Mill" => {
            let (w, n) = counted(a)?;
            one(match k {
                "Draw" => Op::Draw(w, n),
                "GainLife" => Op::Gain(w, n),
                "LoseLife" => Op::Lose(w, n),
                _ => Op::Mill(w, n),
            })
        }
        "Discard" => {
            only(a, &["players", "amount"])?;
            one(Op::Discard(who(a.get("players")?)?, num(a.get("amount")?)?))
        }
        "Scry" | "Surveil" => {
            let (w, n) = counted(a)?;
            (w == Who::You).then_some(())?;
            one(Op::Sort(k == "Surveil", n))
        }
        "Sacrifice" => sacrifice(a),
        "DealDamage" => deals(a),
        "Counter" => {
            only(a, &["destination", "objects"])?;
            only(a.get("destination")?, &["OwnersGraveyard"])?;
            one(Op::Counter(sel(a.get("objects")?)?))
        }
        "Destroy" => {
            only(a, &["objects", "regeneration"])?;
            one(Op::Destroy(sel(a.get("objects")?)?))
        }
        "SetTapped" => taps(a),
        "Move" => {
            only(a, &["objects", "destination"])?;
            one(Op::Move(
                sel(a.get("objects")?)?,
                place(a.get("destination")?)?,
            ))
        }
        "CreateContinuousEffect" => effect(a),
        "PutCounters" => {
            only(a, &["placements"])?;
            arr_at(a, &["placements"])?.iter().map(counters).collect()
        }
        "CreateTokens" => token::tokens(a),
        _ => None,
    }
}

fn sacrifice(a: &Value) -> Option<Vec<Op>> {
    only(a, &["choose", "objects", "players"])?;
    let w = who(a.get("players")?)?;
    let s = sel(a.get("objects")?)?;
    match a.get("choose")? {
        Value::Null if w == Who::You && s == Sel::This => Some(vec![Op::Sacrifice(s)]),
        c => {
            let ("AsManyAsCan", n) = variant(c)? else {
                return None;
            };
            let Sel::Field(f) = s else { return None };
            Some(vec![Op::Edict(w, num(n)?, f)])
        }
    }
}

fn place(v: &Value) -> Option<Place> {
    let (k, a) = variant(v)?;
    let bare = |a: &Value| only(a, &[]).map(|_| ());
    match k {
        "OwnersHand" => bare(a).map(|()| Place::Hand),
        "OwnersGraveyard" => bare(a).map(|()| Place::Yard),
        "Exile" => {
            only(a, &["arrival", "visibility"])?;
            bare(a.get("arrival")?)?;
            (str_at(a, &["visibility"])? == "FaceUp").then_some(Place::Exile)
        }
        "Library" => {
            only(a, &["arrival", "order", "position"])?;
            bare(a.get("arrival")?)?;
            match str_at(a, &["position"])? {
                "Top" => Some(Place::Top),
                "Bottom" => Some(Place::Bottom),
                _ => None,
            }
        }
        "Battlefield" => {
            only(a, &["arrival", "controller"])?;
            let r = only(a.get("arrival")?, &["tapped"])?;
            let tapped = r.get("tapped") == Some(&Value::Bool(true));
            let own = match variant(a.get("controller")?)? {
                ("Owner", _) => true,
                ("Player", p) if player(p)? == Who::You => false,
                _ => return None,
            };
            Some(Place::Field(tapped, own))
        }
        _ => None,
    }
}

/// Pumps and plain keyword grants until end of turn, over a set locked as it resolves.
fn effect(a: &Value) -> Option<Vec<Op>> {
    only(
        a,
        &["affected", "changes", "duration", "evaluation", "source"],
    )?;
    (str_at(a, &["duration"])? == "EndOfTurn").then_some(())?;
    (str_at(a, &["evaluation"])? == "Snapshot").then_some(())?;
    let ("Objects", who) = variant(a.get("affected")?)? else {
        return None;
    };
    let s = sel(who)?;
    let changes = arr_at(a, &["changes"])?.iter().map(|c| {
        let (k, x) = tag(c)?;
        Some(match k {
            "Pump" => {
                only(x, &["power", "toughness"])?;
                Op::Pump(s.clone(), num(x.get("power")?)?, num(x.get("toughness")?)?)
            }
            "GrantKeyword" => Op::Grant(s.clone(), keyword(x)?),
            _ => return None,
        })
    });
    changes.collect()
}

fn counters(p: &Value) -> Option<Op> {
    only(p, &["amount", "kind", "recipients"])?;
    let ("Objects", o) = tag(p.get("recipients")?)? else {
        return None;
    };
    let kind = match variant(p.get("kind")?)? {
        ("PowerToughness", x) => match x.arr()? {
            [a, b] => format!("{:+}/{:+}", a.int()?, b.int()?),
            _ => return None,
        },
        _ => return None,
    };
    Some(Op::Counters(sel(o)?, kind, num(p.get("amount")?)?))
}
