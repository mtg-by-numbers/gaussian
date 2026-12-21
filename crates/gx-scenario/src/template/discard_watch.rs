//! Templates `discard-watch` and `discard-own`: discarded and cycled cards heard by real
//! cards (#6647).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! Two kinds of subject, each a printed card, one template each. A watcher (`discard-watch`):
//! a permanent whose one triggered ability hears each card you, an opponent or any player
//! discards, or only the cards cycled. A card that hears itself (`discard-own`): "when you
//! cycle this card", "when you discard this card". Each is played over every pair of seats and four ways a card reaches a graveyard:
//! cycled, discarded by a real spell's effect, discarded to pay a real permanent's cost, and
//! milled; a card that hears itself is also cycled under a real permanent's replacement
//! effect that exiles it instead. The rules, paraphrased: a discard moves a card from its owner's hand to their
//! graveyard, and an ability that hears a discard triggers once for each card, for the
//! players it names relative to its controller (CR 701.9a, 603.2); cycling discards the card
//! as a cost, so a cycled card is also a discarded card and is heard once (CR 702.29a,
//! 702.29d); "cycle" hears only a card discarded to pay a cycling cost (CR 702.29c); a card
//! that hears its own discard triggers from the zone the discard put it in, its owner's
//! graveyard or, under a replacement effect, exile, under its owner's control (CR 702.29c,
//! 701.9c, 113.6b); a card milled is put into a graveyard from a library and is
//! not discarded (CR 701.17a). Every expected fact comes from the printed record and these
//! rules, never from the engine.

use super::expand::{self, Bindings};
use super::face::{Corpus, Face, Sym, arr_at, at, int_at, plain_syms, str_at, sym};
use super::two::{Eff, perm, plain_ann, single_effect};
use super::{Case, Expansion, case_name, pass_round};
use gx_front::json::Value;

/// One of the two templates: its name, its text, and whether its subjects hear themselves.
#[derive(Clone, Copy)]
struct Kind {
    name: &'static str,
    tpl: &'static str,
    own: bool,
}

const WATCH: Kind = Kind {
    name: "discard-watch",
    tpl: include_str!("../../templates/discard-watch.tpl"),
    own: false,
};
const OWN: Kind = Kind {
    name: "discard-own",
    tpl: include_str!("../../templates/discard-own.tpl"),
    own: true,
};
/// A real creature card whose one ability is cycling for two generic mana.
const CYCLER: &str = "07237694-b5d5-4c92-a429-55e343b8dd1c";
/// A real creature whose one ability costs the discard of a card and nothing else.
const OUTLET: &str = "5dfbcdb4-d2ad-477d-b37d-db4725410b27";
/// A real sorcery whose target player discards two cards.
const SPELL: &str = "ad44cf74-b717-48fb-9fa2-77512024d76a";
/// A real enchantment: a card or token that would be put into a graveyard is exiled instead.
const EXILER: &str = "087f9ad7-e74f-40e2-8102-1ed2925d0418";
/// The mana of [`CYCLER`]'s cycling cost.
const CYCLE_MANA: &str = "{2}";

/// Whose discards an ability hears, relative to its controller.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    You,
    Opponent,
    Any,
}

impl Who {
    /// Whether a discard by seat `d` is one a controller at seat `c` hears.
    pub fn hears(self, c: usize, d: usize) -> bool {
        match self {
            Who::You => c == d,
            Who::Opponent => c != d,
            Who::Any => true,
        }
    }
}

/// What the trigger does, as a fact the scenario can read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Out {
    /// Its controller's life total changes by this much.
    Life(i64),
    /// The player who discarded loses this much life.
    That(i64),
    /// Each opponent of its controller loses this much life.
    Each(i64),
    /// The watcher's own power rises by this much (until end of turn, or by counters).
    Power(i64),
    /// Its controller creates this many creature tokens.
    Tokens(i64),
}

/// A discard trigger: who it hears, whether only a cycled card, whether only its own card,
/// what it does, and whether its controller may decline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Heard {
    pub who: Who,
    pub cycled: bool,
    pub own: bool,
    pub out: Out,
    pub may: bool,
}

/// How the card reaches the graveyard.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Way {
    /// Discarded to pay its own cycling cost.
    Cycled,
    /// Discarded by a spell's effect.
    Spell,
    /// Discarded to pay the cost of a permanent's ability.
    Cost,
    /// Put there from a library: no discard.
    Milled,
    /// Discarded while a replacement effect exiles it instead (a card that hears itself
    /// only): cycled when it has cycling, else to pay the cost of a permanent's ability.
    Exiled,
}

impl Way {
    pub const ALL: [Way; 5] = [Way::Cycled, Way::Spell, Way::Cost, Way::Milled, Way::Exiled];

    fn word(self) -> &'static str {
        match self {
            Way::Cycled => "cycled",
            Way::Spell => "spell",
            Way::Cost => "cost",
            Way::Milled => "milled",
            Way::Exiled => "exiled",
        }
    }

    /// Whether the card, with cycling or without, is discarded to pay a cycling cost.
    pub fn cycles(self, cycling: bool) -> bool {
        self == Way::Cycled || (self == Way::Exiled && cycling)
    }

    /// Whether the card is discarded to pay the cost of the outlet's ability.
    fn outlet(self, cycling: bool) -> bool {
        self == Way::Cost || (self == Way::Exiled && !cycling)
    }

    /// The seat that controls the exiling permanent of [`Way::Exiled`]: it moves round the
    /// table with the owner's seat `c` and the turn's seat `t`, and is the owner's once in four.
    fn exiler(self, c: usize, t: usize) -> Option<usize> {
        (self == Way::Exiled).then_some((c + t) % 4 + 1)
    }
}

/// How a discard trigger is decided: the rule, or the one mistake of a wrong engine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rule {
    /// CR 701.9a, 702.29c, 702.29d, 113.6b, 603.2.
    Right,
    /// The row names no seat: any player's discard is heard (`DiscardRowAnySeat`).
    AnySeat,
    /// A "cycle" row has no mark: any discard is heard (`CycleRowHearsAnyDiscard`).
    AnyDiscard,
    /// A card that hears itself is listed on the battlefield, never where the discard
    /// put it (`OwnDiscardRowOnBattlefield`).
    OwnOnBattlefield,
    /// Every card put into a graveyard is heard as discarded by its owner
    /// (`DiscardHearsAnyCause`).
    AnyCause,
    /// A card that hears itself is listed from a graveyard only
    /// (`OwnDiscardHeardFromGraveyardOnly`).
    YardOnly,
}

impl Heard {
    /// Whether the trigger triggers when seat `d` loses a card `way`, its controller (for its
    /// own card, its owner) at seat `c`. A card with a trigger on its own cycling has cycling.
    pub fn fires(&self, c: usize, d: usize, way: Way) -> bool {
        way != Way::Milled && self.who.hears(c, d) && (!self.cycled || way.cycles(true))
    }

    /// How many times the trigger triggers in play `p` when it is decided by `rule`; the
    /// card has cycling when `cycling`. By the rule it is [`Heard::fires`], once. A wrong
    /// rule is one change to that: `AnyCause` also hears the card milled and, for a watcher,
    /// the resolved spell put into the graveyard of the seat whose turn it is.
    pub fn triggers(&self, rule: Rule, p: &Play, cycling: bool) -> u32 {
        let Play { c, d, t, way, .. } = *p;
        let who = |seat| rule == Rule::AnySeat || self.who.hears(c, seat);
        let kind = |cycled: bool| !self.cycled || cycled || rule == Rule::AnyDiscard;
        let deaf = self.own
            && (rule == Rule::OwnOnBattlefield || (rule == Rule::YardOnly && way == Way::Exiled));
        if deaf {
            return 0;
        }
        let mut n = u32::from(way != Way::Milled && who(d) && kind(way.cycles(cycling)));
        if rule == Rule::AnyCause && kind(false) {
            n += u32::from(way == Way::Milled && who(d));
            n += u32::from(way == Way::Spell && !self.own && who(t));
        }
        n
    }

    fn cites(&self) -> &'static str {
        match (self.own, self.cycled) {
            (true, true) => "702.29c 113.6b 701.9a",
            (true, false) => "701.9a 113.6b",
            (false, true) => "702.29c 702.29a 603.2",
            (false, false) => "701.9a 702.29d 603.2",
        }
    }
}

fn you(v: Option<&Value>) -> bool {
    v.is_some_and(|v| {
        str_at(v, &["kind"]) == Some("One")
            && str_at(v, &["args", "kind"]) == Some("AbilityController")
    })
}

fn source(v: Option<&Value>) -> bool {
    v.is_some_and(|v| {
        str_at(v, &["kind"]) == Some("One") && str_at(v, &["args", "kind"]) == Some("Source")
    })
}

fn constant(v: Option<&Value>) -> Option<i64> {
    let v = v?;
    (str_at(v, &["kind"]) == Some("Constant")).then(|| int_at(v, &["args"]))?
}

/// The one operation of `body`, and whether it is optional ("you may").
fn one_op(body: &Value) -> Option<(&Value, bool)> {
    let [ins] = arr_at(body, &["instructions"])? else {
        return None;
    };
    match str_at(ins, &["kind"])? {
        "Effect" => Some((body, false)),
        "Optional" if str_at(ins, &["args", "decider", "kind"]) == Some("AbilityController") => {
            let inner = at(ins, &["args", "body"])?;
            let [one] = arr_at(inner, &["instructions"])? else {
                return None;
            };
            (str_at(one, &["kind"]) == Some("Effect")).then_some((inner, true))
        }
        _ => None,
    }
}

/// What a trigger body does ([`Out`]) and whether it is optional; `None` for a body the
/// template does not read. `damage` is false for a source whose damage is not a plain loss
/// of life (lifelink, infect, wither).
pub fn out(body: &Value, damage: bool) -> Option<(Out, bool)> {
    let (body, may) = one_op(body)?;
    let life = |e| match e {
        Eff::Gain(n) => Some(Out::Life(n)),
        Eff::Lose(n) => Some(Out::Life(-n)),
        Eff::Draw(_) => None,
    };
    if let Some(o) = single_effect(Some(body), false, false).and_then(life) {
        return Some((o, may));
    }
    if let Some(Eff::Lose(n)) = single_effect(Some(body), true, damage) {
        return Some((Out::That(n), may));
    }
    let op = at(body, &["instructions"])?.arr()?.first()?;
    let op = at(op, &["args", "operation"])?;
    let a = op.get("args")?;
    let o = match str_at(op, &["kind"])? {
        "DealDamage" if damage => each_damage(a)?,
        "CreateContinuousEffect" => pump(a)?,
        "PutCounters" => plus_counters(a)?,
        "CreateTokens" => plain_tokens(a)?,
        _ => return None,
    };
    Some((o, may))
}

/// Damage to each opponent of the ability's controller, a fixed amount and nothing else.
fn each_damage(a: &Value) -> Option<Out> {
    let r = a.get("recipients")?;
    let each = str_at(r, &["kind"]) == Some("Players")
        && str_at(r, &["args", "kind"]) == Some("OpponentsOf")
        && str_at(r, &["args", "args", "kind"]) == Some("AbilityController")
        && arr_at(a, &["additional"]).is_some_and(<[_]>::is_empty)
        && a.get("rider").is_some_and(Value::is_null);
    let n = each.then(|| constant(a.get("amount")))??;
    (n > 0).then_some(Out::Each(n))
}

/// A fixed pump of the source until end of turn.
fn pump(a: &Value) -> Option<Out> {
    let [ch] = arr_at(a, &["changes"])? else {
        return None;
    };
    let me = source(at(a, &["affected", "Objects"]))
        && str_at(a, &["duration"]) == Some("EndOfTurn")
        && str_at(ch, &["kind"]) == Some("Pump");
    let p = me.then(|| constant(at(ch, &["args", "power"])))??;
    let t = constant(at(ch, &["args", "toughness"]))?;
    (p > 0 && t >= 0).then_some(Out::Power(p))
}

/// A fixed number of +1/+1 counters on the source.
fn plus_counters(a: &Value) -> Option<Out> {
    let [pl] = arr_at(a, &["placements"])? else {
        return None;
    };
    let plus = arr_at(pl, &["kind", "PowerToughness"])
        .is_some_and(|x| x.iter().map(Value::int).eq([Some(1), Some(1)]));
    let me = plus
        && str_at(pl, &["recipients", "kind"]) == Some("Objects")
        && source(at(pl, &["recipients", "args"]))
        && pl.get("selection").is_some_and(Value::is_null);
    let n = me.then(|| constant(pl.get("amount")))??;
    (n > 0).then_some(Out::Power(n))
}

/// A fixed number of creature tokens with no abilities and toughness over 0, for the
/// ability's controller.
fn plain_tokens(a: &Value) -> Option<Out> {
    let [tok] = arr_at(a, &["tokens"])? else {
        return None;
    };
    let d = at(tok, &["recipe", "Defined"])?;
    let creature =
        arr_at(d, &["card_types"]).is_some_and(|t| t.iter().map(Value::str).eq([Some("Creature")]));
    let lives = arr_at(d, &["power_toughness"])
        .and_then(|pt| constant(pt.get(1)))
        .is_some_and(|t| t > 0);
    let plain = you(a.get("players"))
        && at(a, &["entry", "controller"]).is_some_and(Value::is_null)
        && arr_at(d, &["abilities"]).is_some_and(<[_]>::is_empty)
        && d.get("abilities_of").is_some_and(Value::is_null);
    let n = (creature && lives && plain).then(|| constant(tok.get("amount")))??;
    (n > 0).then_some(Out::Tokens(n))
}

/// The discard event of a triggered ability `t`: who, whether only a cycled card, and
/// whether only its own card. One trigger for each card, of any kind; nothing else is read.
pub fn event(t: &Value) -> Option<(Who, bool, bool)> {
    let d = at(t, &["event", "Discard"])?;
    let cycled = match str_at(d, &["kind"])? {
        "Any" => false,
        "Cycling" => true,
        _ => return None,
    };
    let p = d.get("players")?;
    let who = match str_at(p, &["kind"])? {
        "All" => Who::Any,
        "One" if you(Some(p)) => Who::You,
        "OpponentsOf" if str_at(p, &["args", "kind"]) == Some("AbilityController") => Who::Opponent,
        _ => return None,
    };
    let Value::Bool(own) = *d.get("source_only")? else {
        return None;
    };
    let plain = str_at(d, &["grouping"]) == Some("Card")
        && str_at(d, &["cards", "kind"]) == Some("Any")
        && plain_ann(t)
        && t.get("intervening_if").is_some_and(Value::is_null)
        && at(t, &["limits", "per_turn"]).is_some_and(Value::is_null)
        && at(t, &["limits", "total"]).is_some_and(Value::is_null);
    plain.then_some((who, cycled, own))
}

/// The mana of a cycling ability `s` (a hand scope around an activated ability of cycling
/// origin with no search, whose cost is mana and the discard of the card itself).
pub fn cycling(s: &Value) -> Option<Vec<Sym>> {
    let hand = arr_at(s, &["zones"]).is_some_and(|z| z.iter().map(Value::str).eq([Some("Hand")]));
    let a = at(s, &["ability"])?;
    let act = (hand && str_at(a, &["kind"]) == Some("Activated")).then(|| a.get("args"))??;
    at(act, &["origin", "Cycling", "search"]).filter(|v| v.is_null())?;
    let [mana, disc] = arr_at(act, &["cost", "parts"])? else {
        return None;
    };
    let me = str_at(disc, &["Discard", "filter", "kind"]) == Some("SameObject")
        && str_at(disc, &["Discard", "filter", "args", "kind"]) == Some("Source");
    let syms: Vec<Sym> = arr_at(mana, &["Mana"])?.iter().map(sym).collect();
    (me && plain_syms(&syms, false)).then_some(syms)
}

/// The trigger of a scope `s` of every zone around a triggered ability ("when you cycle
/// this card").
fn scoped_trigger(s: &Value) -> Option<&Value> {
    let every = arr_at(s, &["zones"]).is_some_and(|z| z.len() == 8);
    let a = at(s, &["ability"])?;
    (every && str_at(a, &["kind"]) == Some("Triggered") && s.get("condition")?.is_null())
        .then(|| a.get("args"))?
}

/// A subject: its trigger and, for a card with cycling, the mana of the cycling cost.
#[derive(Clone, PartialEq, Debug)]
pub struct Subject {
    pub heard: Heard,
    pub cycling: Option<Vec<Sym>>,
}

/// The subject a face is: a permanent with one discard trigger, keywords and maybe cycling
/// (a watcher), or a card with one trigger on its own discard, a cycling ability when the
/// trigger asks for one, and no ability that works from a hand or a graveyard besides.
pub fn subject(f: &Face) -> Option<Subject> {
    let damage = !"Lifelink Infect Wither"
        .split(' ')
        .any(|k| f.has_keyword(k));
    let (mut heard, mut cycle, mut rest) = (Vec::new(), None, 0);
    for a in &f.abilities {
        let own = (a.kind == "Scoped")
            .then(|| scoped_trigger(&a.value))
            .flatten();
        let t = own.or((a.kind == "Triggered").then_some(&a.value));
        if let Some(t) = t.filter(|t| at(t, &["event", "Discard"]).is_some()) {
            let (who, cycled, own) = event(t)?;
            let (out, may) = out(t.get("body")?, damage)?;
            heard.push(Heard {
                who,
                cycled,
                own,
                out,
                may,
            });
        } else if a.kind == "Scoped" {
            // One cycling ability; any other scope works from a zone the case uses.
            if cycle.replace(cycling(&a.value)?).is_some() {
                return None;
            }
        } else if a.kind != "Keyword" {
            rest += 1;
        }
    }
    let [h] = heard[..] else { return None };
    let bar = "Madness Flash Hexproof Shroud Ward Protection Indestructible";
    if bar.split(' ').any(|k| f.has_keyword(k)) {
        return None;
    }
    let ok = if h.own {
        // The card stays in a hand or a graveyard: only what works there matters.
        h.who == Who::You
            && !matches!(h.out, Out::Power(_) | Out::That(_))
            && (cycle.is_some() || !h.cycled)
            && !f
                .abilities
                .iter()
                .any(|a| matches!(a.kind.as_str(), "Replacement" | "Mechanic"))
    } else {
        rest == 0
            && perm(f)
            && (!matches!(h.out, Out::Power(_)) || (f.is("Creature") && f.size.is_some()))
    };
    ok.then_some(Subject {
        heard: h,
        cycling: cycle,
    })
}

/// A subject's class: whose discards, whether only cycled ones, whether its own card.
pub fn class(f: &Face) -> String {
    subject(f).map_or_else(String::new, |s| {
        format!(
            "{:?}/{}/{}",
            s.heard.who, s.heard.cycled as u8, s.heard.own as u8
        )
    })
}

/// The seats from `from` round the table up to, not including, `to`, each passing once.
fn pass_until(from: usize, to: usize) -> String {
    let mut out = String::new();
    let mut p = from;
    while p != to {
        out.push_str(&format!("p{p} pass\n"));
        p = p % 4 + 1;
    }
    out
}

/// One case: the subject's controller or owner at seat `c`, the card lost by seat `d` (the
/// owner, for a card that hears itself) in seat `t`'s main phase, `way`, in slot order `flip`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Play {
    pub c: usize,
    pub d: usize,
    pub t: usize,
    pub way: Way,
    pub flip: bool,
}

/// The setup lines and the libraries of a case, or `None` when the cycling cost is one
/// no pool pays.
fn setup_of(s: &Subject, p: &Play, spell_mana: &str) -> Option<(Vec<String>, String)> {
    let (h, Play { c, d, t, way, flip }) = (&s.heard, *p);
    // The battlefield of each seat, in slot order.
    let mut field: Vec<String> = Vec::new();
    if !h.own {
        field.push(format!("card p{c} battlefield \"Subject\" as @sub"));
    }
    let cycling = !h.own || s.cycling.is_some();
    if way.outlet(cycling) {
        field.push(format!("card p{d} battlefield \"Outlet\" as @outlet"));
    }
    if let Some(e) = way.exiler(c, t) {
        field.push(format!("card p{e} battlefield \"Exiler\""));
    }
    // The hand of the seat that loses the card: the card and one other, in slot order.
    let gone = if h.own {
        "\"Subject\" as @sub"
    } else if way.cycles(true) {
        "\"Cycler\" as @gone"
    } else {
        "\"Filler Card\" as @gone"
    };
    let mut hand: Vec<String> = Vec::new();
    let mut libs = expand::LIBS.to_string();
    match way {
        Way::Milled if h.own => {
            // The card is the whole library, so it is the card milled.
            let all = format!("card p{d} library \"Filler Card\" x 8");
            libs = libs.replace(&all, &format!("card p{d} library {gone}"));
        }
        Way::Milled => {}
        // The spell takes every card of the hand: the one card.
        Way::Spell => hand.push(format!("card p{d} hand {gone}")),
        Way::Cycled | Way::Cost | Way::Exiled => {
            hand.push(format!("card p{d} hand {gone}"));
            hand.push(format!("card p{d} hand \"Filler Card\" as @kept"));
        }
    }
    if flip {
        field.reverse();
        hand.reverse();
    }
    let mut setup = field;
    setup.extend(hand);
    if way.cycles(cycling) {
        let m = match &s.cycling {
            Some(syms) if h.own => expand::mana(syms, 0)?,
            _ => CYCLE_MANA.to_string(),
        };
        setup.push(format!("mana p{d} {m}"));
    }
    if way == Way::Spell {
        setup.push(format!("card p{t} hand \"Spell\" as @spell"));
        setup.push(format!("mana p{t} {spell_mana}"));
    }
    Some((setup, libs))
}

/// The actions that make the card go, how many objects of the seat that loses it they put
/// on the stack, and the seat with priority once the trigger, if any, is on the stack.
fn event_of(p: &Play, lost: &str, cycling: bool) -> (String, usize, usize) {
    let Play { d, t, way, .. } = *p;
    if way.cycles(cycling) {
        let act = format!("{}p{d} activate {lost} discard {lost}", pass_until(t, d));
        return (act, 1, d);
    }
    if way.outlet(cycling) {
        let act = format!("{}p{d} activate @outlet discard {lost}", pass_until(t, d));
        return (act, 1, d);
    }
    if way == Way::Spell {
        let act = format!("p{t} cast @spell target p{d}\n{}", pass_round(t));
        return (act, 0, t);
    }
    (format!("p{t} op MILL p{d} 1\np{t} pass"), 0, t % 4 + 1)
}

/// The facts once the stack is empty: each life total, the controller's permanents, the
/// subject's power when the trigger changes it.
fn facts_of(h: &Heard, p: &Play, base: i64, (fires, outlet): (bool, bool)) -> Vec<String> {
    let Play { c, d, t, way, .. } = *p;
    let mut life = [20i64; 4];
    let (mut tokens, mut power) = (0, base);
    if fires {
        match h.out {
            Out::Life(n) => life[c - 1] += n,
            Out::That(n) => life[d - 1] -= n,
            Out::Each(n) => (1..=4).filter(|&p| p != c).for_each(|p| life[p - 1] -= n),
            Out::Power(n) => power += n,
            Out::Tokens(n) => tokens = n,
        }
    }
    let mut facts: Vec<String> = (1..=4)
        .map(|p| format!("life p{p} {}", life[p - 1]))
        .collect();
    let mine = i64::from(!h.own)
        + i64::from(outlet && c == d)
        + i64::from(way.exiler(c, t) == Some(c))
        + tokens;
    facts.push(format!("count p{c} battlefield {mine}"));
    if matches!(h.out, Out::Power(_)) {
        facts.push(format!("power @sub {power}"));
    }
    facts.push(format!("count p{c} stack 0"));
    facts
}

/// The holes of one case, or `None` when the subject cannot be played that way.
pub fn play(s: &Subject, base: i64, p: &Play, spell_mana: &str) -> Option<Bindings> {
    let (h, Play { c, d, t, way, .. }) = (&s.heard, *p);
    let cycling = !h.own || s.cycling.is_some();
    if h.own && (c != d || (way == Way::Cycled && !cycling)) {
        return None;
    }
    // A watcher's discard under a replacement effect is a tracked scenario (CR 701.9c).
    if way == Way::Exiled && !h.own {
        return None;
    }
    let fires = h.fires(c, d, way);
    let (setup, libs) = setup_of(s, p, spell_mana)?;
    let lost = if h.own { "@sub" } else { "@gone" };
    // The event, then what is on the stack of the trigger's controller before anything resolves.
    let (act, own_stack, holder) = event_of(p, lost, cycling);
    let stack = usize::from(fires) + if c == d { own_stack } else { 0 };
    let mut body = format!("[actions]\n{act}\n\n[expect]\ncount p{c} stack {stack}\n");
    if way == Way::Exiled {
        body.push_str(&format!("zone {lost} exile\ncount p{d} graveyard 0\n"));
    } else if way != Way::Milled || h.own {
        body.push_str(&format!("zone {lost} graveyard\n"));
    } else {
        body.push_str(&format!("count p{d} graveyard 1\n"));
    }
    // The trigger resolves first: it is the last object put on the stack.
    let rest = if fires {
        let yes = if h.may {
            format!("p{c} choose yes\n")
        } else {
            String::new()
        };
        format!("{}\n{yes}p{t} pass-to p{t} empty", pass_round(holder))
    } else {
        format!("p{holder} pass-to p{t} empty")
    };
    let facts = facts_of(h, p, base, (fires, way.outlet(cycling)));
    body.push_str(&format!(
        "\n[actions]\n{rest}\n\n[expect]\n{}",
        facts.join("\n")
    ));
    let cites = h.cites();
    Some(Bindings::from([
        ("cites", cites.to_string()),
        (
            "rule",
            cites.split(' ').next().unwrap_or_default().to_string(),
        ),
        ("setup", setup.join("\n")),
        ("libs", libs),
        ("turn", t.to_string()),
        ("body", body),
    ]))
}

/// A case's name with the subject and the play it was made from: what a test needs to say,
/// from the rule alone, which cases a wrong engine fails.
#[derive(Clone, PartialEq, Debug)]
pub struct Named {
    pub name: String,
    pub subject: Subject,
    pub play: Play,
}

/// The cases of one subject: every pair of seats and every way, the slot order and the
/// turn's seat changing from one case to the next. `grid` is false for a short walk (the
/// four seats once each).
fn cases_of(
    (kind, f, s): (Kind, &Face, &Subject),
    grid: bool,
    fixed: &Bindings,
    spell_mana: &str,
    out: &mut Vec<(Case, Named)>,
) {
    let base = f.size.map_or(0, |(p, _)| p);
    let mut n = 0usize;
    for c in 1..=4 {
        for k in 0..4 {
            // A card that hears itself has one seat: the second number is the turn's seat.
            let d = if s.heard.own { c } else { (c + k - 1) % 4 + 1 };
            if !grid && k != c - 1 {
                continue;
            }
            for way in Way::ALL {
                n += 1;
                let t = if s.heard.own {
                    (c + k - 1) % 4 + 1
                } else {
                    (c + 2 * d + n) % 4 + 1
                };
                let p = Play {
                    c,
                    d,
                    t,
                    way,
                    flip: n.is_multiple_of(2),
                };
                let Some(mut b) = play(s, base, &p, spell_mana) else {
                    continue;
                };
                let form = format!(
                    "c{c}-{}{}-{}",
                    if s.heard.own { "t" } else { "d" },
                    if s.heard.own { t } else { d },
                    way.word()
                );
                let name = case_name(kind.name, f, &form);
                b.extend(fixed.iter().map(|(k, v)| (*k, v.clone())));
                b.extend([("name", name.clone()), ("id", f.oracle_id.clone())]);
                let named = Named {
                    name,
                    subject: s.clone(),
                    play: p,
                };
                out.push((Case::new(kind.name, &b, kind.tpl), named));
            }
        }
    }
}

/// One template's cases with what each was made from: the first card of each class over
/// the whole grid of seats and ways, every further card over a short walk.
fn expand(corpus: &Corpus, kind: Kind) -> (Expansion, Vec<Named>) {
    let fixed = (
        corpus.by_id(CYCLER),
        corpus.by_id(OUTLET),
        corpus.by_id(SPELL),
        corpus.by_id(EXILER),
    );
    let (Some(cy), Some(ou), Some(sp), Some(ex)) = fixed else {
        return Default::default();
    };
    let Some(spell_mana) = expand::mana(&sp.cost, 0) else {
        return Default::default();
    };
    let fixed = Bindings::from([
        ("cycler", cy.oracle_id.clone()),
        ("outlet", ou.oracle_id.clone()),
        ("spell", sp.oracle_id.clone()),
        ("exiler", ex.oracle_id.clone()),
    ]);
    let want =
        (corpus.faces.iter()).filter(|f| subject(f).is_some_and(|s| s.heard.own == kind.own));
    let p = expand::pick(
        want,
        class,
        |f| corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    // The whole grid of every class first, so the cap cuts only the short walks.
    let mut all = Vec::new();
    for grid in [true, false] {
        let mut seen: Vec<String> = Vec::new();
        for f in &p.faces {
            let Some(s) = subject(f) else { continue };
            let cl = class(f);
            let first = !seen.contains(&cl);
            seen.push(cl);
            if first == grid {
                cases_of((kind, f, &s), grid, &fixed, &spell_mana, &mut all);
            }
        }
    }
    all.truncate(expand::CAP);
    let (cases, named) = all.into_iter().unzip();
    let expansion = Expansion {
        cases,
        unsupported: p.unsupported,
    };
    (expansion, named)
}

/// The cases of `discard-watch`: the permanents that hear discards.
pub fn expand_discard_watch(corpus: &Corpus) -> Expansion {
    expand(corpus, WATCH).0
}

/// What each case of `discard-watch` was made from, in case order.
pub fn plays_watch(corpus: &Corpus) -> Vec<Named> {
    expand(corpus, WATCH).1
}

/// The cases of `discard-own`: the cards that hear their own cycling or discard.
pub fn expand_discard_own(corpus: &Corpus) -> Expansion {
    expand(corpus, OWN).0
}

/// What each case of `discard-own` was made from, in case order.
pub fn plays_own(corpus: &Corpus) -> Vec<Named> {
    expand(corpus, OWN).1
}
